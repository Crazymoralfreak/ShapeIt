//! Fasteners: screws, bolts, nuts, washers and parallel keys. A screw
//! stands with the face under its head on the xy plane, its shank down
//! along −z; a nut and a washer lie on the plane.

use std::f64::consts::PI;

use shapeit_core::profile::Segment;
use shapeit_core::{Body, Result};

use crate::shapes::{circle, cut, hexagon, outer, prism, turned, union};
use crate::standards::{
    MATERIAL_NAMES, METRIC_SIZES, Metric, PROPERTY_CLASSES, key_for, material_named, metric,
    property_class,
};
use crate::{Category, Generator, Outcome, Values, calc, choice, impossible, length, load};

const STANDARDS: &[&str] = &["iso", "gost"];

fn size(v: &Values) -> Result<&'static Metric> {
    let name = v.text("size")?;
    metric(name).ok_or_else(|| impossible(format!("there is no thread {name}")))
}

fn hex_sizes(m: &Metric, standard: &str) -> [f64; 3] {
    if standard == "gost" {
        m.hex_gost
    } else {
        m.hex_iso
    }
}

fn check_length(m: &Metric, length: f64) -> Result<()> {
    if length < m.d {
        return Err(impossible(format!(
            "a {} screw needs to be at least {} mm long",
            m.size, m.d
        )));
    }
    Ok(())
}

fn build_socket(v: &Values) -> Result<Body> {
    let m = size(v)?;
    let l = v.number("length")?;
    check_length(m, l)?;
    let [dk, k, s, t] = m.socket;
    let (r, rk) = (m.d / 2.0, dk / 2.0);
    let body = turned(vec![
        [0.0, -l],
        [r, -l],
        [r, 0.0],
        [rk, 0.0],
        [rk, k],
        [0.0, k],
    ])?;
    let socket = prism(outer(hexagon(s)), vec![], k - t, t + 1.0)?;
    cut(&body, &socket)
}

fn build_hex_bolt(v: &Values) -> Result<Body> {
    let m = size(v)?;
    let l = v.number("length")?;
    check_length(m, l)?;
    let [s, k, _] = hex_sizes(m, v.text("standard")?);
    let head = prism(outer(hexagon(s)), vec![], 0.0, k)?;
    let shank = prism(
        circle([0.0, 0.0], m.d / 2.0, false),
        vec![],
        -l,
        l + k / 2.0,
    )?;
    union(&head, &shank)
}

fn bolt_calc(v: &Values) -> Result<Vec<Outcome>> {
    let m = size(v)?;
    let class_name = v.text("class")?;
    let class = property_class(class_name)
        .ok_or_else(|| impossible(format!("there is no property class {class_name}")))?;
    let plate_name = v.text("plate_material")?;
    let plate = material_named(plate_name)
        .ok_or_else(|| impossible(format!("there is no material {plate_name}")))?;
    Ok(calc::bolt(
        m,
        class,
        v.number("axial")?,
        v.number("shear")?,
        v.number("plate")?,
        plate,
    ))
}

fn build_nut(v: &Values) -> Result<Body> {
    let m = size(v)?;
    let [s, _, height] = hex_sizes(m, v.text("standard")?);
    prism(
        outer(hexagon(s)),
        vec![circle([0.0, 0.0], m.d / 2.0, true)],
        0.0,
        height,
    )
}

fn build_washer(v: &Values) -> Result<Body> {
    let m = size(v)?;
    let [inner, outer_d, thickness] = m.washer;
    prism(
        circle([0.0, 0.0], outer_d / 2.0, false),
        vec![circle([0.0, 0.0], inner / 2.0, true)],
        0.0,
        thickness,
    )
}

/// A slot with round ends along x, centred on the origin: counter-clockwise
/// as an outer loop, clockwise as a hole.
pub(crate) fn stadium(center: [f64; 2], length: f64, width: f64, as_hole: bool) -> Vec<Segment> {
    let r = width / 2.0;
    let a = (length / 2.0 - r).max(0.0);
    let [x, y] = center;
    if a <= 1e-9 {
        return circle(center, r, as_hole);
    }
    if as_hole {
        vec![
            Segment::Line {
                a: [x - a, y + r],
                b: [x + a, y + r],
            },
            Segment::Arc {
                center: [x + a, y],
                radius: r,
                start: PI / 2.0,
                sweep: -PI,
            },
            Segment::Line {
                a: [x + a, y - r],
                b: [x - a, y - r],
            },
            Segment::Arc {
                center: [x - a, y],
                radius: r,
                start: -PI / 2.0,
                sweep: -PI,
            },
        ]
    } else {
        vec![
            Segment::Line {
                a: [x - a, y - r],
                b: [x + a, y - r],
            },
            Segment::Arc {
                center: [x + a, y],
                radius: r,
                start: -PI / 2.0,
                sweep: PI,
            },
            Segment::Line {
                a: [x + a, y + r],
                b: [x - a, y + r],
            },
            Segment::Arc {
                center: [x - a, y],
                radius: r,
                start: PI / 2.0,
                sweep: PI,
            },
        ]
    }
}

