//! WebM video with AV1 (plan Д-13): AV1 is free of patent royalties, and
//! `rav1e` (BSD) encodes it in pure Rust. The container is written here: a
//! WebM file is a small subset of Matroska.

use rav1e::prelude::*;

/// An EBML element: its id bytes, then its size and its content.
fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend(size(content.len() as u64));
    out.extend_from_slice(content);
    out
}

/// A size as an EBML variable-length integer, in as few bytes as fit.
fn size(n: u64) -> Vec<u8> {
    for len in 1..=8u32 {
        // All ones is reserved for "unknown size".
        let max = (1u64 << (7 * len)) - 2;
        if n <= max {
            let marker = 1u64 << (7 * len);
            let v = n | marker;
            return (0..len).rev().map(|i| (v >> (8 * i)) as u8).collect();
        }
    }
    let mut out = vec![0x01];
    out.extend_from_slice(&n.to_be_bytes()[1..]);
    out
}

fn uint(id: &[u8], v: u64) -> Vec<u8> {
    let bytes = v.to_be_bytes();
    let skip = bytes.iter().take(7).take_while(|&&b| b == 0).count();
    element(id, &bytes[skip..])
}

fn text(id: &[u8], v: &str) -> Vec<u8> {
    element(id, v.as_bytes())
}

fn float(id: &[u8], v: f64) -> Vec<u8> {
    element(id, &v.to_be_bytes())
}

/// One encoded frame: its AV1 data, whether it is a key frame and when it
/// is shown, milliseconds.
struct Block {
    data: Vec<u8>,
    key: bool,
    time: u64,
}

/// The WebM file of AV1 `blocks`, `width` × `height`, with the codec's
/// configuration `av1c`.
fn container(width: u32, height: u32, av1c: &[u8], blocks: &[Block], duration_ms: f64) -> Vec<u8> {
    let header = element(
        &[0x1A, 0x45, 0xDF, 0xA3],
        &[
            uint(&[0x42, 0x86], 1),
            uint(&[0x42, 0xF7], 1),
            uint(&[0x42, 0xF2], 4),
            uint(&[0x42, 0xF3], 8),
            text(&[0x42, 0x82], "webm"),
            uint(&[0x42, 0x87], 4),
            uint(&[0x42, 0x85], 2),
        ]
        .concat(),
    );
    let info = element(
        &[0x15, 0x49, 0xA9, 0x66],
        &[
            uint(&[0x2A, 0xD7, 0xB1], 1_000_000),
            text(&[0x4D, 0x80], "ShapeIt"),
            text(&[0x57, 0x41], "ShapeIt"),
            float(&[0x44, 0x89], duration_ms),
        ]
        .concat(),
    );
    let video = element(
        &[0xE0],
        &[
            uint(&[0xB0], u64::from(width)),
            uint(&[0xBA], u64::from(height)),
        ]
        .concat(),
    );
    let track = element(
        &[0xAE],
        &[
            uint(&[0xD7], 1),
            uint(&[0x73, 0xC5], 1),
            uint(&[0x83], 1),
            text(&[0x86], "V_AV1"),
            element(&[0x63, 0xA2], av1c),
            video,
        ]
        .concat(),
    );
    let tracks = element(&[0x16, 0x54, 0xAE, 0x6B], &track);
    // Clusters start at key frames and hold at most 30 s, as a block's time
    // is a 16-bit offset from its cluster's.
    let mut clusters = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    let mut start = 0u64;
    for block in blocks {
        if current.is_empty() || block.key || block.time - start > 30_000 {
            if !current.is_empty() {
                clusters.extend(element(&[0x1F, 0x43, 0xB6, 0x75], &current));
            }
            start = block.time;
            current = uint(&[0xE7], start);
        }
        let offset = (block.time - start) as i16;
        let mut simple = vec![0x81];
        simple.extend_from_slice(&offset.to_be_bytes());
        simple.push(if block.key { 0x80 } else { 0x00 });
        simple.extend_from_slice(&block.data);
        current.extend(element(&[0xA3], &simple));
    }
    if !current.is_empty() {
        clusters.extend(element(&[0x1F, 0x43, 0xB6, 0x75], &current));
    }
    let segment = element(
        &[0x18, 0x53, 0x80, 0x67],
        &[info, tracks, clusters].concat(),
    );
    [header, segment].concat()
}

/// sRGB RGBA pixels as the three planes of 8-bit BT.709 YUV 4:2:0, limited
/// range. `width` and `height` are even.
fn yuv(rgba: &[u8], width: usize, height: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let px = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        let a = f32::from(rgba[i + 3]) / 255.0;
        // A see-through pixel over black: video has no transparency.
        [
            f32::from(rgba[i]) / 255.0 * a,
            f32::from(rgba[i + 1]) / 255.0 * a,
            f32::from(rgba[i + 2]) / 255.0 * a,
        ]
    };
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let mut y_plane = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            y_plane.push((16.0 + 219.0 * luma(px(x, y))).round().clamp(0.0, 255.0) as u8);
        }
    }
    let (cw, ch) = (width / 2, height / 2);
    let mut u_plane = Vec::with_capacity(cw * ch);
    let mut v_plane = Vec::with_capacity(cw * ch);
    for y in 0..ch {
        for x in 0..cw {
            let mut c = [0.0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = px(2 * x + dx, 2 * y + dy);
                for k in 0..3 {
                    c[k] += p[k] / 4.0;
                }
            }
            let l = luma(c);
            let cb = (c[2] - l) / 1.8556;
            let cr = (c[0] - l) / 1.5748;
            u_plane.push((128.0 + 224.0 * cb).round().clamp(0.0, 255.0) as u8);
            v_plane.push((128.0 + 224.0 * cr).round().clamp(0.0, 255.0) as u8);
        }
    }
    (y_plane, u_plane, v_plane)
}

