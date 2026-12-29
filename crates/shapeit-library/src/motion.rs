//! Parts that move: helical springs (compression, extension, torsion) and a
//! disc cam by its follower's law of motion. A spring stands on the xy
//! plane around the z axis; its wire is a mesh along the helix.

use std::f64::consts::{PI, TAU};

use shapeit_core::{Body, Result};

use crate::shapes::{circle, outer, prism, tube};
use crate::{
    Category, Generator, Outcome, Values, angle, calc, choice, impossible, length, load, ratio,
};

/// Points of the wire per turn and around it.
const PER_TURN: usize = 24;
const SIDES: usize = 10;

fn helix(radius: f64, turns: (f64, f64), z: impl Fn(f64) -> f64) -> Vec<[f64; 3]> {
    let (from, to) = turns;
    let steps = (((to - from) * PER_TURN as f64).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let t = from + (to - from) * i as f64 / steps as f64;
            let a = TAU * t;
            [radius * a.cos(), radius * a.sin(), z(t)]
        })
        .collect()
}

fn wire_and_mean(v: &Values) -> Result<(f64, f64)> {
    let (d, mean) = (v.number("wire")?, v.number("mean")?);
    if mean < 2.5 * d {
        return Err(impossible(format!(
            "a mean diameter of {mean} mm is too small for {d} mm wire; make it at least {}",
            2.5 * d
        )));
    }
    Ok((d, mean))
}

fn shifted(mut path: Vec<[f64; 3]>, wire: f64) -> Vec<[f64; 3]> {
    let low = path.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    for p in &mut path {
        p[2] += wire / 2.0 - low;
    }
    path
}

fn build_compression(v: &Values) -> Result<Body> {
    let (d, mean) = wire_and_mean(v)?;
    let n = v.number("coils")?;
    let free = v.number("free_length")?;
    let closed = v.text("ends")? == "closed";
    let gap = 1.05 * d;
    let (dead, pitch) = if closed {
        (1.0, (free - d - 2.0 * gap) / n)
    } else {
        (0.0, (free - d) / n)
    };
    if pitch < gap {
        return Err(impossible(format!(
            "a free length of {free} mm makes the coils touch; make it at least {:.1} mm",
            d + 2.0 * dead * gap + n * gap
        )));
    }
    let r = mean / 2.0;
    let z = |t: f64| {
        if t <= dead {
            t * gap
        } else if t <= dead + n {
            dead * gap + (t - dead) * pitch
        } else {
            dead * gap + n * pitch + (t - dead - n) * gap
        }
    };
    let path = helix(r, (0.0, n + 2.0 * dead), z);
    tube(&shifted(path, d), d / 2.0, SIDES)
}

fn build_extension(v: &Values) -> Result<Body> {
    let (d, mean) = wire_and_mean(v)?;
    let n = v.number("coils")?.round().max(1.0);
    let r = mean / 2.0;
    let gap = 1.05 * d;
    let top = n * gap;
    let mut path = Vec::new();
    // The lower loop, in the xz plane below the coils, then up into them.
    for i in 0..=12 {
        let phi = PI + PI * f64::from(i) / 12.0;
        path.push([r * phi.cos(), 0.0, -d + r * phi.sin()]);
    }
    path.extend(helix(r, (0.0, n), |t| t * gap));
    for i in 0..=12 {
        let phi = PI * f64::from(i) / 12.0;
        path.push([r * phi.cos(), 0.0, top + d + r * phi.sin()]);
    }
    tube(&shifted(path, d), d / 2.0, SIDES)
}

fn build_torsion(v: &Values) -> Result<Body> {
    let (d, mean) = wire_and_mean(v)?;
    let n = v.number("coils")?;
    let leg = v.number("leg")?;
    let r = mean / 2.0;
    let gap = 1.05 * d;
    let turn = n + v.number("leg_angle")? / 360.0;
    let mut path = vec![[r, -leg, 0.0]];
    path.extend(helix(r, (0.0, turn), |t| t * gap));
    let end = TAU * turn;
    let last = [r * end.cos(), r * end.sin(), turn * gap];
    path.push([
        last[0] - leg * end.sin(),
        last[1] + leg * end.cos(),
        last[2],
    ]);
    tube(&shifted(path, d), d / 2.0, SIDES)
}

fn spring_material(v: &Values) -> Result<[f64; 3]> {
    Ok(calc::spring_wire(v.text("material")?, v.number("wire")?))
}

fn compression_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::spring(
        v.number("wire")?,
        v.number("mean")?,
        v.number("coils")?,
        Some(v.number("free_length")?),
        v.number("force")?,
        spring_material(v)?,
    ))
}

