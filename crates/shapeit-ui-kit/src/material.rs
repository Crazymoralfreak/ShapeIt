//! Samples of materials.

use egui::{Color32, Stroke, pos2, vec2};

fn scale(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (f32::from(v) * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// How a material looks, for [`material_ball`].
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub colour: [u8; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub opacity: f32,
}

/// The colour of a material or a painted body: data of the document, not a
/// colour of the theme.
pub fn material_colour([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The colour of a value from 0 to 1 on the scale of a stress map: blue,
/// cyan, green, yellow, red. A scale of data, the same in every theme.
pub fn heat_colour(t: f32) -> Color32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let stops: [[f32; 3]; 5] = [
        [40.0, 70.0, 220.0],
        [30.0, 180.0, 210.0],
        [60.0, 180.0, 75.0],
        [240.0, 205.0, 40.0],
        [220.0, 45.0, 40.0],
    ];
    let at = t * 4.0;
    let i = (at as usize).min(3);
    let f = at - i as f32;
    let mix = |k: usize| (stops[i][k] + (stops[i + 1][k] - stops[i][k]) * f) as u8;
    Color32::from_rgb(mix(0), mix(1), mix(2))
}

/// A little lit ball of `look`: the sample of a material.
pub fn material_ball(painter: &egui::Painter, centre: egui::Pos2, r: f32, look: Sample) {
    let base = material_colour(look.colour);
    let alpha = (look.opacity.clamp(0.0, 1.0) * 255.0) as u8;
    if look.opacity < 0.999 {
        // A checker behind glass shows that it is clear.
        let s = r * 0.5;
        for i in 0..4 {
            for j in 0..4 {
                let dark = (i + j) % 2 == 0;
                let min = pos2(centre.x - r + i as f32 * s, centre.y - r + j as f32 * s);
                let cell = egui::Rect::from_min_size(min, vec2(s, s));
                if cell.center().distance(centre) < r {
                    painter.rect_filled(
                        cell,
                        0.0,
                        if dark {
                            Color32::from_gray(150)
                        } else {
                            Color32::from_gray(225)
                        },
                    );
                }
            }
        }
    }
    let shine = 1.0 - look.roughness.clamp(0.0, 1.0);
    let rim = scale(base, 0.45 + 0.2 * (1.0 - look.metallic));
    let lit = mix(
        scale(base, 1.15),
        Color32::WHITE,
        0.15 + 0.25 * look.metallic,
    );
    let steps = 14;
    for k in 0..steps {
        let t = k as f32 / (steps - 1) as f32;
        let radius = r * (1.0 - t * 0.8);
        let offset = vec2(-1.0, -1.0) * (t * r * 0.28);
        let c = mix(rim, lit, t.powf(0.8));
        painter.circle_filled(
            centre + offset,
            radius,
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha.max(70)),
        );
    }
    let spot = (shine * 220.0) as u8;
    if spot > 10 {
        painter.circle_filled(
            centre + vec2(-0.35 * r, -0.4 * r),
            r * (0.12 + 0.18 * look.roughness),
            Color32::from_rgba_unmultiplied(255, 255, 255, spot),
        );
    }
    painter.circle_stroke(centre, r, Stroke::new(1.0, Color32::from_black_alpha(40)));
}
