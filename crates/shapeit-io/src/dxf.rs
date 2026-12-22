//! DXF, text form. Read: lines, arcs, circles, polylines with bulges,
//! splines and ellipses of the model space, scaled to millimetres by
//! `$INSUNITS`; what else is in the file is counted in `skipped`. Written:
//! a plain R12 file, one layer per drawing, that every laser and CNC
//! program reads.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use crate::drawing::{Label, LineKind, SheetSource};
use crate::{Drawing, Element, Error, Result};

/// The most entities read.
const MAX_ENTITIES: usize = 2_000_000;

struct Pairs<'a> {
    lines: std::str::Lines<'a>,
}

impl<'a> Iterator for Pairs<'a> {
    type Item = (i32, &'a str);
    fn next(&mut self) -> Option<(i32, &'a str)> {
        let code = self.lines.next()?.trim().parse().ok()?;
        let value = self.lines.next()?.trim();
        Some((code, value))
    }
}

/// One entity: its type and its group codes in order.
struct Entity<'a> {
    kind: &'a str,
    codes: Vec<(i32, &'a str)>,
}

impl Entity<'_> {
    fn f(&self, code: i32) -> Option<f64> {
        self.codes
            .iter()
            .find(|c| c.0 == code)
            .and_then(|c| c.1.parse().ok())
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.codes
            .iter()
            .filter(|c| c.0 == code)
            .filter_map(|c| c.1.parse().ok())
            .collect()
    }
    fn flags(&self) -> i64 {
        self.codes
            .iter()
            .find(|c| c.0 == 70)
            .and_then(|c| c.1.parse().ok())
            .unwrap_or(0)
    }
    /// Whether the entity's own z axis points down (drawn mirrored).
    fn mirrored(&self) -> bool {
        self.f(230).is_some_and(|z| z < 0.0)
    }
}

/// The arc from `a` to `b` whose bulge is `bulge` (tan of a quarter of its
/// angle; positive turns counter-clockwise).
pub(crate) fn bulge_arc(a: [f64; 2], b: [f64; 2], bulge: f64) -> Element {
    let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
    if bulge.abs() < 1e-12 || chord == 0.0 {
        return Element::Line { a, b };
    }
    let angle = 4.0 * bulge.atan();
    let radius = chord / (2.0 * (angle / 2.0).sin()).abs();
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // From the middle of the chord to the centre: along its normal.
    let d = radius * (angle / 2.0).cos().abs();
    let n = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
    let side = if (bulge > 0.0) == (angle.abs() < PI) {
        1.0
    } else {
        -1.0
    };
    let center = [mid[0] + n[0] * d * side, mid[1] + n[1] * d * side];
    let ang = |p: [f64; 2]| (p[1] - center[1]).atan2(p[0] - center[0]).to_degrees();
    let (start, end) = if bulge > 0.0 {
        (ang(a), ang(b))
    } else {
        (ang(b), ang(a))
    };
    Element::Arc {
        center,
        radius,
        start,
        end,
    }
}

/// Points along a B-spline by de Boor's algorithm.
fn bspline(degree: usize, knots: &[f64], control: &[[f64; 2]], samples: usize) -> Vec<[f64; 2]> {
    let n = control.len();
    if n <= degree || knots.len() != n + degree + 1 {
        return control.to_vec();
    }
    let (t0, t1) = (knots[degree], knots[n]);
    (0..=samples)
        .map(|s| {
            let t = t0 + (t1 - t0) * s as f64 / samples as f64;
            let mut k = degree;
            while k < n - 1 && knots[k + 1] <= t {
                k += 1;
            }
            let mut d: Vec<[f64; 2]> = (0..=degree).map(|j| control[j + k - degree]).collect();
            for r in 1..=degree {
                for j in (r..=degree).rev() {
                    let i = j + k - degree;
                    let den = knots[i + degree + 1 - r] - knots[i];
                    let a = if den.abs() < 1e-12 {
                        0.0
                    } else {
                        (t - knots[i]) / den
                    };
                    d[j] = [
                        (1.0 - a) * d[j - 1][0] + a * d[j][0],
                        (1.0 - a) * d[j - 1][1] + a * d[j][1],
                    ];
                }
            }
            d[degree]
        })
        .collect()
}

