//! Shafts, bearings and toothed wheels: a deep groove ball bearing, a
//! plain shaft, a bushing for a press fit, an involute spur gear, a pulley
//! for a toothed belt and a sprocket for a roller chain. Each lies on the
//! xy plane around the z axis.

use std::f64::consts::{PI, TAU};

use shapeit_core::profile::Segment;
use shapeit_core::{Body, Result};

use crate::shapes::{circle, outer, prism, turned, union};
use crate::standards::{
    BEARING_NAMES, BELT_NAMES, CHAIN_NAMES, Groove, MATERIAL_NAMES, bearing_named, belt, chain,
    material_named,
};
use crate::{
    Category, Generator, Outcome, Values, angle, calc, choice, count, impossible, length, load,
    ratio,
};

fn material(v: &Values, name: &str) -> Result<&'static crate::standards::Material> {
    let text = v.text(name)?;
    material_named(text).ok_or_else(|| impossible(format!("there is no material {text}")))
}

fn polar(r: f64, a: f64) -> [f64; 2] {
    [r * a.cos(), r * a.sin()]
}

/// The bore of a wheel as a hole, none when `bore` is 0; it must leave a
/// rim to `limit`.
fn bore(bore: f64, limit: f64) -> Result<Vec<Vec<Segment>>> {
    if bore <= 0.0 {
        return Ok(vec![]);
    }
    if bore / 2.0 >= limit * 0.9 {
        return Err(impossible(format!(
            "a bore of {bore} mm leaves no rim; make it less than {:.1} mm",
            limit * 1.8
        )));
    }
    Ok(vec![circle([0.0, 0.0], bore / 2.0, true)])
}

fn the_bearing(v: &Values) -> Result<&'static crate::standards::Bearing> {
    let name = v.text("designation")?;
    bearing_named(name).ok_or_else(|| impossible(format!("there is no bearing {name}")))
}

fn build_bearing(v: &Values) -> Result<Body> {
    let b = the_bearing(v)?;
    let (ri, ro) = (b.d / 2.0, b.outer / 2.0);
    let ring = (ro - ri) * 0.25;
    let (r1, r2) = (ri + ring, ro - ring);
    let s = (b.width * 0.05).min(0.3);
    let w = b.width;
    turned(vec![
        [ri, 0.0],
        [r1, 0.0],
        [r1, s],
        [r2, s],
        [r2, 0.0],
        [ro, 0.0],
        [ro, w],
        [r2, w],
        [r2, w - s],
        [r1, w - s],
        [r1, w],
        [ri, w],
    ])
}

fn bearing_calc(v: &Values) -> Result<Vec<Outcome>> {
    calc::bearing(
        the_bearing(v)?,
        v.number("radial")?,
        v.number("axial")?,
        v.number("speed")?,
    )
}

fn build_shaft(v: &Values) -> Result<Body> {
    prism(
        circle([0.0, 0.0], v.number("diameter")? / 2.0, false),
        vec![],
        0.0,
        v.number("length")?,
    )
}

fn shaft_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::shaft(
        v.number("diameter")?,
        v.number("length")?,
        material(v, "material")?,
        v.number("torque")?,
        v.number("bending")?,
        v.number("force")?,
    ))
}

fn build_bushing(v: &Values) -> Result<Body> {
    let (d, outer_d) = (v.number("bore")?, v.number("outer")?);
    if outer_d <= d * 1.05 {
        return Err(impossible(format!(
            "the outer diameter {outer_d} mm must be more than the bore {d} mm"
        )));
    }
    prism(
        circle([0.0, 0.0], outer_d / 2.0, false),
        vec![circle([0.0, 0.0], d / 2.0, true)],
        0.0,
        v.number("length")?,
    )
}

fn bushing_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::press_fit(
        v.number("bore")?,
        v.number("outer")?,
        v.number("length")?,
        v.number("interference")?,
        material(v, "material")?,
        material(v, "shaft_material")?,
        v.number("friction")?,
    ))
}

