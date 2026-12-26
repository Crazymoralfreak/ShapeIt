//! Showing a model to people (plan, phase 9): pictures, animations (Д-13),
//! a viewer in one HTML file (Д-14) and files for AR on a phone (Д-38).
//!
//! Everything here is drawn without a window, on a graphics device of its
//! own, so the window, `shapeit mcp` and the command line make the same
//! pictures, and a long recording runs on a thread of its own while the
//! window stays free.

pub mod anim;
pub mod glb;
pub mod usdz;
pub mod viewer;
pub mod webm;

use std::path::Path;

use shapeit_core::Mesh;
use shapeit_document::{Document, StepId};
use shapeit_materials::{Environment, Look};
use shapeit_render::camera::{Camera, StandardView};
use shapeit_render::env::EnvImage;
use shapeit_render::glam::DVec3;
use shapeit_render::viewport::{Headless, MeshData, Scene, Style, Vertex, linear_colour};

/// A body as it is shown: its mesh and how it looks.
#[derive(Clone, Debug)]
pub struct ShownBody {
    pub id: StepId,
    pub name: String,
    pub mesh: Mesh,
    pub look: Look,
    /// Whether it has a material or colour of its own; without one the
    /// modelling view draws it in the theme's colour.
    pub own_look: bool,
    /// The material's name for a person ("aluminium" or the name they
    /// gave their own).
    pub material: String,
    pub volume: f64,
    pub mass: f64,
}

/// The shown bodies of `document`, from their meshes and volumes, without
/// the hidden ones, in the order of the history.
pub fn shown<'a>(
    document: &Document,
    meshes: impl IntoIterator<Item = (StepId, &'a Mesh, f64)>,
) -> Vec<ShownBody> {
    let mut out = Vec::new();
    for (id, mesh, volume) in meshes {
        let look = document.looks.get(&id);
        if look.is_some_and(|l| l.hidden) {
            continue;
        }
        let material = document.material_of(id);
        out.push(ShownBody {
            id,
            name: document.body_name(id),
            mesh: mesh.clone(),
            look: document.appearance(id),
            own_look: look.is_some_and(|l| !l.material.is_empty() || l.colour.is_some()),
            material: if material.name.is_empty() {
                material.id.clone()
            } else {
                material.name.clone()
            },
            volume,
            mass: material.mass(volume),
        });
    }
    out
}

/// The box round `bodies`, or `None` when there is nothing.
pub fn bounds(bodies: &[ShownBody]) -> Option<(DVec3, DVec3)> {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for p in bodies.iter().flat_map(|b| &b.mesh.positions) {
        let p = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    lo.x.is_finite().then_some((lo, hi))
}

/// A camera looking at all of `bodies` from `view`.
pub fn framed(bodies: &[ShownBody], view: StandardView) -> Camera {
    let mut camera = Camera::default();
    camera.set_view(view);
    match bounds(bodies) {
        Some((lo, hi)) => camera.frame((lo + hi) / 2.0, ((hi - lo).length() / 2.0).max(1.0)),
        None => camera.frame(DVec3::ZERO, 100.0),
    }
    camera
}

/// How a picture is lit.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    /// Materials lit by the environment; otherwise the even light of
    /// modelling, in the theme's colours.
    pub realistic: bool,
    pub environment: EnvImage,
    pub exposure: f32,
    pub rotation: f32,
}

/// The lighting of `scene`: a built-in environment or a person's own
/// `.hdr` file from `own`, the folder of their environments. An own
/// environment that is missing (the file came from another computer) is
/// the studio, and the message says so.
pub fn lighting(
    scene: &shapeit_document::Scene,
    own: Option<&Path>,
    realistic: bool,
) -> (Lighting, Option<String>) {
    let mut note = None;
    let environment = match Environment::from_id(&scene.environment) {
        Some(kind) => shapeit_render::env::builtin(kind, 512),
        None => {
            let name = scene
                .environment
                .strip_prefix(shapeit_materials::USER)
                .unwrap_or(&scene.environment);
            let read = own
                .map(|dir| dir.join(format!("{name}.hdr")))
                .ok_or_else(|| "no folder of environments".to_string())
                .and_then(|path| std::fs::read(&path).map_err(|e| e.to_string()))
                .and_then(|bytes| shapeit_render::env::from_hdr(&bytes));
            match read {
                Ok(env) => env,
                Err(e) => {
                    note = Some(format!(
                        "the environment \"{name}\" could not be read ({e}); the studio is used"
                    ));
                    shapeit_render::env::builtin(Environment::Studio, 512)
                }
            }
        }
    };
    (
        Lighting {
            realistic,
            environment,
            exposure: scene.exposure,
            rotation: scene.rotation,
        },
        note,
    )
}

