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

const REAL_THREAD: crate::Param = choice("thread", "part-real-thread", "no", &["no", "yes"]);

/// Steps round a turn of a thread, and along one pitch.
const AROUND: usize = 36;
const PER_PITCH: usize = 12;

/// Where the flank of the ISO 68-1 profile is at `u` (0..1 of a pitch):
/// 0 on the flat of the crest, 1 on the flat of the root.
fn profile(u: f64) -> f64 {
    let u = u.rem_euclid(1.0);
    let flank = |from: f64| ((u - from) / (5.0 / 16.0)).clamp(0.0, 1.0);
    if u < 9.0 / 16.0 {
        flank(1.0 / 8.0)
    } else {
        1.0 - flank(11.0 / 16.0)
    }
}

/// A rod along z from `from` to `to` with a right-hand metric thread up to
/// `threaded_to`, plain above it, chamfered into the thread at its lower
/// end.
fn threaded(m: &Metric, from: f64, to: f64, threaded_to: f64) -> Result<Body> {
    let (major, depth) = (m.d / 2.0, 0.6134 * m.pitch);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = ((to - from) / m.pitch * PER_PITCH as f64).ceil().max(2.0) as usize;
    if rows * AROUND > 200_000 {
        return Err(impossible("this thread is too long to show turn by turn"));
    }
    let mut points = Vec::with_capacity((rows + 1) * AROUND + 2);
    for row in 0..=rows {
        let z = from + (to - from) * row as f64 / rows as f64;
        for k in 0..AROUND {
            let turn = k as f64 / AROUND as f64;
            let r = if z <= threaded_to + 1e-9 {
                (major - depth * profile(z / m.pitch - turn)).min(major - depth + (z - from))
            } else {
                major
            };
            let a = turn * 2.0 * PI;
            points.push([r * a.cos(), r * a.sin(), z]);
        }
    }
    let (bottom, top) = (points.len(), points.len() + 1);
    points.push([0.0, 0.0, from]);
    points.push([0.0, 0.0, to]);
    let at = |row: usize, k: usize| row * AROUND + k % AROUND;
    let mut triangles = Vec::with_capacity(rows * AROUND * 2 + AROUND * 2);
    for row in 0..rows {
        for k in 0..AROUND {
            let (a, b) = (at(row, k), at(row, k + 1));
            let (c, d) = (at(row + 1, k + 1), at(row + 1, k));
            triangles.push(([a, b, c], 0));
            triangles.push(([a, c, d], 0));
        }
    }
    for k in 0..AROUND {
        triangles.push(([bottom, at(0, k + 1), at(0, k)], 1));
        triangles.push(([top, at(rows, k), at(rows, k + 1)], 2));
    }
    Body::from_triangles(&points, &triangles)
}

/// How much of a screw `l` long carries the thread (ISO 888), from its end.
fn thread_length(m: &Metric, l: f64) -> f64 {
    l.min(2.0 * m.d + 6.0)
}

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
    let body = if v.text("thread")? == "yes" {
        let head = turned(vec![[0.0, 0.0], [rk, 0.0], [rk, k], [0.0, k]])?;
        // Up into the head, below the bottom of the socket.
        let rod = threaded(m, -l, (k - t) / 2.0, -l + thread_length(m, l))?;
        union(&head, &rod)?
    } else {
        turned(vec![
            [0.0, -l],
            [r, -l],
            [r, 0.0],
            [rk, 0.0],
            [rk, k],
            [0.0, k],
        ])?
    };
    let socket = prism(outer(hexagon(s)), vec![], k - t, t + 1.0)?;
    cut(&body, &socket)
}

fn build_hex_bolt(v: &Values) -> Result<Body> {
    let m = size(v)?;
    let l = v.number("length")?;
    check_length(m, l)?;
    let [s, k, _] = hex_sizes(m, v.text("standard")?);
    let head = prism(outer(hexagon(s)), vec![], 0.0, k)?;
    let shank = if v.text("thread")? == "yes" {
        threaded(m, -l, k / 2.0, -l + thread_length(m, l))?
    } else {
        prism(
            circle([0.0, 0.0], m.d / 2.0, false),
            vec![],
            -l,
            l + k / 2.0,
        )?
    };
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
    if v.text("thread")? == "yes" {
        let blank = prism(outer(hexagon(s)), vec![], 0.0, height)?;
        let tap = threaded(m, -m.pitch * 2.0, height + m.pitch, height + m.pitch)?;
        return cut(&blank, &tap);
    }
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
        REAL_THREAD,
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
        REAL_THREAD,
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
        REAL_THREAD,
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