fn pairs_xy(e: &Entity, x: i32, y: i32) -> Vec<[f64; 2]> {
    // Each x is followed by its y.
    let mut out = Vec::new();
    let mut pending: Option<f64> = None;
    for &(c, v) in &e.codes {
        if c == x {
            pending = v.parse().ok();
        } else if c == y
            && let (Some(px), Ok(py)) = (pending.take(), v.parse::<f64>())
        {
            out.push([px, py]);
        }
    }
    out
}

fn bulges(e: &Entity) -> Vec<f64> {
    // A 42 belongs to the vertex before it; vertices without one have 0.
    let mut out = Vec::new();
    for &(c, v) in &e.codes {
        if c == 10 {
            out.push(0.0);
        } else if c == 42
            && let Some(last) = out.last_mut()
        {
            *last = v.parse().unwrap_or(0.0);
        }
    }
    out
}

fn polyline(points: &[[f64; 2]], bulge: &[f64], closed: bool, out: &mut Vec<Element>) {
    if bulge.iter().all(|b| b.abs() < 1e-12) {
        if points.len() >= 2 {
            out.push(Element::Polyline {
                points: points.to_vec(),
                closed,
            });
        }
        return;
    }
    let n = points.len();
    let pairs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..pairs {
        out.push(bulge_arc(
            points[i],
            points[(i + 1) % n],
            bulge.get(i).copied().unwrap_or(0.0),
        ));
    }
}

fn entity(e: &Entity, out: &mut Vec<Element>, skipped: &mut BTreeMap<String, usize>) {
    let mirror = e.mirrored();
    let mx = |p: [f64; 2]| if mirror { [-p[0], p[1]] } else { p };
    let xy = |x: i32, y: i32| -> Option<[f64; 2]> { Some([e.f(x)?, e.f(y)?]) };
    let mut added = true;
    match e.kind {
        "LINE" => match (xy(10, 20), xy(11, 21)) {
            (Some(a), Some(b)) => out.push(Element::Line { a, b }),
            _ => added = false,
        },
        "CIRCLE" => match (xy(10, 20), e.f(40)) {
            (Some(c), Some(r)) if r > 0.0 => out.push(Element::Circle {
                center: mx(c),
                radius: r,
            }),
            _ => added = false,
        },
        "ARC" => match (xy(10, 20), e.f(40), e.f(50), e.f(51)) {
            (Some(c), Some(r), Some(s), Some(t)) if r > 0.0 => {
                let (s, t) = if mirror {
                    (180.0 - t, 180.0 - s)
                } else {
                    (s, t)
                };
                out.push(Element::Arc {
                    center: mx(c),
                    radius: r,
                    start: s,
                    end: t,
                });
            }
            _ => added = false,
        },
        "LWPOLYLINE" => {
            let pts: Vec<[f64; 2]> = pairs_xy(e, 10, 20).into_iter().map(mx).collect();
            let b: Vec<f64> = bulges(e)
                .into_iter()
                .map(|b| if mirror { -b } else { b })
                .collect();
            polyline(&pts, &b, e.flags() & 1 == 1, out);
        }
        "SPLINE" => {
            let fit = pairs_xy(e, 11, 21);
            let closed = e.flags() & 1 == 1;
            if fit.len() >= 2 {
                out.push(Element::Smooth {
                    points: fit.into_iter().map(mx).collect(),
                    closed,
                });
            } else {
                let control = pairs_xy(e, 10, 20);
                let degree = e.f(71).unwrap_or(3.0).clamp(1.0, 10.0) as usize;
                let pts = bspline(
                    degree,
                    &e.all(40),
                    &control,
                    (control.len() * 8).clamp(16, 2000),
                );
                if pts.len() >= 2 {
                    out.push(Element::Polyline {
                        points: pts.into_iter().map(mx).collect(),
                        closed: false,
                    });
                } else {
                    added = false;
                }
            }
        }
        "ELLIPSE" => match (xy(10, 20), xy(11, 21), e.f(40)) {
            (Some(c), Some(m), Some(ratio)) if ratio > 0.0 => {
                let (s, t) = (e.f(41).unwrap_or(0.0), e.f(42).unwrap_or(TAU));
                if (t - s - TAU).abs() < 1e-6 || (s == 0.0 && t == 0.0) {
                    out.push(Element::Ellipse {
                        center: mx(c),
                        major: if mirror { [-m[0], m[1]] } else { m },
                        ratio,
                    });
                } else {
                    let t = if t < s { t + TAU } else { t };
                    let minor = [-m[1] * ratio, m[0] * ratio];
                    let pts: Vec<[f64; 2]> = (0..=64)
                        .map(|k| {
                            let a = s + (t - s) * f64::from(k) / 64.0;
                            mx([
                                c[0] + m[0] * a.cos() + minor[0] * a.sin(),
                                c[1] + m[1] * a.cos() + minor[1] * a.sin(),
                            ])
                        })
                        .collect();
                    out.push(Element::Polyline {
                        points: pts,
                        closed: false,
                    });
                }
            }
            _ => added = false,
        },
        "POINT" | "VERTEX" | "SEQEND" => {}
        other => {
            *skipped.entry(other.to_owned()).or_default() += 1;
        }
    }
    if !added {
        *skipped.entry(format!("bad {}", e.kind)).or_default() += 1;
    }
}