fn key_size(v: &Values) -> Result<&'static crate::standards::Key> {
    let d = v.number("shaft")?;
    key_for(d).ok_or_else(|| {
        impossible(format!(
            "there is no standard key for a shaft of {d} mm; keys are for 6 to 75 mm"
        ))
    })
}

fn build_key(v: &Values) -> Result<Body> {
    let k = key_size(v)?;
    let l = v.number("length")?;
    if l < k.width * 1.5 {
        return Err(impossible(format!(
            "a {}×{} key needs to be at least {} mm long",
            k.width,
            k.height,
            k.width * 1.5
        )));
    }
    prism(
        stadium([0.0, 0.0], l, k.width, false),
        vec![],
        0.0,
        k.height,
    )
}

fn key_calc(v: &Values) -> Result<Vec<Outcome>> {
    let k = key_size(v)?;
    let hub_name = v.text("hub_material")?;
    let hub = material_named(hub_name)
        .ok_or_else(|| impossible(format!("there is no material {hub_name}")))?;
    calc::key(
        v.number("shaft")?,
        v.number("length")?,
        k.width,
        k.height,
        k.shaft_depth,
        v.number("torque")?,
        hub,
    )
}

const BOLT_LOADS: [crate::Param; 5] = [
    choice("class", "part-class", "8.8", PROPERTY_CLASSES),
    load("axial", "part-axial-force", "N", "0", 0.0, 1.0e7),
    load("shear", "part-shear-force", "N", "0", 0.0, 1.0e7),
    load("plate", "part-plate", "mm", "5", 0.1, 1000.0),
    choice(
        "plate_material",
        "part-plate-material",
        "steel_st3",
        MATERIAL_NAMES,
    ),
];

pub(crate) const BOLT_SOCKET: Generator = Generator {
    id: "bolt_socket",
    label_key: "part-bolt-socket",
    category: Category::Fasteners,
    standard: "ISO 4762 / ГОСТ 11738",
    summary: "Socket head cap screw standing on the xy plane, shank down along -z; thread shown as its nominal cylinder.",
    params: &[
        choice("size", "part-size", "M6", METRIC_SIZES),
        length("length", "part-length", "20", 2.0, 500.0),
        BOLT_LOADS[0],
        BOLT_LOADS[1],
        BOLT_LOADS[2],
        BOLT_LOADS[3],
        BOLT_LOADS[4],
    ],
    build: build_socket,
    calculate: Some(bolt_calc),
};

pub(crate) const BOLT_HEX: Generator = Generator {
    id: "bolt_hex",
    label_key: "part-bolt-hex",
    category: Category::Fasteners,
    standard: "ISO 4017 / ГОСТ 7798",
    summary: "Hexagon head bolt standing on the xy plane, shank down along -z; `standard` iso or gost sets the head.",
    params: &[
        choice("size", "part-size", "M8", METRIC_SIZES),
        length("length", "part-length", "30", 2.0, 500.0),
        choice("standard", "part-standard", "iso", STANDARDS),
        BOLT_LOADS[0],
        BOLT_LOADS[1],
        BOLT_LOADS[2],
        BOLT_LOADS[3],
        BOLT_LOADS[4],
    ],
    build: build_hex_bolt,
    calculate: Some(bolt_calc),
};

pub(crate) const NUT_HEX: Generator = Generator {
    id: "nut_hex",
    label_key: "part-nut-hex",
    category: Category::Fasteners,
    standard: "ISO 4032 / ГОСТ 5915",
    summary: "Hexagon nut lying on the xy plane around the z axis.",
    params: &[
        choice("size", "part-size", "M8", METRIC_SIZES),
        choice("standard", "part-standard", "iso", STANDARDS),
    ],
    build: build_nut,
    calculate: None,
};

pub(crate) const WASHER: Generator = Generator {
    id: "washer",
    label_key: "part-washer",
    category: Category::Fasteners,
    standard: "ISO 7089 / ГОСТ 11371",
    summary: "Plain washer lying on the xy plane around the z axis.",
    params: &[choice("size", "part-size", "M8", METRIC_SIZES)],
    build: build_washer,
    calculate: None,
};

pub(crate) const KEY: Generator = Generator {
    id: "key",
    label_key: "part-key",
    category: Category::Fasteners,
    standard: "ISO/R 773 / ГОСТ 23360",
    summary: "Parallel key with round ends for a shaft of diameter `shaft`, lying on the xy plane along x.",
    params: &[
        length("shaft", "part-shaft-diameter", "25", 6.5, 75.0),
        length("length", "part-length", "20", 3.0, 400.0),
        load("torque", "part-torque", "N·m", "50", 0.0, 1.0e6),
        choice(
            "hub_material",
            "part-hub-material",
            "steel_45",
            MATERIAL_NAMES,
        ),
    ],
    build: build_key,
    calculate: Some(key_calc),
};