/// The outline of an involute spur gear: module, teeth, pressure angle in
/// degrees and profile shift; counter-clockwise points.
pub(crate) fn gear_outline(m: f64, z: u32, alpha: f64, shift: f64) -> Result<Vec<[f64; 2]>> {
    let zf = f64::from(z);
    let a = alpha.to_radians();
    let r = m * zf / 2.0;
    let rb = r * a.cos();
    let ra = r + m * (1.0 + shift);
    let rf = r - m * (1.25 - shift);
    if rf <= m * 0.5 {
        return Err(impossible(format!(
            "{z} teeth of module {m} leave no body; use more teeth"
        )));
    }
    let inv = |t: f64| t.tan() - t;
    let psi = PI / (2.0 * zf) + 2.0 * shift * a.tan() / zf;
    let half = |rho: f64| psi + inv(a) - inv((rb / rho).clamp(-1.0, 1.0).acos());
    let start = rf.max(rb);
    if half(ra) <= 0.0 {
        return Err(impossible(
            "the teeth come to a point; use less profile shift",
        ));
    }
    let root_half = half(start);
    if TAU / zf - 2.0 * root_half <= 0.0 {
        return Err(impossible("the teeth overlap at the root"));
    }
    let k = 8;
    let mut points = Vec::with_capacity(z as usize * (2 * k + 12));
    for i in 0..z {
        let c = TAU * f64::from(i) / zf;
        if rf < rb {
            points.push(polar(rf, c - root_half));
        }
        for j in 0..=k {
            let rho = start + (ra - start) * j as f64 / k as f64;
            points.push(polar(rho, c - half(rho)));
        }
        let h = half(ra);
        for j in 1..4 {
            points.push(polar(ra, c - h + 2.0 * h * f64::from(j) / 4.0));
        }
        for j in (0..=k).rev() {
            let rho = start + (ra - start) * j as f64 / k as f64;
            points.push(polar(rho, c + half(rho)));
        }
        if rf < rb {
            points.push(polar(rf, c + root_half));
        }
        let gap = TAU / zf - 2.0 * root_half;
        for j in 1..4 {
            points.push(polar(rf, c + root_half + gap * f64::from(j) / 4.0));
        }
    }
    Ok(points)
}

fn build_gear(v: &Values) -> Result<Body> {
    let m = v.number("module")?;
    let z = v.count("teeth")?;
    let points = gear_outline(m, z, v.number("pressure_angle")?, v.number("shift")?)?;
    let rf = m * f64::from(z) / 2.0 - m * (1.25 - v.number("shift")?);
    prism(
        outer(points),
        bore(v.number("bore")?, rf)?,
        0.0,
        v.number("width")?,
    )
}

fn gear_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::gear(
        v.number("module")?,
        v.count("teeth")?,
        v.number("width")?,
        v.number("pressure_angle")?,
        v.number("torque")?,
        v.count("mating")?,
        material(v, "material")?,
    ))
}

/// The outline of a pulley for a toothed belt and its outside radius.
pub(crate) fn pulley_outline(b: &crate::standards::Belt, z: u32) -> Result<(Vec<Segment>, f64)> {
    let zf = f64::from(z);
    let od = (zf * b.pitch / PI) / 2.0 - b.offset;
    let mut out = Vec::new();
    let delta = match b.groove {
        Groove::Round { radius } => {
            let rc = od - b.depth + radius;
            let cos = (od * od + rc * rc - radius * radius) / (2.0 * od * rc);
            if !(-1.0..1.0).contains(&cos) {
                return Err(impossible("the grooves do not fit this pulley"));
            }
            cos.acos()
        }
        Groove::Trapezoid { top, .. } => top / 2.0 / od,
    };
    if TAU / zf - 2.0 * delta <= 0.0 {
        return Err(impossible(format!("{z} teeth are too few for {}", b.name)));
    }
    for i in 0..z {
        let c = TAU * f64::from(i) / zf;
        let s = polar(od, c - delta);
        let e = polar(od, c + delta);
        match b.groove {
            Groove::Round { radius } => {
                let rc = od - b.depth + radius;
                let center = polar(rc, c);
                let start = (s[1] - center[1]).atan2(s[0] - center[0]);
                let end = (e[1] - center[1]).atan2(e[0] - center[0]);
                let mut sweep = end - start;
                while sweep >= 0.0 {
                    sweep -= TAU;
                }
                out.push(Segment::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                });
            }
            Groove::Trapezoid { bottom, .. } => {
                let inner = od - b.depth;
                let half = bottom / 2.0 / inner;
                let b1 = polar(inner, c - half);
                let b2 = polar(inner, c + half);
                out.push(Segment::Line { a: s, b: b1 });
                out.push(Segment::Line { a: b1, b: b2 });
                out.push(Segment::Line { a: b2, b: e });
            }
        }
        out.push(Segment::Arc {
            center: [0.0, 0.0],
            radius: od,
            start: c + delta,
            sweep: TAU / zf - 2.0 * delta,
        });
    }
    Ok((out, od))
}

fn the_belt(v: &Values) -> Result<&'static crate::standards::Belt> {
    let name = v.text("belt")?;
    belt(name).ok_or_else(|| impossible(format!("there is no belt {name}")))
}

