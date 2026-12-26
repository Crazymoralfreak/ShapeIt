//! Engineering calculations on parts (Д-24). Each is an engineering
//! estimate by the formula of the standard named with the result, not a
//! full calculation by its method.

use std::f64::consts::PI;

use shapeit_core::Result;

use crate::impossible;
use crate::standards::{Bearing, Material, Metric};

/// One result of a calculation.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub name: &'static str,
    pub label_key: &'static str,
    pub value: f64,
    pub unit: &'static str,
    /// Where the formula comes from.
    pub standard: &'static str,
    /// A safety factor: 1 or more holds.
    pub safety: bool,
}

pub(crate) fn value(
    name: &'static str,
    label_key: &'static str,
    value: f64,
    unit: &'static str,
    standard: &'static str,
) -> Outcome {
    Outcome {
        name,
        label_key,
        value,
        unit,
        standard,
        safety: false,
    }
}

pub(crate) fn safety(
    name: &'static str,
    label_key: &'static str,
    value: f64,
    standard: &'static str,
) -> Outcome {
    Outcome {
        name,
        label_key,
        value,
        unit: "",
        standard,
        safety: true,
    }
}

/// A bolted joint: stress area, preload, tightening torque, and the safety
/// of the bolt in tension and of the joint in shear and bearing.
pub(crate) fn bolt(
    m: &Metric,
    class: [f64; 2],
    axial: f64,
    shear: f64,
    plate: f64,
    plate_material: &Material,
) -> Vec<Outcome> {
    let [_, yield_strength] = class;
    let area = m.stress_area();
    let preload = 0.7 * yield_strength * area;
    let torque = 0.2 * preload * m.d / 1000.0;
    let mut out = vec![
        value("stress_area", "calc-stress-area", area, "mm²", "ISO 898-1"),
        value("preload", "calc-preload", preload, "N", "VDI 2230"),
        value(
            "torque",
            "calc-tightening-torque",
            torque,
            "N·m",
            "VDI 2230, K = 0,2",
        ),
        safety(
            "tension_safety",
            "calc-tension-safety",
            yield_strength * area / (preload + 0.25 * axial),
            "VDI 2230",
        ),
    ];
    if shear > 0.0 {
        let shank = PI * m.d * m.d / 4.0;
        out.push(safety(
            "shear_safety",
            "calc-shear-safety",
            0.6 * yield_strength * shank / shear,
            "ГОСТ 27751",
        ));
        let pressure = shear / (m.d * plate);
        let allowed = 0.8 * plate_material.yield_strength.min(yield_strength);
        out.push(value(
            "bearing_pressure",
            "calc-bearing-pressure",
            pressure,
            "MPa",
            "ГОСТ 27751",
        ));
        out.push(safety(
            "bearing_safety",
            "calc-bearing-safety",
            allowed / pressure,
            "ГОСТ 27751",
        ));
    }
    out
}

/// A round shaft under torque and bending: stresses, the von Mises
/// equivalent and its safety, twist, and the deflection under a force in
/// the middle of a span of its length.
pub(crate) fn shaft(
    d: f64,
    length: f64,
    material: &Material,
    torque: f64,
    bending: f64,
    force: f64,
) -> Vec<Outcome> {
    let tau = 16.0 * torque * 1000.0 / (PI * d.powi(3));
    let sigma = 32.0 * bending * 1000.0 / (PI * d.powi(3));
    let equivalent = (sigma * sigma + 3.0 * tau * tau).sqrt();
    let polar = PI * d.powi(4) / 32.0;
    let twist = (torque * 1000.0 * length / (material.shear * 1000.0 * polar)).to_degrees();
    let mut out = vec![
        value(
            "shear_stress",
            "calc-shear-stress",
            tau,
            "MPa",
            "τ = 16T/πd³",
        ),
        value(
            "bending_stress",
            "calc-bending-stress",
            sigma,
            "MPa",
            "σ = 32M/πd³",
        ),
        value(
            "equivalent_stress",
            "calc-equivalent-stress",
            equivalent,
            "MPa",
            "von Mises",
        ),
        value("twist", "calc-twist", twist, "°", "φ = TL/GIp"),
    ];
    if equivalent > 0.0 {
        out.push(safety(
            "safety",
            "calc-safety",
            material.yield_strength / equivalent,
            "von Mises",
        ));
    }
    if force > 0.0 {
        let inertia = PI * d.powi(4) / 64.0;
        out.push(value(
            "deflection",
            "calc-deflection",
            force * length.powi(3) / (48.0 * material.young * 1000.0 * inertia),
            "mm",
            "f = FL³/48EI",
        ));
    }
    out
}

