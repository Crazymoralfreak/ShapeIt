//! Writes a viewport image as a PPM file: `cargo run --example snapshot -- out.ppm`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::Color32;
use shapeit_render::camera::Camera;
use shapeit_render::viewport::{Headless, Scene, Style};

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "viewport.ppm".into());
    let (w, h) = (960, 600);
    let style = Style {
        background_top: Color32::from_rgb(0x2C, 0x30, 0x37),
        background_bottom: Color32::from_rgb(0x17, 0x19, 0x1C),
        grid_minor: Color32::from_rgb(0x38, 0x3C, 0x44),
        grid_major: Color32::from_rgb(0x5A, 0x61, 0x6B),
        axis_x: Color32::from_rgb(0xF2, 0x66, 0x5F),
        axis_y: Color32::from_rgb(0x6F, 0xCF, 0x62),
        axis_z: Color32::from_rgb(0x6A, 0xA6, 0xFF),
        high_contrast: false,
        realistic: false,
        exposure: 0.0,
        rotation: 0.0,
        environment: 0,
        transparent: false,
    };
    let scene = Scene {
        plane: None,
        shadows: Default::default(),
        camera: Camera::default(),
        style,
        width: w,
        height: h,
        pixels_per_point: 1.0,
        content: 0,
        section: None,
    };
    let pixels = Headless::new().unwrap().image(&scene).unwrap();
    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
    for p in pixels.chunks(4) {
        out.extend_from_slice(&p[..3]);
    }
    std::fs::write(path, out).unwrap();
}