/// The millimetres of one unit of the file and its model space entities.
fn parse(text: &str) -> Result<(f64, Vec<Entity<'_>>)> {
    if !text.trim_start().starts_with('0') {
        return Err(Error::new("not a text DXF file (binary DXF is not read)"));
    }
    let pairs: Vec<(i32, &str)> = Pairs {
        lines: text.lines(),
    }
    .collect();
    let mut scale = 1.0;
    let mut section = "";
    let mut entities: Vec<Entity> = Vec::new();
    let mut i = 0;
    while i < pairs.len() {
        let (code, value) = pairs[i];
        if code == 0 && value == "SECTION" {
            section = pairs.get(i + 1).map_or("", |p| p.1);
            i += 2;
            continue;
        }
        if code == 0 && value == "ENDSEC" {
            section = "";
            i += 1;
            continue;
        }
        if section == "HEADER"
            && code == 9
            && value == "$INSUNITS"
            && let Some(&(70, u)) = pairs.get(i + 1)
        {
            scale = match u.parse::<i32>().unwrap_or(4) {
                1 => 25.4,
                2 => 304.8,
                5 => 10.0,
                6 => 1000.0,
                8 => 0.000_025_4,
                13 => 0.001,
                14 => 100.0,
                _ => 1.0,
            };
        }
        if section == "ENTITIES" && code == 0 && value != "ENDSEC" {
            let mut e = Entity {
                kind: value,
                codes: Vec::new(),
            };
            i += 1;
            while i < pairs.len() && pairs[i].0 != 0 {
                e.codes.push(pairs[i]);
                i += 1;
            }
            entities.push(e);
            if entities.len() > MAX_ENTITIES {
                return Err(Error::new("the DXF has too many entities"));
            }
            continue;
        }
        i += 1;
    }
    Ok((scale, entities))
}

