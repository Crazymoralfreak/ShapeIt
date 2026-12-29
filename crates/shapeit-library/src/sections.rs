//! Bars of standard sections (aluminium T-slot profiles, steel angles,
//! tubes and flats) and knurled cylinders. A section is drawn on its own
//! plane around the origin; frames (Д-21) sweep it along lines.

use std::f64::consts::{PI, TAU};

use shapeit_core::profile::Segment;
use shapeit_core::{Body, Result};

use crate::shapes::{circle, hole, outer, prism, surface_of};
use crate::standards::{KNURL_PITCHES, SECTIONS};
use crate::{Category, Generator, Values, angle, choice, impossible, length};

/// A T-slot series: slot opening, lip, width inside, depth, width at the
/// bottom, centre hole; and the module (one slot per module of a side).
struct Series {
    opening: f64,
    lip: f64,
    inside: f64,
    depth: f64,
    bottom: f64,
    hole: f64,
    module: f64,
}

fn series(name: &str) -> Option<(Series, f64, f64)> {
    let s = |module, opening, lip, inside, depth, bottom, hole| Series {
        opening,
        lip,
        inside,
        depth,
        bottom,
        hole,
        module,
    };
    Some(match name {
        "al_2020" => (s(20.0, 6.2, 1.8, 11.0, 6.1, 6.2, 4.2), 20.0, 20.0),
        "al_3030" => (s(30.0, 8.2, 2.2, 14.0, 9.0, 8.2, 6.8), 30.0, 30.0),
        "al_4040" => (s(40.0, 8.2, 4.3, 16.0, 11.5, 8.2, 8.4), 40.0, 40.0),
        "al_4080" => (s(40.0, 8.2, 4.3, 16.0, 11.5, 8.2, 8.4), 40.0, 80.0),
        _ => return None,
    })
}

fn slotted(s: &Series, width: f64, height: f64) -> (Vec<Segment>, Vec<Vec<Segment>>) {
    let (hw, hh) = (width / 2.0, height / 2.0);
    // Corner, direction along the side, inward normal, length.
    let sides = [
        ([-hw, -hh], [1.0, 0.0], [0.0, 1.0], width),
        ([hw, -hh], [0.0, 1.0], [-1.0, 0.0], height),
        ([hw, hh], [-1.0, 0.0], [0.0, -1.0], width),
        ([-hw, hh], [0.0, -1.0], [1.0, 0.0], height),
    ];
    let mut points = Vec::new();
    for (corner, t, n, len) in sides {
        let at = |along: f64, inward: f64| {
            [
                corner[0] + t[0] * along + n[0] * inward,
                corner[1] + t[1] * along + n[1] * inward,
            ]
        };
        points.push(corner);
        let slots = (len / s.module).round() as usize;
        for k in 0..slots {
            let c = s.module / 2.0 + k as f64 * s.module;
            points.push(at(c - s.opening / 2.0, 0.0));
            points.push(at(c - s.opening / 2.0, s.lip));
            points.push(at(c - s.inside / 2.0, s.lip));
            points.push(at(c - s.bottom / 2.0, s.depth));
            points.push(at(c + s.bottom / 2.0, s.depth));
            points.push(at(c + s.inside / 2.0, s.lip));
            points.push(at(c + s.opening / 2.0, s.lip));
            points.push(at(c + s.opening / 2.0, 0.0));
        }
    }
    let modules = (height / s.module).round() as usize;
    let holes = (0..modules)
        .map(|k| {
            let y = -hh + s.module / 2.0 + k as f64 * s.module;
            circle([0.0, y], s.hole / 2.0, true)
        })
        .collect();
    (outer(points), holes)
}

fn dims(text: &str) -> Option<[f64; 2]> {
    let (a, b) = text.split_once('x')?;
    Some([a.parse().ok()?, b.parse().ok()?])
}

