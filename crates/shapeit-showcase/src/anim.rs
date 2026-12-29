//! Animations of the model (plan Д-13): the camera flying round it, or the
//! history built step by step, as GIF or WebM video. Frames are drawn
//! without a window, so a recording runs on a thread of its own.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use shapeit_document::{Document, Model};
use shapeit_render::camera::{Camera, StandardView};

use crate::{Lighting, ShownBody, Studio, mesh_data, style};

/// What moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// The camera goes round the model by `degrees`.
    Orbit { degrees: f64 },
    /// The model is built step by step while the camera turns a little.
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gif,
    Webm,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Gif => "gif",
            Format::Webm => "webm",
        }
    }
}

/// A recording to make.
#[derive(Clone, Debug)]
pub struct Recording {
    pub motion: Motion,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub seconds: f32,
    /// A see-through background; GIF only.
    pub transparent: bool,
    /// The camera the animation starts from.
    pub camera: Camera,
}

/// The longest recording, in frames.
pub const MAX_FRAMES: u32 = 3600;

impl Recording {
    pub fn frames(&self) -> u32 {
        ((self.seconds.max(0.1) * self.fps.max(1) as f32).round() as u32).clamp(1, MAX_FRAMES)
    }

    pub fn check(&self) -> Result<(), String> {
        if !(16..=3840).contains(&self.width) || !(16..=2160).contains(&self.height) {
            return Err("a recording is 16 to 3840 × 2160 pixels".into());
        }
        if !(1..=60).contains(&self.fps) {
            return Err("a recording has 1 to 60 frames a second".into());
        }
        if !(0.1..=120.0).contains(&self.seconds) {
            return Err("a recording lasts 0.1 to 120 seconds".into());
        }
        Ok(())
    }
}

/// How far a recording has come, shared with the thread making it.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU32,
    pub total: AtomicU32,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed).max(1);
        self.done.load(Ordering::Relaxed) as f32 / total as f32
    }
}

/// The shown bodies after each step of `document`'s history that adds or
/// changes a body: the stages of an animation of the history. At most
/// `limit` stages, spread evenly over the history.
pub fn history_stages(document: &Document, limit: usize) -> Vec<Vec<ShownBody>> {
    let steps: Vec<_> = document.steps.iter().map(|s| s.id).collect();
    if steps.is_empty() {
        return Vec::new();
    }
    let count = steps.len().min(limit.max(1));
    let mut stages = Vec::new();
    let mut last: Option<Vec<u64>> = None;
    for k in 0..count {
        let index = ((k + 1) * steps.len()).div_ceil(count) - 1;
        let mut at = document.clone();
        at.rollback = if index + 1 == steps.len() {
            None
        } else {
            Some(steps[index])
        };
        let mut model = Model::new();
        model.rebuild_all(&at);
        let bodies = model.bodies();
        let mut meshes = Vec::new();
        for (id, body) in &bodies {
            let body = body.clone();
            let made = shapeit_core::isolate::run(
                shapeit_core::isolate::DEFAULT_LIMIT,
                &shapeit_core::Cancel::new(),
                move || Ok((body.mesh(0.05), body.mass_properties(0.05).volume)),
            );
            if let Ok((mesh, volume)) = made {
                meshes.push((*id, mesh, volume));
            }
        }
        let shown = crate::shown(&at, meshes.iter().map(|(id, m, v)| (*id, m, *v)));
        // A step that changes nothing shown (a sketch, a variable) makes
        // no stage of its own.
        let key: Vec<u64> = shown
            .iter()
            .map(|b| b.mesh.indices.len() as u64 ^ (b.id.0 << 32))
            .collect();
        if last.as_ref() != Some(&key) && !shown.is_empty() {
            stages.push(shown);
            last = Some(key);
        }
    }
    stages
}

/// The camera of frame `i` of `count`.
fn camera_at(recording: &Recording, i: u32, count: u32) -> Camera {
    let t = if count > 1 {
        f64::from(i) / f64::from(count)
    } else {
        0.0
    };
    let mut camera = recording.camera;
    let degrees = match recording.motion {
        Motion::Orbit { degrees } => degrees,
        Motion::History => 60.0,
    };
    camera.yaw += (degrees * t).to_radians();
    camera
}

/// Makes `recording` of `stages` (one stage for an orbit, the stages of
/// the history otherwise) and returns the file. Checks `progress.cancel`
/// between frames.
pub fn record(
    stages: &[Vec<ShownBody>],
    recording: &Recording,
    palette: &shapeit_ui_kit::Palette,
    lighting: &Lighting,
    progress: &Progress,
) -> Result<Vec<u8>, String> {
    recording.check()?;
    if stages.is_empty() {
        return Err("there is nothing to record".into());
    }
    let count = recording.frames();
    progress.total.store(count, Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let v = palette.viewport;
    let transparent = recording.transparent && recording.format == Format::Gif;
    let style = style(palette, lighting, transparent);
    let meshes = |k: usize| mesh_data(&stages[k], v.faces, v.edges, lighting.realistic);
    let mut studio = Studio::new(&meshes(0), lighting, style)?;
    let mut stage = 0;
    let (w, h) = match recording.format {
        // AV1 4:2:0 wants even sides.
        Format::Webm => (recording.width & !1, recording.height & !1),
        Format::Gif => (recording.width, recording.height),
    };
    let mut gif_frames = Vec::new();
    let mut video = match recording.format {
        Format::Webm => Some(crate::webm::Encoder::new(w, h, recording.fps)?),
        Format::Gif => None,
    };
    for i in 0..count {
        if progress.cancel.load(Ordering::Relaxed) {
            return Err("the recording was stopped".into());
        }
        let wanted = match recording.motion {
            Motion::Orbit { .. } => 0,
            // The last stage is held for the last fifth of the recording.
            Motion::History => {
                let shown = (count * 4 / 5).max(1);
                ((i as usize * stages.len()) / shown as usize).min(stages.len() - 1)
            }
        };
        if wanted != stage {
            stage = wanted;
            studio.set_meshes(&meshes(stage));
        }
        let pixels = studio.frame(camera_at(recording, i, count), w, h)?;
        match &mut video {
            Some(encoder) => encoder.push(&pixels)?,
            None => gif_frames.push(pixels),
        }
        progress.done.store(i + 1, Ordering::Relaxed);
    }
    match video {
        Some(encoder) => encoder.finish(),
        None => gif(&gif_frames, w, h, recording.fps),
    }
}

/// `frames` of sRGB RGBA as a looping GIF.
pub fn gif(frames: &[Vec<u8>], width: u32, height: u32, fps: u32) -> Result<Vec<u8>, String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, RgbaImage};
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new_with_speed(&mut out, 10);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|e| e.to_string())?;
        let delay = Delay::from_numer_denom_ms(1000, fps.max(1));
        for pixels in frames {
            let image = RgbaImage::from_raw(width, height, pixels.clone())
                .ok_or_else(|| "a frame of the wrong size".to_string())?;
            encoder
                .encode_frame(Frame::from_parts(image, 0, 0, delay))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

/// The camera an animation starts from when none is given: the isometric
/// view of all the stages.
pub fn start_camera(stages: &[Vec<ShownBody>]) -> Camera {
    match stages.last() {
        Some(last) => crate::framed(last, StandardView::Isometric),
        None => crate::framed(&[], StandardView::Isometric),
    }
}