/// The kind of a line by the names of its layer and line type.
fn line_kind(layer: &str, pattern: &str) -> LineKind {
    let has = |words: &[&str]| {
        let (layer, pattern) = (layer.to_uppercase(), pattern.to_uppercase());
        words
            .iter()
            .any(|w| layer.contains(w) || pattern.contains(w))
    };
    if has(&["CENTER", "CENTRE", "AXIS", "ОСЕВ", "DASHDOT"]) {
        LineKind::Centre
    } else if has(&["HIDDEN", "DASH", "НЕВИД", "ШТРИХ"]) {
        LineKind::Hidden
    } else if has(&[
        "DIM",
        "THIN",
        "TEXT",
        "FRAME",
        "HATCH",
        "РАЗМЕР",
        "ТОНК",
        "РАМК",
        "ШТАМП",
    ]) {
        LineKind::Thin
    } else {
        LineKind::Main
    }
}

/// Text without the formatting codes of MTEXT and the `%%` escapes.
fn plain(text: &str) -> String {
    let text = text
        .replace("%%c", "⌀")
        .replace("%%C", "⌀")
        .replace("%%d", "°")
        .replace("%%p", "±")
        .replace("\\P", " ");
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => {
                // A code such as \A1; or \fArial|b0; runs to its semicolon.
                for d in chars.by_ref() {
                    if d == ';' {
                        break;
                    }
                }
            }
            other => out.push(other),
        }
    }
    out.trim().to_owned()
}

/// The sheet with the kind of every line and its texts, to make a part
/// from.
pub fn read_sheet(bytes: &[u8]) -> Result<SheetSource> {
    let text = String::from_utf8_lossy(bytes);
    let (scale, entities) = parse(&text)?;
    let value =
        |e: &Entity<'_>, code: i32| e.codes.iter().find(|c| c.0 == code).map(|c| c.1.to_owned());
    // The line types of layers, from the tables.
    let mut layers: BTreeMap<String, String> = BTreeMap::new();
    let pairs: Vec<(i32, &str)> = Pairs {
        lines: text.lines(),
    }
    .collect();
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i] == (0, "LAYER") {
            let (mut name, mut pattern) = ("", "");
            i += 1;
            while i < pairs.len() && pairs[i].0 != 0 {
                match pairs[i].0 {
                    2 => name = pairs[i].1,
                    6 => pattern = pairs[i].1,
                    _ => {}
                }
                i += 1;
            }
            layers.insert(name.to_owned(), pattern.to_owned());
        } else {
            i += 1;
        }
    }
    let mut sheet = SheetSource::default();
    let mut skipped = BTreeMap::new();
    for e in &entities {
        let layer = value(e, 8).unwrap_or_default();
        let at = |x: i32, y: i32| Some([e.f(x)? * scale, e.f(y)? * scale]);
        match e.kind {
            "TEXT" | "MTEXT" | "DIMENSION" => {
                // A dimension says its own text or the measured length.
                let said = value(e, 1).filter(|t| !t.is_empty() && t != "<>");
                let said = said.or_else(|| {
                    (e.kind == "DIMENSION")
                        .then(|| e.f(42))
                        .flatten()
                        .map(|v| format!("{}", (v * scale * 1000.0).round() / 1000.0))
                });
                let place = if e.kind == "DIMENSION" {
                    at(11, 21).or_else(|| at(10, 20))
                } else {
                    at(10, 20)
                };
                if let (Some(text), Some(at)) = (said, place) {
                    sheet.labels.push(Label {
                        at,
                        text: plain(&text),
                    });
                }
            }
            _ => {
                let pattern = value(e, 6)
                    .filter(|p| !p.eq_ignore_ascii_case("BYLAYER"))
                    .or_else(|| layers.get(&layer).cloned())
                    .unwrap_or_default();
                let kind = line_kind(&layer, &pattern);
                let mut found = Vec::new();
                entity(e, &mut found, &mut skipped);
                let drawing = Drawing {
                    elements: found,
                    skipped: Vec::new(),
                };
                let drawing = if scale == 1.0 {
                    drawing
                } else {
                    drawing.scaled(scale)
                };
                sheet
                    .lines
                    .extend(drawing.elements.into_iter().map(|el| (el, kind)));
            }
        }
    }
    if sheet.lines.is_empty() {
        return Err(Error::new(
            "the DXF has no lines, arcs or curves in its model space",
        ));
    }
    Ok(sheet)
}