fn build_pulley(v: &Values) -> Result<Body> {
    let b = the_belt(v)?;
    let (outline, od) = pulley_outline(b, v.count("teeth")?)?;
    let width = v.number("width")?;
    let root = od - b.depth;
    let hole = bore(v.number("bore")?, root)?;
    if v.text("flanges")? == "no" {
        return prism(outline, hole, 0.0, width);
    }
    // Teeth and flanges joined whole, the bore cut through them once: bores
    // cut in each would meet along one cylinder, which no boolean likes.
    let flange = od + b.depth + 0.5;
    let rim = |z: f64| prism(circle([0.0, 0.0], flange, false), vec![], z, 1.0 + 0.3);
    let teeth = prism(outline, vec![], 0.0, width)?;
    let body = union(&teeth, &rim(-1.0)?)?;
    let body = union(&body, &rim(width - 0.3)?)?;
    let d = v.number("bore")?;
    if hole.is_empty() {
        return Ok(body);
    }
    let through = prism(
        circle([0.0, 0.0], d / 2.0, false),
        vec![],
        -2.0,
        width + 4.0,
    )?;
    crate::shapes::cut(&body, &through)
}

fn pulley_calc(v: &Values) -> Result<Vec<Outcome>> {
    calc::belt(
        the_belt(v)?.pitch,
        v.count("teeth")?,
        v.count("mating")?,
        v.number("centre")?,
    )
}

/// The outline of a sprocket for a roller chain (ISO 606 tooth form with
/// straight flanks) and its root radius.
pub(crate) fn sprocket_outline(c: &crate::standards::Chain, z: u32) -> (Vec<Segment>, f64) {
    let zf = f64::from(z);
    let d = c.pitch / (PI / zf).sin();
    let r = d / 2.0;
    let seat = 0.505 * c.roller + 0.069 * c.roller.cbrt();
    let tip = ((d + 1.25 * c.pitch - c.roller) + (d + c.pitch * (1.0 - 1.6 / zf) - c.roller)) / 4.0;
    let alpha = (140.0 - 90.0 / zf).to_radians();
    let tau = 0.25 * PI / zf;
    let mut out = Vec::new();
    for k in 0..z {
        let phi = TAU * f64::from(k) / zf;
        let center = polar(r, phi);
        let start = phi + PI + alpha / 2.0;
        out.push(Segment::Arc {
            center,
            radius: seat,
            start,
            sweep: -alpha,
        });
        let end_angle = start - alpha;
        let e = [
            center[0] + seat * end_angle.cos(),
            center[1] + seat * end_angle.sin(),
        ];
        let mid = phi + PI / zf;
        let t1 = polar(tip, mid - tau);
        out.push(Segment::Line { a: e, b: t1 });
        out.push(Segment::Arc {
            center: [0.0, 0.0],
            radius: tip,
            start: mid - tau,
            sweep: 2.0 * tau,
        });
        let next = phi + TAU / zf;
        let next_center = polar(r, next);
        let next_start = next + PI + alpha / 2.0;
        let s = [
            next_center[0] + seat * next_start.cos(),
            next_center[1] + seat * next_start.sin(),
        ];
        out.push(Segment::Line {
            a: polar(tip, mid + tau),
            b: s,
        });
    }
    (out, r - seat)
}

fn the_chain(v: &Values) -> Result<&'static crate::standards::Chain> {
    let name = v.text("chain")?;
    chain(name).ok_or_else(|| impossible(format!("there is no chain {name}")))
}

fn build_sprocket(v: &Values) -> Result<Body> {
    let c = the_chain(v)?;
    let (outline, root) = sprocket_outline(c, v.count("teeth")?);
    let width = if c.pitch <= 12.7 { 0.93 } else { 0.95 } * c.width;
    prism(outline, bore(v.number("bore")?, root)?, 0.0, width)
}

fn sprocket_calc(v: &Values) -> Result<Vec<Outcome>> {
    Ok(calc::chain(
        the_chain(v)?.pitch,
        v.count("teeth")?,
        v.count("mating")?,
        v.number("centre")?,
    ))
}

pub(crate) const BEARING: Generator = Generator {
    id: "bearing",
    label_key: "part-bearing",
    category: Category::Shafts,
    standard: "ISO 15 / ГОСТ 8338",
    summary: "Deep groove ball bearing by designation (608, 6204, …) lying on the xy plane; its life L10 from the loads.",
    params: &[
        choice("designation", "part-designation", "608", BEARING_NAMES),
        load("radial", "part-radial-load", "N", "500", 0.0, 1.0e7),
        load("axial", "part-axial-force", "N", "0", 0.0, 1.0e7),
        load("speed", "part-speed", "rpm", "1000", 0.0, 1.0e6),
    ],
    build: build_bearing,
    calculate: Some(bearing_calc),
};