/// A parallel key: the bearing pressure on its working length and its
/// safety against the hub's allowed pressure.
pub(crate) fn key(
    shaft: f64,
    length: f64,
    width: f64,
    height: f64,
    shaft_depth: f64,
    torque: f64,
    hub: &Material,
) -> Result<Vec<Outcome>> {
    let working = length - width;
    if working <= 0.0 {
        return Err(impossible(format!(
            "the key is {length} mm long; it needs more than its width {width} mm"
        )));
    }
    let pressure = 2.0 * torque * 1000.0 / (shaft * (height - shaft_depth) * working);
    let mut out = vec![value(
        "bearing_pressure",
        "calc-bearing-pressure",
        pressure,
        "MPa",
        "ГОСТ 23360",
    )];
    if pressure > 0.0 {
        out.push(safety(
            "bearing_safety",
            "calc-bearing-safety",
            hub.bearing_pressure / pressure,
            "ГОСТ 23360",
        ));
    }
    Ok(out)
}

/// An interference fit of a solid shaft in a hub (Lamé): contact
/// pressure, the torque and axial force it holds, the hub's stress and its
/// safety.
#[allow(clippy::too_many_arguments)]
pub(crate) fn press_fit(
    d: f64,
    outer: f64,
    length: f64,
    interference_um: f64,
    hub: &Material,
    shaft: &Material,
    friction: f64,
) -> Vec<Outcome> {
    let ratio = (outer * outer + d * d) / (outer * outer - d * d);
    let c_hub = ratio + hub.poisson;
    let c_shaft = 1.0 - shaft.poisson;
    let delta = interference_um / 1000.0;
    let pressure = delta / (d * (c_hub / (hub.young * 1000.0) + c_shaft / (shaft.young * 1000.0)));
    let force = PI * d * length * pressure * friction;
    let torque = force * d / 2.0 / 1000.0;
    let hub_stress = pressure * ratio;
    let mut out = vec![
        value(
            "contact_pressure",
            "calc-contact-pressure",
            pressure,
            "MPa",
            "Lamé",
        ),
        value("torque", "calc-held-torque", torque, "N·m", "ГОСТ 25346"),
        value("axial_force", "calc-held-force", force, "N", "ГОСТ 25346"),
        value("hub_stress", "calc-hub-stress", hub_stress, "MPa", "Lamé"),
    ];
    if hub_stress > 0.0 {
        out.push(safety(
            "hub_safety",
            "calc-safety",
            hub.yield_strength / hub_stress,
            "Lamé",
        ));
    }
    out
}

/// A deep groove ball bearing: equivalent load, rating life L10 in
/// revolutions and hours, static safety (ISO 281, ISO 76).
pub(crate) fn bearing(b: &Bearing, radial: f64, axial: f64, speed: f64) -> Result<Vec<Outcome>> {
    if radial <= 0.0 && axial <= 0.0 {
        return Err(impossible("give a radial or an axial load"));
    }
    // e and Y by the axial load relative to the static rating.
    const TABLE: &[(f64, f64, f64)] = &[
        (0.014, 0.19, 2.30),
        (0.028, 0.22, 1.99),
        (0.056, 0.26, 1.71),
        (0.084, 0.28, 1.55),
        (0.11, 0.30, 1.45),
        (0.17, 0.34, 1.31),
        (0.28, 0.38, 1.15),
        (0.42, 0.42, 1.04),
        (0.56, 0.44, 1.00),
    ];
    let relative = axial / (b.static_rating * 1000.0);
    let (e, y) = TABLE
        .iter()
        .find(|(r, _, _)| relative <= *r)
        .map_or((0.44, 1.0), |&(_, e, y)| (e, y));
    let equivalent = if radial > 0.0 && axial / radial <= e {
        radial
    } else {
        0.56 * radial + y * axial
    };
    let life = (b.dynamic * 1000.0 / equivalent).powi(3);
    let static_load = radial.max(0.6 * radial + 0.5 * axial);
    let mut out = vec![
        value(
            "equivalent_load",
            "calc-equivalent-load",
            equivalent,
            "N",
            "ISO 281",
        ),
        value("life", "calc-life-revolutions", life, "10⁶", "ISO 281"),
    ];
    if speed > 0.0 {
        out.push(value(
            "life_hours",
            "calc-life-hours",
            life * 1.0e6 / (60.0 * speed),
            "h",
            "ISO 281",
        ));
    }
    out.push(safety(
        "static_safety",
        "calc-static-safety",
        b.static_rating * 1000.0 / static_load,
        "ISO 76",
    ));
    Ok(out)
}