pub fn read(bytes: &[u8]) -> Result<Drawing> {
    let text = String::from_utf8_lossy(bytes);
    let (scale, entities) = parse(&text)?;
    let mut elements = Vec::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut k = 0;
    while k < entities.len() {
        let e = &entities[k];
        if e.kind == "POLYLINE" {
            // Its VERTEX entities follow, up to SEQEND.
            let closed = e.flags() & 1 == 1;
            let mut pts = Vec::new();
            let mut b = Vec::new();
            k += 1;
            while k < entities.len() && entities[k].kind == "VERTEX" {
                let v = &entities[k];
                if let (Some(x), Some(y)) = (v.f(10), v.f(20)) {
                    pts.push([x, y]);
                    b.push(v.f(42).unwrap_or(0.0));
                }
                k += 1;
            }
            if e.flags() & (16 | 64) != 0 {
                *skipped.entry("3D POLYLINE".into()).or_default() += 1;
            } else {
                polyline(&pts, &b, closed, &mut elements);
            }
            continue;
        }
        entity(e, &mut elements, &mut skipped);
        k += 1;
    }
    if elements.is_empty() {
        return Err(Error::new(
            "the DXF has no lines, arcs or curves in its model space",
        ));
    }
    let drawing = Drawing {
        elements,
        skipped: skipped
            .into_iter()
            .map(|(k, n)| format!("{n} {k}"))
            .collect(),
    };
    Ok(if scale == 1.0 {
        drawing
    } else {
        drawing.scaled(scale)
    })
}

fn num(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// An R12 DXF in millimetres; each drawing on its named layer.
pub fn write(layers: &[(&str, &Drawing)]) -> Vec<u8> {
    let mut s = String::new();
    let mut pair = |code: i32, value: &str| {
        s.push_str(&format!("{code:>3}\n{value}\n"));
    };
    pair(0, "SECTION");
    pair(2, "HEADER");
    pair(9, "$ACADVER");
    pair(1, "AC1009");
    pair(9, "$INSUNITS");
    pair(70, "4");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "TABLES");
    pair(0, "TABLE");
    pair(2, "LAYER");
    pair(70, &layers.len().to_string());
    for (name, _) in layers {
        pair(0, "LAYER");
        pair(2, name);
        pair(70, "0");
        pair(62, "7");
        pair(6, "CONTINUOUS");
    }
    pair(0, "ENDTAB");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "ENTITIES");
    for (layer, drawing) in layers {
        let line = |a: [f64; 2], b: [f64; 2], pair: &mut dyn FnMut(i32, &str)| {
            pair(0, "LINE");
            pair(8, layer);
            pair(10, &num(a[0]));
            pair(20, &num(a[1]));
            pair(30, "0");
            pair(11, &num(b[0]));
            pair(21, &num(b[1]));
            pair(31, "0");
        };
        for e in &drawing.elements {
            match e {
                Element::Line { a, b } => line(*a, *b, &mut pair),
                Element::Circle { center, radius } => {
                    pair(0, "CIRCLE");
                    pair(8, layer);
                    pair(10, &num(center[0]));
                    pair(20, &num(center[1]));
                    pair(30, "0");
                    pair(40, &num(*radius));
                }
                Element::Arc {
                    center,
                    radius,
                    start,
                    end,
                } => {
                    pair(0, "ARC");
                    pair(8, layer);
                    pair(10, &num(center[0]));
                    pair(20, &num(center[1]));
                    pair(30, "0");
                    pair(40, &num(*radius));
                    pair(50, &num(start.rem_euclid(360.0)));
                    pair(51, &num(end.rem_euclid(360.0)));
                }
                Element::Ellipse { .. } | Element::Smooth { .. } | Element::Polyline { .. } => {
                    let (pts, closed) = sampled(e);
                    let n = pts.len();
                    let pairs = if closed { n } else { n.saturating_sub(1) };
                    for i in 0..pairs {
                        line(pts[i], pts[(i + 1) % n], &mut pair);
                    }
                }
            }
        }
    }
    pair(0, "ENDSEC");
    pair(0, "EOF");
    s.into_bytes()
}

