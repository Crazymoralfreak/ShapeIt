//! Lighting environments of the realistic view (plan, phase 9): images of
//! the light coming from every direction, in the equirectangular layout of
//! HDR panoramas. The built-in ones are drawn here from a few numbers, so
//! they take no room in the installer and carry no image licence; a
//! person's own come from a Radiance `.hdr` file.

use shapeit_materials::Environment;

/// An environment image: linear RGB, rows from the zenith down to the
/// nadir, columns once round the horizon. Z is up.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvImage {
    pub width: u32,
    pub height: u32,
    pub texels: Vec<[f32; 3]>,
}

/// The widest environment kept; larger panoramas are scaled down: the
/// realistic view needs light, not a sharp backdrop.
pub const MAX_WIDTH: u32 = 1024;

fn smooth(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A soft rectangle of light round azimuth `az` and elevation `el`
/// (degrees), `w` × `h` degrees across, with soft edges `soft` degrees.
fn panel(azimuth: f32, elevation: f32, az: f32, el: f32, w: f32, h: f32, soft: f32) -> f32 {
    let mut da = (azimuth - az).abs() % 360.0;
    if da > 180.0 {
        da = 360.0 - da;
    }
    let de = (elevation - el).abs();
    (1.0 - smooth(w / 2.0 - soft, w / 2.0 + soft, da))
        * (1.0 - smooth(h / 2.0 - soft, h / 2.0 + soft, de))
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The light from azimuth and elevation (degrees) in `kind`.
fn radiance(kind: Environment, azimuth: f32, elevation: f32) -> [f32; 3] {
    match kind {
        Environment::Studio => {
            // A photo studio: a light sweep (cyclorama) round the model,
            // four broad softboxes all round so faces catch one from any
            // side, one over the top, and two dark flags low down that
            // give metal its contrast.
            let mut c = if elevation >= 0.0 {
                mix(
                    [0.30, 0.30, 0.31],
                    [0.42, 0.42, 0.44],
                    (elevation / 90.0).powf(0.7),
                )
            } else {
                mix(
                    [0.24, 0.24, 0.25],
                    [0.12, 0.12, 0.12],
                    (-elevation / 90.0).powf(0.6),
                )
            };
            for (az, k) in [(45.0, 6.0), (135.0, 3.0), (225.0, 4.0), (315.0, 2.5)] {
                c = add(
                    c,
                    [1.0, 0.98, 0.95],
                    k * panel(azimuth, elevation, az, 52.0, 30.0, 18.0, 4.0),
                );
            }
            c = add(
                c,
                [1.0, 1.0, 1.0],
                4.0 * panel(azimuth, elevation, 0.0, 84.0, 360.0, 16.0, 5.0),
            );
            // Below the horizon, what vertical faces seen from above
            // reflect: white cards and black flags in turn.
            for (az, k) in [(20.0, 2.2), (110.0, 1.6), (200.0, 2.0), (290.0, 1.4)] {
                c = add(
                    c,
                    [1.0, 1.0, 1.0],
                    k * panel(azimuth, elevation, az, -22.0, 34.0, 28.0, 6.0),
                );
            }
            for az in [65.0, 155.0, 245.0, 335.0] {
                let flag = panel(azimuth, elevation, az, -18.0, 26.0, 40.0, 5.0);
                c = mix(c, [0.03, 0.03, 0.035], 0.9 * flag);
            }
            c
        }
        Environment::Outdoor => {
            let mut c = if elevation >= 0.0 {
                let t = (elevation / 90.0).powf(0.6);
                mix([0.95, 1.05, 1.25], [0.25, 0.48, 1.0], t)
            } else {
                mix(
                    [0.34, 0.30, 0.24],
                    [0.18, 0.16, 0.13],
                    (-elevation / 90.0).powf(0.5),
                )
            };
            // The sun at azimuth 30°, elevation 40°: a small, very bright
            // disc and a glow round it.
            let (sa, se) = (30f32.to_radians(), 40f32.to_radians());
            let (a, e) = (azimuth.to_radians(), elevation.to_radians());
            let cos = se.sin() * e.sin() + se.cos() * e.cos() * (a - sa).cos();
            let angle = cos.clamp(-1.0, 1.0).acos().to_degrees();
            c = add(
                c,
                [1.0, 0.95, 0.85],
                900.0 * (1.0 - smooth(1.6, 2.4, angle)),
            );
            add(c, [1.0, 0.9, 0.7], 2.0 * (-angle / 12.0).exp())
        }
        Environment::Workshop => {
            let mut c = if elevation >= 0.0 {
                mix([0.30, 0.26, 0.21], [0.42, 0.40, 0.37], elevation / 90.0)
            } else {
                [0.16, 0.14, 0.12]
            };
            // Windows down one side.
            for k in 0..4 {
                let az = 50.0 + 26.0 * k as f32;
                c = add(
                    c,
                    [0.85, 0.92, 1.0],
                    5.0 * panel(azimuth, elevation, az, 24.0, 18.0, 26.0, 2.0),
                );
            }
            // Warm lamps under the ceiling.
            for k in 0..5 {
                let az = -150.0 + 72.0 * k as f32;
                c = add(
                    c,
                    [1.0, 0.78, 0.5],
                    14.0 * panel(azimuth, elevation, az, 62.0, 8.0, 6.0, 2.0),
                );
            }
            c
        }
        Environment::Showroom => {
            let mut c = if elevation >= 0.0 {
                [0.025, 0.025, 0.03]
            } else {
                [0.04, 0.04, 0.045]
            };
            c = add(
                c,
                [1.0, 1.0, 1.0],
                12.0 * panel(azimuth, elevation, 0.0, 32.0, 140.0, 3.0, 1.0),
            );
            c = add(
                c,
                [1.0, 1.0, 1.0],
                9.0 * panel(azimuth, elevation, 180.0, 25.0, 4.0, 70.0, 1.0),
            );
            add(
                c,
                [1.0, 1.0, 1.0],
                4.0 * panel(azimuth, elevation, 0.0, 88.0, 360.0, 4.0, 2.0),
            )
        }
    }
}

/// The built-in environment `kind`, `width` × `width / 2`.
pub fn builtin(kind: Environment, width: u32) -> EnvImage {
    let width = width.clamp(16, MAX_WIDTH);
    let height = width / 2;
    let mut texels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        let elevation = 90.0 - (y as f32 + 0.5) / height as f32 * 180.0;
        for x in 0..width {
            let azimuth = ((x as f32 + 0.5) / width as f32 - 0.5) * 360.0;
            texels.push(radiance(kind, azimuth, elevation));
        }
    }
    EnvImage {
        width,
        height,
        texels,
    }
}

/// A person's environment from a Radiance `.hdr` panorama, scaled down to
/// at most [`MAX_WIDTH`].
pub fn from_hdr(bytes: &[u8]) -> Result<EnvImage, String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Hdr)
        .map_err(|e| format!("not an HDR image: {e}"))?
        .to_rgb32f();
    let (w, h) = image.dimensions();
    if w < 8 || h < 4 {
        return Err("the HDR image is too small".into());
    }
    let mut env = EnvImage {
        width: w,
        height: h,
        texels: image.pixels().map(|p| p.0).collect(),
    };
    while env.width > MAX_WIDTH {
        env = half(&env);
    }
    // A panorama that is not 2:1 is stretched to it.
    if env.width != env.height * 2 {
        env = resample(&env, env.width, env.width / 2);
    }
    for t in &mut env.texels {
        for c in t.iter_mut() {
            if !c.is_finite() || *c < 0.0 {
                *c = 0.0;
            }
        }
    }
    Ok(env)
}