/// The meshes of `bodies` as the renderer draws them: faces in the
/// material's colour (in modelling, the theme's `faces` unless the body has
/// a look of its own) and edges in `edges`. The realistic view draws no
/// edges and glass seen through.
pub fn mesh_data(
    bodies: &[ShownBody],
    faces: egui::Color32,
    edges: egui::Color32,
    realistic: bool,
) -> Vec<MeshData> {
    let mut out = Vec::new();
    for body in bodies {
        let mut colour = if realistic || body.own_look {
            linear_colour(shapeit_ui_kit::material_colour(body.look.colour))
        } else {
            linear_colour(faces)
        };
        let opacity = if realistic { body.look.opacity } else { 1.0 };
        colour[3] = opacity;
        let look = body.look.shader();
        let mesh = &body.mesh;
        let mut data = MeshData {
            ghost: opacity < 0.999,
            ..MeshData::default()
        };
        for &i in &mesh.indices {
            data.indices.push(data.vertices.len() as u32);
            data.vertices.push(Vertex {
                position: mesh.positions[i as usize],
                normal: mesh.normals[i as usize],
                colour,
                look,
            });
        }
        if !realistic {
            let edge = linear_colour(edges);
            for line in &mesh.edges {
                for pair in line.windows(2) {
                    for &position in pair {
                        data.edges.push(Vertex {
                            position,
                            normal: [0.0; 3],
                            colour: edge,
                            look: shapeit_render::viewport::PLAIN_LOOK,
                        });
                    }
                }
            }
        }
        out.push(data);
    }
    out
}

/// The renderer's style for the theme `palette` and `lighting`.
pub fn style(palette: &shapeit_ui_kit::Palette, lighting: &Lighting, transparent: bool) -> Style {
    let v = palette.viewport;
    Style {
        background_top: v.background_top,
        background_bottom: v.background_bottom,
        grid_minor: v.grid_minor,
        grid_major: v.grid_major,
        axis_x: v.axis_x,
        axis_y: v.axis_y,
        axis_z: v.axis_z,
        high_contrast: palette.high_contrast,
        realistic: lighting.realistic,
        exposure: lighting.exposure,
        rotation: lighting.rotation,
        environment: 1,
        transparent,
    }
}

/// The light theme in blue, which pictures use when nobody chose one.
pub fn default_palette() -> Result<shapeit_ui_kit::Palette, String> {
    shapeit_ui_kit::builtin_themes()
        .iter()
        .find(|t| t.id == "light")
        .and_then(|t| shapeit_ui_kit::Palette::resolve(t, "blue"))
        .ok_or_else(|| "the built-in light theme is missing".to_owned())
}

/// A graphics device without a window holding a model to draw from many
/// cameras: one picture, or every frame of an animation.
pub struct Studio {
    gpu: Headless,
    style: Style,
    content: u64,
}

impl Studio {
    pub fn new(meshes: &[MeshData], lighting: &Lighting, style: Style) -> Result<Self, String> {
        let mut gpu = Headless::new().map_err(|e| format!("no graphics adapter: {e}"))?;
        gpu.set_meshes(meshes);
        gpu.set_environment(&lighting.environment);
        Ok(Studio {
            gpu,
            style,
            content: 1,
        })
    }

    /// Replaces the meshes, for an animation of the history.
    pub fn set_meshes(&mut self, meshes: &[MeshData]) {
        self.gpu.set_meshes(meshes);
        self.content += 1;
    }

    /// The model from `camera`, `width` × `height` sRGB RGBA pixels, rows
    /// from the top.
    pub fn frame(&mut self, camera: Camera, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: self.style,
            width,
            height,
            pixels_per_point: (height as f32 / 720.0).max(1.0),
            content: self.content,
            section: None,
        };
        self.gpu.image(&scene).map_err(|e| e.to_string())
    }
}

/// The largest side of a picture.
pub const MAX_SIDE: u32 = 8192;

/// `pixels` (sRGB RGBA, rows from the top) as a PNG file.
pub fn png(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(std::io::Cursor::new(&mut out), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// What a picture shows and how.
#[derive(Clone, Debug)]
pub struct Picture {
    pub camera: Camera,
    pub width: u32,
    pub height: u32,
    pub lighting: Lighting,
    pub transparent: bool,
}

/// `bodies` drawn as `picture`, as PNG.
pub fn picture_png(
    bodies: &[ShownBody],
    picture: &Picture,
    palette: &shapeit_ui_kit::Palette,
) -> Result<Vec<u8>, String> {
    if picture.width == 0
        || picture.height == 0
        || picture.width > MAX_SIDE
        || picture.height > MAX_SIDE
    {
        return Err(format!("a picture is 1 to {MAX_SIDE} pixels a side"));
    }
    let v = palette.viewport;
    let meshes = mesh_data(bodies, v.faces, v.edges, picture.lighting.realistic);
    let style = style(palette, &picture.lighting, picture.transparent);
    let mut studio = Studio::new(&meshes, &picture.lighting, style)?;
    let pixels = studio.frame(picture.camera, picture.width, picture.height)?;
    png(&pixels, picture.width, picture.height)
}

#[cfg(test)]
mod tests;