/// Encodes frames into a WebM file as they come.
pub struct Encoder {
    context: Context<u8>,
    width: u32,
    height: u32,
    fps: u32,
    blocks: Vec<Block>,
    frames: u64,
}

impl Encoder {
    /// An encoder of `width` × `height` (both even) at `fps`.
    pub fn new(width: u32, height: u32, fps: u32) -> Result<Self, String> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) || width < 16 || height < 16 {
            return Err("a video is at least 16 pixels a side, in even numbers".into());
        }
        let config = EncoderConfig {
            width: width as usize,
            height: height as usize,
            time_base: Rational::new(1, u64::from(fps.max(1))),
            bit_depth: 8,
            chroma_sampling: ChromaSampling::Cs420,
            pixel_range: PixelRange::Limited,
            color_description: Some(ColorDescription {
                color_primaries: ColorPrimaries::BT709,
                transfer_characteristics: TransferCharacteristics::BT709,
                matrix_coefficients: MatrixCoefficients::BT709,
            }),
            min_key_frame_interval: 12,
            max_key_frame_interval: u64::from(fps.max(1)) * 4,
            quantizer: 90,
            speed_settings: SpeedSettings::from_preset(10),
            ..Default::default()
        };
        let context = Config::new()
            .with_encoder_config(config)
            .new_context()
            .map_err(|e| format!("the video encoder refused its settings: {e}"))?;
        Ok(Encoder {
            context,
            width,
            height,
            fps: fps.max(1),
            blocks: Vec::new(),
            frames: 0,
        })
    }

    /// Adds a frame of sRGB RGBA pixels, rows from the top.
    pub fn push(&mut self, rgba: &[u8]) -> Result<(), String> {
        let (w, h) = (self.width as usize, self.height as usize);
        if rgba.len() != w * h * 4 {
            return Err("a frame of the wrong size".into());
        }
        let (y, u, v) = yuv(rgba, w, h);
        let mut frame = self.context.new_frame();
        frame.planes[0].copy_from_raw_u8(&y, w, 1);
        frame.planes[1].copy_from_raw_u8(&u, w / 2, 1);
        frame.planes[2].copy_from_raw_u8(&v, w / 2, 1);
        self.context
            .send_frame(frame)
            .map_err(|e| format!("the video encoder failed: {e}"))?;
        self.frames += 1;
        self.drain()
    }

    fn drain(&mut self) -> Result<(), String> {
        loop {
            match self.context.receive_packet() {
                Ok(packet) => {
                    let time = packet.input_frameno * 1000 / u64::from(self.fps);
                    self.blocks.push(Block {
                        data: packet.data,
                        key: packet.frame_type == FrameType::KEY,
                        time,
                    });
                }
                Err(EncoderStatus::Encoded) => continue,
                Err(EncoderStatus::NeedMoreData | EncoderStatus::LimitReached) => {
                    return Ok(());
                }
                Err(e) => return Err(format!("the video encoder failed: {e}")),
            }
        }
    }

    /// The finished file.
    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        self.context.flush();
        self.drain()?;
        if self.blocks.is_empty() {
            return Err("the video has no frames".into());
        }
        let av1c = self.context.container_sequence_header();
        let duration = self.frames as f64 * 1000.0 / f64::from(self.fps);
        Ok(container(
            self.width,
            self.height,
            &av1c,
            &self.blocks,
            duration,
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_variable_length() {
        assert_eq!(size(0), vec![0x80]);
        assert_eq!(size(126), vec![0xFE]);
        assert_eq!(size(127), vec![0x40, 0x7F]);
        assert_eq!(size(300), vec![0x41, 0x2C]);
        assert_eq!(uint(&[0xD7], 1), vec![0xD7, 0x81, 0x01]);
        assert_eq!(uint(&[0xE7], 0), vec![0xE7, 0x81, 0x00]);
    }

    #[test]
    fn a_short_video_is_a_webm_file() {
        let (w, h) = (64u32, 48u32);
        let mut encoder = Encoder::new(w, h, 12).unwrap();
        for k in 0..6u32 {
            let mut frame = vec![0u8; (w * h * 4) as usize];
            for (i, p) in frame.chunks_mut(4).enumerate() {
                let x = (i as u32 % w + k * 4) % w;
                p.copy_from_slice(&[(x * 4) as u8, 120, 200, 255]);
            }
            encoder.push(&frame).unwrap();
        }
        let file = encoder.finish().unwrap();
        assert_eq!(&file[..4], &[0x1A, 0x45, 0xDF, 0xA3]);
        let has = |needle: &[u8]| file.windows(needle.len()).any(|w| w == needle);
        assert!(has(b"webm"));
        assert!(has(b"V_AV1"));
        // Six blocks, the first a key frame.
        let blocks = file.windows(1).filter(|w| w[0] == 0xA3).count();
        assert!(blocks >= 6);
        assert!(Encoder::new(65, 48, 12).is_err());
    }

    #[test]
    fn colour_goes_to_yuv() {
        let white = vec![255u8; 2 * 2 * 4];
        let (y, u, v) = yuv(&white, 2, 2);
        assert_eq!(y, vec![235; 4]);
        assert_eq!((u[0], v[0]), (128, 128));
        let red: Vec<u8> = [255, 0, 0, 255].repeat(4);
        let (_, u, v) = yuv(&red, 2, 2);
        assert!(v[0] > 200 && u[0] < 128);
    }
}