/// A pair of spur gears: tangential force, tooth bending (Lewis) and
/// contact (Hertz) stresses and their safety.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gear(
    module: f64,
    teeth: u32,
    width: f64,
    pressure_angle: f64,
    torque: f64,
    mating: u32,
    material: &Material,
) -> Vec<Outcome> {
    let d = module * f64::from(teeth);
    let tangential = 2000.0 * torque / d;
    let bending = tangential / (width * module * crate::standards::lewis_factor(teeth));
    let a = pressure_angle.to_radians();
    let zone = (2.0 / (a.sin() * a.cos())).sqrt();
    let e = material.young * 1000.0;
    let elastic = (1.0 / (PI * 2.0 * (1.0 - material.poisson.powi(2)) / e)).sqrt();
    let u = f64::from(mating) / f64::from(teeth);
    let contact = elastic * zone * (tangential / (width * d) * (u + 1.0) / u).sqrt();
    let mut out = vec![
        value("pitch_diameter", "calc-pitch-diameter", d, "mm", "ISO 53"),
        value(
            "tangential_force",
            "calc-tangential-force",
            tangential,
            "N",
            "Ft = 2T/d",
        ),
        value(
            "bending_stress",
            "calc-tooth-bending",
            bending,
            "MPa",
            "Lewis",
        ),
        value(
            "contact_stress",
            "calc-tooth-contact",
            contact,
            "MPa",
            "ISO 6336-2",
        ),
    ];
    if tangential > 0.0 {
        out.push(safety(
            "bending_safety",
            "calc-bending-safety",
            material.gear[1] / bending,
            "Lewis",
        ));
        out.push(safety(
            "contact_safety",
            "calc-contact-safety",
            material.gear[0] / contact,
            "ISO 6336-2",
        ));
    }
    out
}

/// A toothed belt over two pulleys: its length, the nearest belt by teeth
/// and the centre distance that belt gives.
pub(crate) fn belt(pitch: f64, teeth: u32, other: u32, centre: f64) -> Result<Vec<Outcome>> {
    let d1 = f64::from(teeth) * pitch / PI;
    let d2 = f64::from(other) * pitch / PI;
    let length = 2.0 * centre + PI * (d1 + d2) / 2.0 + (d2 - d1).powi(2) / (4.0 * centre);
    let belt_teeth = (length / pitch).round();
    let belt_length = belt_teeth * pitch;
    let b = 2.0 * belt_length - PI * (d1 + d2);
    let root = b * b - 8.0 * (d2 - d1).powi(2);
    if root < 0.0 {
        return Err(impossible(
            "the pulleys are too close for a belt between them",
        ));
    }
    Ok(vec![
        value(
            "pitch_diameter",
            "calc-pitch-diameter",
            d1,
            "mm",
            "ISO 13050",
        ),
        value("belt_length", "calc-belt-length", length, "mm", "ISO 13050"),
        value("belt_teeth", "calc-belt-teeth", belt_teeth, "", "ISO 13050"),
        value(
            "centre_distance",
            "calc-centre-distance",
            (b + root.sqrt()) / 8.0,
            "mm",
            "ISO 13050",
        ),
    ])
}

/// A roller chain over two sprockets: the pitch diameter and the chain's
/// length in links, rounded up to an even number.
pub(crate) fn chain(pitch: f64, teeth: u32, other: u32, centre: f64) -> Vec<Outcome> {
    let (z1, z2) = (f64::from(teeth), f64::from(other));
    let d = pitch / (PI / z1).sin();
    let links =
        2.0 * centre / pitch + (z1 + z2) / 2.0 + pitch / centre * ((z2 - z1) / (2.0 * PI)).powi(2);
    let mut even = links.ceil();
    if even % 2.0 != 0.0 {
        even += 1.0;
    }
    vec![
        value("pitch_diameter", "calc-pitch-diameter", d, "mm", "ISO 606"),
        value("links", "calc-chain-links", even, "", "ISO 606"),
        value(
            "chain_length",
            "calc-chain-length",
            even * pitch,
            "mm",
            "ISO 606",
        ),
    ]
}