fn extension_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::spring(
        v.number("wire")?,
        v.number("mean")?,
        v.number("coils")?.round().max(1.0),
        None,
        v.number("force")?,
        spring_material(v)?,
    ))
}

fn torsion_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::torsion_spring(
        v.number("wire")?,
        v.number("mean")?,
        v.number("coils")?,
        v.number("moment")?,
        spring_material(v)?,
    ))
}

/// The follower's lift as a fraction of the rise, at a fraction `x` of
/// the rise's angle.
fn law(name: &str, x: f64) -> f64 {
    match name {
        "cycloidal" => x - (TAU * x).sin() / TAU,
        "polynomial" => x.powi(3) * (10.0 - 15.0 * x + 6.0 * x * x),
        _ => (1.0 - (PI * x).cos()) / 2.0,
    }
}

/// The lift at `theta` degrees: rise, dwell, return, dwell.
fn lift(v: &Values, theta: f64) -> Result<f64> {
    let h = v.number("lift")?;
    let (rise, dwell, back) = (v.number("rise")?, v.number("dwell")?, v.number("return")?);
    let law_name = v.text("law")?;
    Ok(if theta < rise {
        h * law(law_name, theta / rise)
    } else if theta < rise + dwell {
        h
    } else if theta < rise + dwell + back {
        h * (1.0 - law(law_name, (theta - rise - dwell) / back))
    } else {
        0.0
    })
}

const CAM_POINTS: usize = 360;

/// Points of a closed curve in the plane.
type Curve = Vec<[f64; 2]>;

/// Points of the cam's pitch curve (the roller's centre) and of its
/// profile.
fn cam_curves(v: &Values) -> Result<(Curve, Curve)> {
    let (rise, dwell, back) = (v.number("rise")?, v.number("dwell")?, v.number("return")?);
    if rise + dwell + back > 360.0 {
        return Err(impossible(format!(
            "rise, dwell and return add up to {}°; they must fit in 360°",
            rise + dwell + back
        )));
    }
    let base = v.number("base")?;
    let roller = v.number("roller")?;
    let mut pitch = Vec::with_capacity(CAM_POINTS);
    for i in 0..CAM_POINTS {
        let theta = 360.0 * i as f64 / CAM_POINTS as f64;
        let r = base + roller + lift(v, theta)?;
        let a = theta.to_radians();
        pitch.push([r * a.cos(), r * a.sin()]);
    }
    if roller <= 0.0 {
        return Ok((pitch.clone(), pitch));
    }
    let n = pitch.len();
    let mut profile = Vec::with_capacity(n);
    for i in 0..n {
        let (p, q) = (pitch[(i + n - 1) % n], pitch[(i + 1) % n]);
        let (tx, ty) = (q[0] - p[0], q[1] - p[1]);
        let l = tx.hypot(ty).max(1e-12);
        // Counter-clockwise curve: the inward normal is the tangent turned left.
        let (nx, ny) = (-ty / l, tx / l);
        profile.push([pitch[i][0] + nx * roller, pitch[i][1] + ny * roller]);
    }
    // A roller larger than the sharpest bend undercuts the cam: the profile
    // then runs backwards somewhere.
    for i in 0..n {
        let (a, b) = (profile[i], profile[(i + 1) % n]);
        let (pa, pb) = (pitch[i], pitch[(i + 1) % n]);
        let along = (b[0] - a[0]) * (pb[0] - pa[0]) + (b[1] - a[1]) * (pb[1] - pa[1]);
        if along <= 0.0 {
            return Err(impossible(
                "the roller is larger than the cam's sharpest bend; use a smaller roller or a larger base circle",
            ));
        }
    }
    Ok((pitch, profile))
}

fn build_cam(v: &Values) -> Result<Body> {
    let (_, profile) = cam_curves(v)?;
    let base = v.number("base")?;
    let bore = v.number("bore")?;
    let holes = if bore > 0.0 {
        if bore / 2.0 >= base * 0.8 {
            return Err(impossible(format!(
                "a bore of {bore} mm leaves no rim in a base circle of radius {base} mm"
            )));
        }
        vec![circle([0.0, 0.0], bore / 2.0, true)]
    } else {
        vec![]
    };
    prism(outer(profile), holes, 0.0, v.number("thickness")?)
}