/// An ellipse, smooth curve or polyline as points.
pub fn sampled(e: &Element) -> (Vec<[f64; 2]>, bool) {
    match e {
        Element::Polyline { points, closed } => (points.clone(), *closed),
        Element::Smooth { points, closed } => (
            shapeit_sketch::regions::spline_points(
                points,
                shapeit_sketch::SplineKind::Through,
                *closed,
            ),
            *closed,
        ),
        Element::Ellipse {
            center,
            major,
            ratio,
        } => {
            let minor = [-major[1] * ratio, major[0] * ratio];
            let pts = (0..96)
                .map(|k| {
                    let a = TAU * f64::from(k) / 96.0;
                    [
                        center[0] + major[0] * a.cos() + minor[0] * a.sin(),
                        center[1] + major[1] * a.cos() + minor[1] * a.sin(),
                    ]
                })
                .collect();
            (pts, true)
        }
        Element::Line { a, b } => (vec![*a, *b], false),
        Element::Arc { .. } | Element::Circle { .. } => (Vec::new(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate() -> Drawing {
        Drawing {
            elements: vec![
                Element::Polyline {
                    points: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
                    closed: true,
                },
                Element::Circle {
                    center: [30.0, 20.0],
                    radius: 5.0,
                },
                Element::Arc {
                    center: [0.0, 0.0],
                    radius: 10.0,
                    start: 0.0,
                    end: 90.0,
                },
            ],
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_written_file_is_read_back() {
        let bytes = write(&[("CUT", &plate())]);
        let back = read(&bytes).unwrap_or_default();
        assert_eq!(back.elements.len(), 6);
        assert!(back.skipped.is_empty());
        assert!(back.elements.contains(&Element::Circle {
            center: [30.0, 20.0],
            radius: 5.0
        }));
        let sketch = back.to_sketch(shapeit_sketch::SketchPlane::xy());
        assert!(shapeit_sketch::regions::regions(&sketch).len() >= 2);
    }

    #[test]
    fn inches_bulges_and_unknown_entities() {
        let dxf = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n90\n2\n70\n1\n10\n0\n20\n0\n42\n1\n10\n2\n20\n0\n42\n1\n0\nTEXT\n1\nhello\n0\nENDSEC\n0\nEOF\n";
        let d = read(dxf.as_bytes()).unwrap_or_default();
        assert_eq!(d.skipped, vec!["1 TEXT".to_owned()]);
        // Two half circles of diameter 2 inches: a full circle.
        assert_eq!(d.elements.len(), 2);
        match &d.elements[0] {
            Element::Arc { center, radius, .. } => {
                assert!((radius - 25.4).abs() < 1e-9);
                assert!((center[0] - 25.4).abs() < 1e-9 && center[1].abs() < 1e-9);
            }
            other => unreachable!("{other:?}"),
        }
        let sketch = d.to_sketch(shapeit_sketch::SketchPlane::xy());
        assert_eq!(shapeit_sketch::regions::regions(&sketch).len(), 1);
    }

    #[test]
    fn a_clamped_spline_passes_its_ends() {
        let pts = bspline(
            3,
            &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            &[[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0]],
            10,
        );
        assert_eq!(pts.first(), Some(&[0.0, 0.0]));
        assert_eq!(pts.last(), Some(&[4.0, 0.0]));
        assert!(read(b"hello").is_err());
        assert!(read(b"0\nEOF\n").is_err());
    }
}