pub(crate) const SHAFT: Generator = Generator {
    id: "shaft",
    label_key: "part-shaft",
    category: Category::Shafts,
    standard: "",
    summary: "Plain round shaft standing on the xy plane along +z; stresses, twist and deflection from the loads.",
    params: &[
        length("diameter", "part-diameter", "20", 1.0, 1000.0),
        length("length", "part-length", "100", 1.0, 10000.0),
        choice("material", "part-material", "steel_45", MATERIAL_NAMES),
        load("torque", "part-torque", "N·m", "50", 0.0, 1.0e7),
        load("bending", "part-bending-moment", "N·m", "0", 0.0, 1.0e7),
        load("force", "part-middle-force", "N", "0", 0.0, 1.0e8),
    ],
    build: build_shaft,
    calculate: Some(shaft_calc),
};

pub(crate) const BUSHING: Generator = Generator {
    id: "bushing",
    label_key: "part-bushing",
    category: Category::Shafts,
    standard: "ГОСТ 25346",
    summary: "Bushing or hub on the xy plane; the press fit on a solid shaft by the interference.",
    params: &[
        length("bore", "part-bore", "20", 0.5, 1000.0),
        length("outer", "part-outer-diameter", "40", 1.0, 2000.0),
        length("length", "part-length", "20", 0.5, 2000.0),
        load("interference", "part-interference", "µm", "20", 0.0, 1000.0),
        choice("material", "part-hub-material", "steel_45", MATERIAL_NAMES),
        choice(
            "shaft_material",
            "part-shaft-material",
            "steel_45",
            MATERIAL_NAMES,
        ),
        load("friction", "part-friction", "", "0.15", 0.01, 1.0),
    ],
    build: build_bushing,
    calculate: Some(bushing_calc),
};

pub(crate) const SPUR_GEAR: Generator = Generator {
    id: "spur_gear",
    label_key: "part-spur-gear",
    category: Category::Gears,
    standard: "ISO 53 / ГОСТ 13755",
    summary: "Involute spur gear on the xy plane around the z axis; tooth stresses from the torque and the mating gear.",
    params: &[
        ratio("module", "part-module", "1", 0.2, 50.0),
        count("teeth", "part-teeth", "20", 6, 300),
        length("width", "part-width", "8", 0.5, 1000.0),
        length("bore", "part-bore", "5", 0.0, 2000.0),
        angle("pressure_angle", "part-pressure-angle", "20", 14.5, 30.0),
        ratio("shift", "part-shift", "0", -0.5, 1.0),
        load("torque", "part-torque", "N·m", "2", 0.0, 1.0e7),
        count("mating", "part-mating-teeth", "40", 6, 1000),
        choice("material", "part-material", "steel_45", MATERIAL_NAMES),
    ],
    build: build_gear,
    calculate: Some(gear_calc),
};

pub(crate) const TIMING_PULLEY: Generator = Generator {
    id: "timing_pulley",
    label_key: "part-timing-pulley",
    category: Category::Gears,
    standard: "ISO 13050",
    summary: "Pulley for a toothed belt (GT2, GT3, HTD, T5) on the xy plane; the belt length for a second pulley.",
    params: &[
        choice("belt", "part-belt", "GT2", BELT_NAMES),
        count("teeth", "part-teeth", "20", 8, 300),
        length("width", "part-width", "7", 1.0, 500.0),
        length("bore", "part-bore", "5", 0.0, 500.0),
        choice("flanges", "part-flanges", "yes", &["yes", "no"]),
        count("mating", "part-mating-teeth", "20", 8, 1000),
        load("centre", "part-centre-distance", "mm", "100", 1.0, 1.0e5),
    ],
    build: build_pulley,
    calculate: Some(pulley_calc),
};

pub(crate) const SPROCKET: Generator = Generator {
    id: "sprocket",
    label_key: "part-sprocket",
    category: Category::Gears,
    standard: "ISO 606 / ГОСТ 591",
    summary: "Sprocket for a roller chain (05B…12B) on the xy plane; the chain length in links for a second sprocket.",
    params: &[
        choice("chain", "part-chain", "08B", CHAIN_NAMES),
        count("teeth", "part-teeth", "17", 9, 150),
        length("bore", "part-bore", "10", 0.0, 1000.0),
        count("mating", "part-mating-teeth", "34", 9, 1000),
        load("centre", "part-centre-distance", "mm", "300", 1.0, 1.0e5),
    ],
    build: build_sprocket,
    calculate: Some(sprocket_calc),
};