/// `env` at half the size, each texel the mean of four.
pub fn half(env: &EnvImage) -> EnvImage {
    let (w, h) = ((env.width / 2).max(1), (env.height / 2).max(1));
    let at = |x: u32, y: u32| {
        env.texels[(y.min(env.height - 1) * env.width + x.min(env.width - 1)) as usize]
    };
    let mut texels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                sum = add(sum, at(2 * x + dx, 2 * y + dy), 0.25);
            }
            texels.push(sum);
        }
    }
    EnvImage {
        width: w,
        height: h,
        texels,
    }
}

fn resample(env: &EnvImage, width: u32, height: u32) -> EnvImage {
    let mut texels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        let sy = ((y as f32 + 0.5) / height as f32 * env.height as f32) as u32;
        for x in 0..width {
            let sx = ((x as f32 + 0.5) / width as f32 * env.width as f32) as u32;
            texels.push(
                env.texels[(sy.min(env.height - 1) * env.width + sx.min(env.width - 1)) as usize],
            );
        }
    }
    EnvImage {
        width,
        height,
        texels,
    }
}

/// `rgb` packed as the shared-exponent format `Rgb9e5Ufloat`: three 9-bit
/// mantissas and one 5-bit exponent in 32 bits.
pub fn rgb9e5(rgb: [f32; 3]) -> u32 {
    const MANTISSA: i32 = 9;
    const BIAS: i32 = 15;
    let max_value = ((1 << MANTISSA) - 1) as f32 / (1 << MANTISSA) as f32 * 65536.0;
    let c = rgb.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, max_value)
        } else {
            0.0
        }
    });
    let largest = c[0].max(c[1]).max(c[2]);
    if largest <= 0.0 {
        return 0;
    }
    let mut exp = (largest.log2().floor() as i32).max(-BIAS - 1) + 1 + BIAS;
    let mut scale = 2f32.powi(exp - BIAS - MANTISSA);
    if (largest / scale + 0.5).floor() as i32 == 1 << MANTISSA {
        exp += 1;
        scale *= 2.0;
    }
    let m = c.map(|v| ((v / scale + 0.5).floor() as u32).min((1 << MANTISSA) - 1));
    m[0] | (m[1] << 9) | (m[2] << 18) | ((exp as u32) << 27)
}