/// The largest pressure angle between the follower's path and the cam's
/// normal: above 30° a translating follower may jam.
fn cam_calc(v: &Values) -> Result<Vec<Outcome>> {
    let base = v.number("base")? + v.number("roller")?;
    let mut worst: f64 = 0.0;
    let step = 0.25;
    let mut theta = 0.0;
    while theta < 360.0 {
        let s = lift(v, theta)?;
        let ds = (lift(v, (theta + step).min(359.999))? - lift(v, (theta - step).max(0.0))?)
            / (2.0 * step).to_radians();
        worst = worst.max((ds / (base + s)).atan().abs().to_degrees());
        theta += step;
    }
    Ok(vec![
        calc::value(
            "pressure_angle",
            "calc-pressure-angle",
            worst,
            "°",
            "tan φ = s′/(r₀ + s)",
        ),
        calc::safety(
            "safety",
            "calc-pressure-safety",
            30.0 / worst.max(1e-9),
            "≤ 30°",
        ),
    ])
}

const WIRE_MATERIALS: &[&str] = &["steel", "stainless"];

pub(crate) const SPRING_COMPRESSION: Generator = Generator {
    id: "spring_compression",
    label_key: "part-spring-compression",
    category: Category::Springs,
    standard: "EN 13906-1 / ГОСТ 13765",
    summary: "Helical compression spring standing on the xy plane around the z axis; rate, stress and solid length from the force.",
    params: &[
        length("wire", "part-wire", "1", 0.1, 50.0),
        length("mean", "part-mean-diameter", "10", 0.5, 1000.0),
        ratio("coils", "part-active-coils", "6", 1.0, 100.0),
        length("free_length", "part-free-length", "30", 1.0, 5000.0),
        choice("ends", "part-ends", "closed", &["closed", "open"]),
        choice("material", "part-wire-material", "steel", WIRE_MATERIALS),
        load("force", "part-force", "N", "10", 0.0, 1.0e6),
    ],
    build: build_compression,
    calculate: Some(compression_calc),
};

pub(crate) const SPRING_EXTENSION: Generator = Generator {
    id: "spring_extension",
    label_key: "part-spring-extension",
    category: Category::Springs,
    standard: "EN 13906-2",
    summary: "Helical extension spring with a loop at each end, standing along the z axis; rate and stress from the force.",
    params: &[
        length("wire", "part-wire", "1", 0.1, 50.0),
        length("mean", "part-mean-diameter", "8", 0.5, 1000.0),
        ratio("coils", "part-coils", "12", 1.0, 200.0),
        choice("material", "part-wire-material", "steel", WIRE_MATERIALS),
        load("force", "part-force", "N", "10", 0.0, 1.0e6),
    ],
    build: build_extension,
    calculate: Some(extension_calc),
};

pub(crate) const SPRING_TORSION: Generator = Generator {
    id: "spring_torsion",
    label_key: "part-spring-torsion",
    category: Category::Springs,
    standard: "EN 13906-3",
    summary: "Helical torsion spring with two straight legs, around the z axis; rate, angle and stress from the moment.",
    params: &[
        length("wire", "part-wire", "1", 0.1, 50.0),
        length("mean", "part-mean-diameter", "8", 0.5, 1000.0),
        ratio("coils", "part-coils", "5", 1.0, 100.0),
        length("leg", "part-leg", "15", 0.5, 1000.0),
        angle("leg_angle", "part-leg-angle", "90", 0.0, 359.0),
        choice("material", "part-wire-material", "steel", WIRE_MATERIALS),
        load("moment", "part-moment", "N·mm", "100", 0.0, 1.0e8),
    ],
    build: build_torsion,
    calculate: Some(torsion_calc),
};

pub(crate) const CAM: Generator = Generator {
    id: "cam",
    label_key: "part-cam",
    category: Category::Gears,
    standard: "",
    summary: "Disc cam on the xy plane for a translating follower: rise, dwell, return by a harmonic, cycloidal or 3-4-5 polynomial law; its largest pressure angle.",
    params: &[
        length("base", "part-base-radius", "20", 1.0, 1000.0),
        length("lift", "part-lift", "8", 0.1, 1000.0),
        angle("rise", "part-rise-angle", "120", 1.0, 359.0),
        angle("dwell", "part-dwell-angle", "60", 0.0, 358.0),
        angle("return", "part-return-angle", "120", 1.0, 359.0),
        choice(
            "law",
            "part-motion-law",
            "cycloidal",
            &["harmonic", "cycloidal", "polynomial"],
        ),
        length("roller", "part-roller-radius", "5", 0.0, 500.0),
        length("thickness", "part-thickness", "8", 0.5, 1000.0),
        length("bore", "part-bore", "8", 0.0, 1000.0),
    ],
    build: build_cam,
    calculate: Some(cam_calc),
};
