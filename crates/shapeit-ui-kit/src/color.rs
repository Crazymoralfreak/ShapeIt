//! Colour arithmetic: parsing, WCAG contrast, accent fitting, colour
//! blindness simulation and perceptual distance.

use egui::Color32;

/// Parses `#RRGGBB`.
/// `#RRGGBB` of `c`, alpha left out.
pub fn to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

pub fn parse_hex(text: &str) -> Option<Color32> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some(Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?))
}

fn to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.040_45 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    // In range 0..=255 after the clamp; the cast cannot overflow.
    (s * 255.0).round() as u8
}

pub fn linear(c: Color32) -> [f32; 3] {
    [to_linear(c.r()), to_linear(c.g()), to_linear(c.b())]
}

fn relative_luminance(c: Color32) -> f32 {
    let [r, g, b] = linear(c);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Contrast ratio of two opaque colours by WCAG 2.x, from 1 to 21.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let (la, lb) = (linear(a), linear(b));
    Color32::from_rgb(
        from_linear(la[0] + (lb[0] - la[0]) * t),
        from_linear(la[1] + (lb[1] - la[1]) * t),
        from_linear(la[2] + (lb[2] - la[2]) * t),
    )
}

const ON_LIGHT: Color32 = Color32::from_rgb(0x0B, 0x14, 0x24);

/// Darkens (light themes) or lightens (dark themes) `accent` until it reads
/// as text on every surface with `min` contrast and has a text colour on top
/// of it with the same contrast. Returns the accent and that text colour.
pub fn fit_accent(
    accent: Color32,
    surfaces: &[Color32],
    dark: bool,
    min: f32,
) -> (Color32, Color32) {
    let toward = if dark { Color32::WHITE } else { Color32::BLACK };
    let mut fitted = accent;
    for step in 0..=40u8 {
        fitted = mix(accent, toward, f32::from(step) / 40.0);
        if surfaces.iter().all(|s| contrast_ratio(fitted, *s) >= min) && best_on(fitted).1 >= min {
            break;
        }
    }
    (fitted, best_on(fitted).0)
}

fn best_on(background: Color32) -> (Color32, f32) {
    let white = contrast_ratio(Color32::WHITE, background);
    let dark = contrast_ratio(ON_LIGHT, background);
    if white >= dark {
        (Color32::WHITE, white)
    } else {
        (ON_LIGHT, dark)
    }
}

/// A kind of colour vision deficiency, simulated with the matrices of
/// Machado, Oliveira and Fernandes (2009) at full severity.
#[derive(Clone, Copy, Debug)]
pub enum Deficiency {
    Protanopia,
    Deuteranopia,
    Tritanopia,
}

impl Deficiency {
    pub const ALL: [Deficiency; 3] = [
        Deficiency::Protanopia,
        Deficiency::Deuteranopia,
        Deficiency::Tritanopia,
    ];

    fn matrix(self) -> [[f32; 3]; 3] {
        match self {
            Deficiency::Protanopia => [
                [0.152_286, 1.052_583, -0.204_868],
                [0.114_503, 0.786_281, 0.099_216],
                [-0.003_882, -0.048_116, 1.051_998],
            ],
            Deficiency::Deuteranopia => [
                [0.367_322, 0.860_646, -0.227_968],
                [0.280_085, 0.672_501, 0.047_413],
                [-0.011_820, 0.042_940, 0.968_881],
            ],
            Deficiency::Tritanopia => [
                [1.255_528, -0.076_749, -0.178_779],
                [-0.078_411, 0.930_809, 0.147_602],
                [0.004_733, 0.691_367, 0.303_900],
            ],
        }
    }

    /// How `c` looks with this deficiency, as linear RGB.
    pub fn simulate(self, c: Color32) -> [f32; 3] {
        let l = linear(c);
        let m = self.matrix();
        let row = |r: [f32; 3]| (r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).clamp(0.0, 1.0);
        [row(m[0]), row(m[1]), row(m[2])]
    }
}

/// CIELAB of a linear RGB colour (sRGB primaries, D65).
pub fn lab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb;
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    let f = |t: f32| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Euclidean distance in CIELAB (ΔE*76).
pub fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (la, lb) = (lab(a), lab(b));
    ((la[0] - lb[0]).powi(2) + (la[1] - lb[1]).powi(2) + (la[2] - lb[2]).powi(2)).sqrt()
}