/// The value packed by [`rgb9e5`].
pub fn rgb9e5_value(packed: u32) -> [f32; 3] {
    let exp = (packed >> 27) as i32;
    let scale = 2f32.powi(exp - 15 - 9);
    [
        (packed & 511) as f32 * scale,
        ((packed >> 9) & 511) as f32 * scale,
        ((packed >> 18) & 511) as f32 * scale,
    ]
}

/// The mip chain of `env` packed for the GPU, finest first, down to 4 × 2.
pub fn mips(env: &EnvImage) -> Vec<(u32, u32, Vec<u32>)> {
    let mut out = Vec::new();
    let mut level = env.clone();
    loop {
        out.push((
            level.width,
            level.height,
            level.texels.iter().map(|&t| rgb9e5(t)).collect(),
        ));
        if level.width <= 4 || level.height <= 2 {
            break;
        }
        level = half(&level);
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn shared_exponent_round_trips() {
        for v in [
            [0.0, 0.0, 0.0],
            [1.0, 0.5, 0.25],
            [900.0, 3.0, 0.01],
            [0.002, 0.004, 0.003],
        ] {
            let back = rgb9e5_value(rgb9e5(v));
            let largest = v[0].max(v[1]).max(v[2]);
            for k in 0..3 {
                assert!(
                    (back[k] - v[k]).abs() <= largest / 256.0 + 1e-6,
                    "{v:?} → {back:?}"
                );
            }
        }
    }

    #[test]
    fn builtin_environments_light_from_above() {
        for kind in Environment::ALL {
            let env = builtin(kind, 128);
            assert_eq!((env.width, env.height), (128, 64));
            let mean = |rows: std::ops::Range<u32>| {
                let mut sum = 0.0;
                let mut n = 0.0;
                for y in rows {
                    for x in 0..env.width {
                        let t = env.texels[(y * env.width + x) as usize];
                        sum += t[0] + t[1] + t[2];
                        n += 1.0;
                    }
                }
                sum / n
            };
            assert!(mean(0..32) > mean(32..64), "{kind:?}");
            let chain = mips(&env);
            assert_eq!(chain.last().map(|m| (m.0, m.1)), Some((4, 2)));
        }
        // The sun is far brighter than the sky round it.
        let sky = builtin(Environment::Outdoor, 512);
        let brightest = sky.texels.iter().map(|t| t[0]).fold(0.0f32, f32::max);
        assert!(brightest > 100.0);
    }

    #[test]
    fn an_hdr_file_is_read_and_a_bad_one_refused() {
        let env = builtin(Environment::Studio, 64);
        let mut bytes = Vec::new();
        let pixels: Vec<image::Rgb<f32>> = env.texels.iter().map(|&t| image::Rgb(t)).collect();
        image::codecs::hdr::HdrEncoder::new(&mut bytes)
            .encode(&pixels, env.width as usize, env.height as usize)
            .unwrap();
        let back = from_hdr(&bytes).unwrap();
        assert_eq!((back.width, back.height), (64, 32));
        assert!(from_hdr(b"not an image").is_err());
    }
}