/// Shear modulus (MPa), Young's modulus (MPa) and tensile strength (MPa)
/// of spring wire of diameter `d`: patented steel wire (EN 10270-1 SH /
/// ГОСТ 9389) or stainless (EN 10270-3).
pub(crate) fn spring_wire(kind: &str, d: f64) -> [f64; 3] {
    let steel = 1980.0 - 380.0 * d.ln();
    match kind {
        "stainless" => [70_000.0, 185_000.0, 0.85 * steel],
        _ => [81_500.0, 206_000.0, steel],
    }
}

/// A helical compression or extension spring (EN 13906-1/2): rate,
/// deflection and stress under `force`, the safety against 0.5·Rm, and
/// for a compression spring its solid length and the force at it.
pub(crate) fn spring(
    wire: f64,
    mean: f64,
    coils: f64,
    free_length: Option<f64>,
    force: f64,
    material: [f64; 3],
) -> Vec<Outcome> {
    let [g, _, rm] = material;
    let rate = g * wire.powi(4) / (8.0 * mean.powi(3) * coils);
    let index = mean / wire;
    let correction = (index + 0.5) / (index - 0.75);
    let stress = correction * 8.0 * force * mean / (PI * wire.powi(3));
    let mut out = vec![
        value("rate", "calc-spring-rate", rate, "N/mm", "EN 13906-1"),
        value("index", "calc-spring-index", index, "", "EN 13906-1"),
        value(
            "deflection",
            "calc-deflection",
            force / rate,
            "mm",
            "EN 13906-1",
        ),
        value(
            "shear_stress",
            "calc-shear-stress",
            stress,
            "MPa",
            "EN 13906-1",
        ),
    ];
    if stress > 0.0 {
        out.push(safety(
            "safety",
            "calc-safety",
            0.5 * rm / stress,
            "EN 13906-1",
        ));
    }
    if let Some(free) = free_length {
        let solid = (coils + 2.0) * wire;
        out.push(value(
            "solid_length",
            "calc-solid-length",
            solid,
            "mm",
            "EN 13906-1",
        ));
        out.push(value(
            "solid_force",
            "calc-solid-force",
            rate * (free - solid).max(0.0),
            "N",
            "EN 13906-1",
        ));
    }
    out
}

/// A helical torsion spring (EN 13906-3): rate per degree, the angle and
/// bending stress under `moment` (N·mm), the safety against 0.7·Rm.
pub(crate) fn torsion_spring(
    wire: f64,
    mean: f64,
    coils: f64,
    moment: f64,
    material: [f64; 3],
) -> Vec<Outcome> {
    let [_, e, rm] = material;
    let rate = e * wire.powi(4) / (3667.0 * mean * coils);
    let index = mean / wire;
    let correction = (index + 0.07) / (index - 0.75);
    let stress = correction * 32.0 * moment / (PI * wire.powi(3));
    let mut out = vec![
        value("rate", "calc-torsion-rate", rate, "N·mm/°", "EN 13906-3"),
        value("angle", "calc-turn-angle", moment / rate, "°", "EN 13906-3"),
        value(
            "bending_stress",
            "calc-bending-stress",
            stress,
            "MPa",
            "EN 13906-3",
        ),
    ];
    if stress > 0.0 {
        out.push(safety(
            "safety",
            "calc-safety",
            0.7 * rm / stress,
            "EN 13906-3",
        ));
    }
    out
}

/// A cantilever snap fit of constant section: the deflection the material
/// allows, its ratio to the hook's height, and the forces to bend it and
/// to push it in (Bayer).
pub(crate) fn snap(
    length: f64,
    thickness: f64,
    width: f64,
    hook: f64,
    lead_in: f64,
    material: &Material,
) -> Vec<Outcome> {
    let allowed = 0.67 * material.strain * length * length / thickness;
    let bend = width * thickness * thickness * material.young * 1000.0 * material.strain
        / (6.0 * length)
        * (hook / allowed).min(1.0);
    let friction = 0.3;
    let t = lead_in.to_radians().tan();
    let push = bend * (friction + t) / (1.0 - friction * t).max(0.05);
    vec![
        value(
            "allowed_deflection",
            "calc-allowed-deflection",
            allowed,
            "mm",
            "Bayer",
        ),
        safety("safety", "calc-safety", allowed / hook, "Bayer"),
        value("bend_force", "calc-bend-force", bend, "N", "Bayer"),
        value("push_force", "calc-push-force", push, "N", "Bayer"),
    ]
}