/// The section `name` of [`SECTIONS`]: its outer loop and holes, on its
/// plane around the origin (an angle has its corner at the origin).
pub fn section(name: &str) -> Result<(Vec<Segment>, Vec<Vec<Segment>>)> {
    if let Some((s, width, height)) = series(name) {
        return Ok(slotted(&s, width, height));
    }
    let unknown = || impossible(format!("there is no section {name}"));
    let (kind, size) = name.rsplit_once('_').ok_or_else(unknown)?;
    let [a, t] = dims(size).ok_or_else(unknown)?;
    let square = |side: f64| {
        let h = side / 2.0;
        vec![[-h, -h], [h, -h], [h, h], [-h, h]]
    };
    Ok(match kind {
        "angle" => (
            outer(vec![[0.0, 0.0], [a, 0.0], [a, t], [t, t], [t, a], [0.0, a]]),
            vec![],
        ),
        "tube_sq" => (outer(square(a)), vec![hole(square(a - 2.0 * t))]),
        "tube_rd" => (
            circle([0.0, 0.0], a / 2.0, false),
            vec![circle([0.0, 0.0], a / 2.0 - t, true)],
        ),
        "flat" => {
            let (h, w) = (t / 2.0, a / 2.0);
            (outer(vec![[-w, -h], [w, -h], [w, h], [-w, h]]), vec![])
        }
        _ => return Err(unknown()),
    })
}

fn build_bar(v: &Values) -> Result<Body> {
    let (outer_loop, holes) = section(v.text("section")?)?;
    prism(outer_loop, holes, 0.0, v.number("length")?)
}

fn build_knurl(v: &Values) -> Result<Body> {
    let d = v.number("diameter")?;
    let l = v.number("length")?;
    let pitch: f64 = v
        .text("pitch")?
        .parse()
        .map_err(|_| impossible("the pitch is not a number"))?;
    let r = d / 2.0;
    let teeth = (PI * d / pitch).round().max(6.0);
    let t = TAU * r / teeth;
    let depth = 0.45 * t;
    if depth >= r * 0.5 {
        return Err(impossible(format!(
            "a pitch of {pitch} mm is too coarse for {d} mm"
        )));
    }
    let n = teeth as usize;
    if v.text("kind")? == "straight" {
        let points = (0..2 * n)
            .map(|i| {
                let a = PI * i as f64 / n as f64;
                let radius = if i % 2 == 0 { r } else { r - depth };
                [radius * a.cos(), radius * a.sin()]
            })
            .collect();
        return prism(outer(points), vec![], 0.0, l);
    }
    let helix = v.number("angle")?.to_radians();
    let tan = helix.tan();
    let groove = |u: f64| 1.0 - 2.0 * (u - u.round()).abs();
    let around = n * 8;
    let dz = if tan > 1e-6 { t / (8.0 * tan) } else { l };
    let rings = ((l / dz).ceil() as usize + 1).clamp(2, 4000);
    surface_of(around, rings, l, |a, z| {
        let base = a * teeth / TAU;
        let shift = z * tan / t;
        r - depth * groove(base + shift).max(groove(base - shift))
    })
}

pub(crate) const PROFILE_BAR: Generator = Generator {
    id: "profile_bar",
    label_key: "part-profile-bar",
    category: Category::Profiles,
    standard: "ГОСТ 8509 / ГОСТ 30245 / ГОСТ 103",
    summary: "Bar of a section (aluminium T-slot 2020…4080, steel angle, square or round tube, flat) standing on the xy plane along +z.",
    params: &[
        choice("section", "part-section", "al_2020", SECTIONS),
        length("length", "part-length", "200", 1.0, 20000.0),
    ],
    build: build_bar,
    calculate: None,
};

pub(crate) const KNURL: Generator = Generator {
    id: "knurl",
    label_key: "part-knurl",
    category: Category::Profiles,
    standard: "ГОСТ 21474 / DIN 82",
    summary: "Knurled cylinder on the xy plane along +z: straight or diamond knurl of a standard pitch; join it to a body or cut with it.",
    params: &[
        length("diameter", "part-diameter", "20", 2.0, 500.0),
        length("length", "part-length", "15", 0.5, 1000.0),
        choice("pitch", "part-pitch", "1.0", KNURL_PITCHES),
        choice(
            "kind",
            "part-knurl-kind",
            "diamond",
            &["straight", "diamond"],
        ),
        angle("angle", "part-knurl-angle", "30", 10.0, 60.0),
    ],
    build: build_knurl,
    calculate: None,
};
