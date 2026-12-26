//! Fasteners: screws, bolts, nuts, washers and parallel keys. A screw
//! stands with the face under its head on the xy plane, its shank down
//! along −z; a set screw, which has no head, with its socket end there; a
//! nut and a washer lie on the plane.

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
                (major - depth * shapeit_core::thread::profile(z / m.pitch - turn))
                    .min(major - depth + (z - from))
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

/// Set screws with a hexagon socket and a flat point by thread size: socket
/// across flats, point diameter and socket depth in mm (ISO 4026, ГОСТ 8878).
const SET_SCREWS: &[(&str, [f64; 3])] = &[
    ("M2", [0.9, 1.0, 1.2]),
    ("M2.5", [1.3, 1.5, 1.5]),
    ("M3", [1.5, 2.0, 2.0]),
    ("M4", [2.0, 2.5, 2.5]),
    ("M5", [2.5, 3.5, 3.0]),
    ("M6", [3.0, 4.0, 3.5]),
    ("M8", [4.0, 5.5, 5.0]),
    ("M10", [5.0, 7.0, 6.0]),
    ("M12", [6.0, 8.5, 8.0]),
    ("M16", [8.0, 12.0, 10.0]),
    ("M20", [10.0, 15.0, 12.0]),
    ("M24", [12.0, 18.0, 15.0]),
];

fn build_set_screw(v: &Values) -> Result<Body> {
    let m = size(v)?;
    let l = v.number("length")?;
    check_length(m, l)?;
    let [s, point, t] = SET_SCREWS
        .iter()
        .find(|(size, _)| *size == m.size)
        .map(|(_, sizes)| *sizes)
        .ok_or_else(|| impossible(format!("there is no set screw {}", m.size)))?;
    let (r, rp) = (m.d / 2.0, point / 2.0);
    let body = if v.text("thread")? == "yes" {
        // The thread runs out into the flat point by itself.
        threaded(m, -l, 0.0, 0.0)?
    } else {
        turned(vec![
            [0.0, -l],
            [rp, -l],
            [r, -l + (r - rp)],
            [r, 0.0],
            [0.0, 0.0],
        ])?
    };
    let socket = prism(outer(hexagon(s)), vec![], -t, t + 1.0)?;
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

/// Spring lock washers by thread size: hole, outside and thickness in mm
/// (DIN 127 B, ГОСТ 6402 of the normal series).
const SPRING_WASHERS: &[(&str, [f64; 3])] = &[
    ("M2", [2.1, 4.4, 0.5]),
    ("M2.5", [2.6, 5.1, 0.6]),
    ("M3", [3.1, 6.2, 0.8]),
    ("M4", [4.1, 7.6, 0.9]),
    ("M5", [5.1, 9.2, 1.2]),
    ("M6", [6.1, 11.8, 1.6]),
    ("M8", [8.1, 14.8, 2.0]),
    ("M10", [10.2, 18.1, 2.2]),
    ("M12", [12.2, 21.1, 2.5]),
    ("M16", [16.2, 27.4, 3.5]),
    ("M20", [20.2, 33.6, 4.0]),
    ("M24", [24.5, 40.0, 5.0]),
];

/// The opening of a spring washer, in turns of a circle.
const SPRING_GAP: f64 = 1.0 / 18.0;

/// A split ring whose ends stand one thickness apart.
fn build_spring_washer(v: &Values) -> Result<Body> {
    let name = size(v)?.size;
    let [inner, outer_d, s] = SPRING_WASHERS
        .iter()
        .find(|(size, _)| *size == name)
        .map(|(_, sizes)| *sizes)
        .ok_or_else(|| impossible(format!("there is no spring washer {name}")))?;
    let (r1, r2) = (inner / 2.0, outer_d / 2.0);
    const STEPS: usize = 72;
    let mut points = Vec::with_capacity((STEPS + 1) * 4);
    for i in 0..=STEPS {
        let along = i as f64 / STEPS as f64;
        let a = (SPRING_GAP / 2.0 + along * (1.0 - SPRING_GAP)) * 2.0 * PI;
        let (sin, cos) = a.sin_cos();
        let z = s * along;
        for (r, z) in [(r1, z), (r2, z), (r2, z + s), (r1, z + s)] {
            points.push([r * cos, r * sin, z]);
        }
    }
    let mut triangles = Vec::with_capacity(STEPS * 8 + 4);
    // Bottom, outside, top, inside: the sides of the section in turn.
    for i in 0..STEPS {
        let (here, next) = (i * 4, (i + 1) * 4);
        for ((a, b), face) in [(0, 1), (1, 2), (2, 3), (3, 0)].into_iter().zip(0u32..) {
            triangles.push(([here + a, next + a, next + b], face));
            triangles.push(([here + a, next + b, here + b], face));
        }
    }
    let end = STEPS * 4;
    triangles.push(([0, 1, 2], 4));
    triangles.push(([0, 2, 3], 4));
    triangles.push(([end, end + 2, end + 1], 5));
    triangles.push(([end, end + 3, end + 2], 5));
    Body::from_triangles(&points, &triangles)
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

pub(crate) const SET_SCREW: Generator = Generator {
    id: "screw_set",
    label_key: "part-screw-set",
    category: Category::Fasteners,
    standard: "ISO 4026 / ГОСТ 8878",
    summary: "Hexagon socket set screw with a flat point, socket end on the xy plane, down along -z.",
    params: &[
        choice("size", "part-size", "M6", METRIC_SIZES),
        length("length", "part-length", "10", 2.0, 500.0),
        REAL_THREAD,
    ],
    build: build_set_screw,
    calculate: None,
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

pub(crate) const SPRING_WASHER: Generator = Generator {
    id: "washer_spring",
    label_key: "part-washer-spring",
    category: Category::Fasteners,
    standard: "DIN 127 B / ГОСТ 6402",
    summary: "Spring lock washer (split ring) lying on the xy plane around the z axis.",
    params: &[choice("size", "part-size", "M8", METRIC_SIZES)],
    build: build_spring_washer,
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
