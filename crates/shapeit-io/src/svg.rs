//! SVG. Read: paths, rectangles, circles, ellipses, lines, polylines and
//! polygons with their transforms, in millimetres by the document's size
//! and view box (96 px to the inch otherwise), y turned up. Text, images
//! and `<use>` are counted in `skipped`. Written: the drawing in mm with
//! a hairline stroke, as cutters expect.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use crate::{Drawing, Element, Error, Result};

/// An affine map `[a b c d e f]`: x' = a·x + c·y + e, y' = b·x + d·y + f.
type Affine = [f64; 6];
const ID: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn compose(m: &Affine, n: &Affine) -> Affine {
    // m after n.
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

fn ap(m: &Affine, p: [f64; 2]) -> [f64; 2] {
    [
        m[0] * p[0] + m[2] * p[1] + m[4],
        m[1] * p[0] + m[3] * p[1] + m[5],
    ]
}

/// The scale of `m` when it keeps shapes (turn, move, same scale both
/// ways, maybe a mirror); `None` when it stretches or skews.
fn similarity(m: &Affine) -> Option<(f64, bool)> {
    let sx = m[0].hypot(m[1]);
    let sy = m[2].hypot(m[3]);
    let dot = m[0] * m[2] + m[1] * m[3];
    let det = m[0] * m[3] - m[1] * m[2];
    ((sx - sy).abs() <= 1e-9 * sx.max(1e-12) && dot.abs() <= 1e-9 * sx * sy)
        .then_some((sx, det < 0.0))
}

fn numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' {
            let start = i;
            i += 1;
            let mut dot = c == b'.';
            let mut exp = false;
            while i < b.len() {
                let d = b[i];
                if d.is_ascii_digit() {
                    i += 1;
                } else if d == b'.' && !dot && !exp {
                    dot = true;
                    i += 1;
                } else if (d == b'e' || d == b'E') && !exp {
                    exp = true;
                    i += 1;
                    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(v) = s[start..i].parse() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn transform(s: &str) -> Affine {
    let mut m = ID;
    for part in s.split(')') {
        let Some((name, args)) = part.split_once('(') else {
            continue;
        };
        let a = numbers(args);
        let get = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let n: Affine = match name.trim().trim_start_matches(',').trim() {
            "matrix" if a.len() == 6 => [a[0], a[1], a[2], a[3], a[4], a[5]],
            "translate" => [1.0, 0.0, 0.0, 1.0, get(0), get(1)],
            "scale" => {
                let sx = a.first().copied().unwrap_or(1.0);
                [sx, 0.0, 0.0, a.get(1).copied().unwrap_or(sx), 0.0, 0.0]
            }
            "rotate" => {
                let r = get(0).to_radians();
                let (c, s) = (r.cos(), r.sin());
                let (cx, cy) = (get(1), get(2));
                [c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy]
            }
            "skewX" => [1.0, 0.0, get(0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, get(0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => ID,
        };
        m = compose(&m, &n);
    }
    m
}

/// A length with its unit, in millimetres; plain numbers are px.
fn length_mm(s: &str) -> Option<f64> {
    let s = s.trim();
    let split = s
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(s.len());
    let v: f64 = s[..split].trim().parse().ok()?;
    let k = match &s[split..] {
        "" | "px" => 25.4 / 96.0,
        "mm" => 1.0,
        "cm" => 10.0,
        "in" => 25.4,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        _ => return None,
    };
    Some(v * k)
}

/// Builds elements, applying a transform to each point.
struct Out<'a> {
    m: Affine,
    elements: &'a mut Vec<Element>,
}

impl Out<'_> {
    fn line_run(&mut self, pts: &[[f64; 2]], closed: bool) {
        if pts.len() >= 2 {
            self.elements.push(Element::Polyline {
                points: pts.iter().map(|&p| ap(&self.m, p)).collect(),
                closed,
            });
        }
    }
    fn smooth(&mut self, pts: Vec<[f64; 2]>) {
        self.elements.push(Element::Smooth {
            points: pts.into_iter().map(|p| ap(&self.m, p)).collect(),
            closed: false,
        });
    }
    fn circle(&mut self, c: [f64; 2], rx: f64, ry: f64) {
        match similarity(&self.m) {
            Some((k, _)) if (rx - ry).abs() < 1e-12 => self.elements.push(Element::Circle {
                center: ap(&self.m, c),
                radius: rx * k,
            }),
            _ => {
                let pts: Vec<[f64; 2]> = (0..72)
                    .map(|i| {
                        let a = TAU * f64::from(i) / 72.0;
                        ap(&self.m, [c[0] + rx * a.cos(), c[1] + ry * a.sin()])
                    })
                    .collect();
                self.elements.push(Element::Smooth {
                    points: pts,
                    closed: true,
                });
            }
        }
    }
    /// An arc in local coordinates: centre, radii, start angle, sweep (rad).
    fn arc(&mut self, c: [f64; 2], r: [f64; 2], phi: f64, start: f64, sweep: f64) {
        let at = |t: f64| {
            let (x, y) = (r[0] * t.cos(), r[1] * t.sin());
            [
                c[0] + x * phi.cos() - y * phi.sin(),
                c[1] + x * phi.sin() + y * phi.cos(),
            ]
        };
        if let (Some((k, mirror)), true) = (
            similarity(&self.m),
            (r[0] - r[1]).abs() < 1e-9 * r[0].max(1e-12),
        ) {
            let centre = ap(&self.m, c);
            let ang = |p: [f64; 2]| (p[1] - centre[1]).atan2(p[0] - centre[0]).to_degrees();
            let (a, b) = (ap(&self.m, at(start)), ap(&self.m, at(start + sweep)));
            let ccw = (sweep > 0.0) != mirror;
            let (s, e) = if ccw {
                (ang(a), ang(b))
            } else {
                (ang(b), ang(a))
            };
            self.elements.push(Element::Arc {
                center: centre,
                radius: r[0] * k,
                start: s,
                end: e,
            });
        } else {
            let n = ((sweep.abs() / TAU) * 64.0).ceil().max(4.0) as usize;
            self.smooth(
                (0..=n)
                    .map(|i| at(start + sweep * i as f64 / n as f64))
                    .collect(),
            );
        }
    }
}

fn cubic(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2]) -> Vec<[f64; 2]> {
    (0..=8)
        .map(|i| {
            let t = f64::from(i) / 8.0;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            [
                a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
                a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
            ]
        })
        .collect()
}

/// The SVG arc from `p0` to `p` as centre, start angle and sweep
/// (SVG 1.1 F.6.5).
#[allow(clippy::too_many_arguments)]
fn svg_arc(
    out: &mut Out,
    p0: [f64; 2],
    rx: f64,
    ry: f64,
    phi_deg: f64,
    large: bool,
    sweep: bool,
    p: [f64; 2],
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || p0 == p {
        out.line_run(&[p0, p], false);
        return;
    }
    let phi = phi_deg.to_radians();
    let (c, s) = (phi.cos(), phi.sin());
    let dx = (p0[0] - p[0]) / 2.0;
    let dy = (p0[1] - p[1]) / 2.0;
    let x1 = c * dx + s * dy;
    let y1 = -s * dx + c * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let cx = c * cx1 - s * cy1 + (p0[0] + p[0]) / 2.0;
    let cy = s * cx1 + c * cy1 + (p0[1] + p[1]) / 2.0;
    let angle = |ux: f64, uy: f64| uy.atan2(ux);
    let t1 = angle((x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = angle((-x1 - cx1) / rx, (-y1 - cy1) / ry) - t1;
    if sweep && dt < 0.0 {
        dt += TAU;
    } else if !sweep && dt > 0.0 {
        dt -= TAU;
    }
    out.arc([cx, cy], [rx, ry], phi, t1, dt);
}

fn path(d: &str, out: &mut Out) {
    // Tokens: command letters and numbers.
    let mut tokens: Vec<std::result::Result<f64, char>> = Vec::new();
    let mut rest = d;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        tokens.extend(numbers(&rest[..i]).into_iter().map(Ok));
        let c = rest[i..].chars().next().unwrap_or('Z');
        tokens.push(Err(c));
        rest = &rest[i + c.len_utf8()..];
    }
    tokens.extend(numbers(rest).into_iter().map(Ok));

    let mut cur = [0.0, 0.0];
    let mut start = [0.0, 0.0];
    let mut run: Vec<[f64; 2]> = Vec::new();
    let mut only_lines = true;
    let mut last_ctrl: Option<[f64; 2]> = None;
    let mut last_cmd = ' ';
    let mut cmd = ' ';
    let mut i = 0;
    let flush = |run: &mut Vec<[f64; 2]>, out: &mut Out| {
        out.line_run(run, false);
        if let Some(&last) = run.last() {
            *run = vec![last];
        }
    };
    while i < tokens.len() {
        if let Err(c) = tokens[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                if run.first() != Some(&start) && !run.is_empty() {
                    run.push(start);
                }
                if only_lines && run.len() >= 3 {
                    let mut pts = run.clone();
                    if pts.first() == pts.last() {
                        pts.pop();
                    }
                    out.line_run(&pts, true);
                } else {
                    if run.last() != Some(&start) {
                        run.push(start);
                    }
                    out.line_run(&run, false);
                }
                run.clear();
                cur = start;
                only_lines = true;
                last_ctrl = None;
                last_cmd = 'Z';
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let need = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => {
                i += 1;
                continue;
            }
        };
        let args: Vec<f64> = tokens[i..]
            .iter()
            .take(need)
            .map_while(|t| t.as_ref().ok().copied())
            .collect();
        if args.len() < need {
            break;
        }
        i += need;
        let pt = |x: f64, y: f64| {
            if rel {
                [cur[0] + x, cur[1] + y]
            } else {
                [x, y]
            }
        };
        match cmd.to_ascii_uppercase() {
            'M' => {
                if run.len() >= 2 {
                    out.line_run(&run, false);
                }
                cur = pt(args[0], args[1]);
                start = cur;
                run = vec![cur];
                only_lines = true;
                // Further pairs are lines.
                cmd = if rel { 'l' } else { 'L' };
                last_ctrl = None;
            }
            'L' | 'H' | 'V' => {
                cur = match cmd {
                    'L' | 'l' => pt(args[0], args[1]),
                    'H' => [args[0], cur[1]],
                    'h' => [cur[0] + args[0], cur[1]],
                    'V' => [cur[0], args[0]],
                    _ => [cur[0], cur[1] + args[0]],
                };
                run.push(cur);
                last_ctrl = None;
            }
            'C' | 'S' => {
                let (c1, c2, p) = if cmd.eq_ignore_ascii_case(&'C') {
                    (
                        pt(args[0], args[1]),
                        pt(args[2], args[3]),
                        pt(args[4], args[5]),
                    )
                } else {
                    let c1 = match (last_ctrl, last_cmd.to_ascii_uppercase()) {
                        (Some(c), 'C' | 'S') => [2.0 * cur[0] - c[0], 2.0 * cur[1] - c[1]],
                        _ => cur,
                    };
                    (c1, pt(args[0], args[1]), pt(args[2], args[3]))
                };
                flush(&mut run, out);
                out.smooth(cubic(cur, c1, c2, p));
                only_lines = false;
                last_ctrl = Some(c2);
                cur = p;
                run = vec![cur];
            }
            'Q' | 'T' => {
                let (q, p) = if cmd.eq_ignore_ascii_case(&'Q') {
                    (pt(args[0], args[1]), pt(args[2], args[3]))
                } else {
                    let q = match (last_ctrl, last_cmd.to_ascii_uppercase()) {
                        (Some(c), 'Q' | 'T') => [2.0 * cur[0] - c[0], 2.0 * cur[1] - c[1]],
                        _ => cur,
                    };
                    (q, pt(args[0], args[1]))
                };
                let c1 = [
                    cur[0] + 2.0 / 3.0 * (q[0] - cur[0]),
                    cur[1] + 2.0 / 3.0 * (q[1] - cur[1]),
                ];
                let c2 = [
                    p[0] + 2.0 / 3.0 * (q[0] - p[0]),
                    p[1] + 2.0 / 3.0 * (q[1] - p[1]),
                ];
                flush(&mut run, out);
                out.smooth(cubic(cur, c1, c2, p));
                only_lines = false;
                last_ctrl = Some(q);
                cur = p;
                run = vec![cur];
            }
            _ => {
                let p = pt(args[5], args[6]);
                flush(&mut run, out);
                svg_arc(
                    out,
                    cur,
                    args[0],
                    args[1],
                    args[2],
                    args[3] != 0.0,
                    args[4] != 0.0,
                    p,
                );
                only_lines = false;
                last_ctrl = None;
                cur = p;
                run = vec![cur];
            }
        }
        last_cmd = cmd;
    }
    if run.len() >= 2 {
        out.line_run(&run, false);
    }
}

fn attr(n: &roxmltree::Node, name: &str) -> f64 {
    n.attribute(name)
        .and_then(|v| numbers(v).first().copied())
        .unwrap_or(0.0)
}

fn walk(
    n: roxmltree::Node,
    m: Affine,
    elements: &mut Vec<Element>,
    skipped: &mut BTreeMap<String, usize>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    let m = match n.attribute("transform") {
        Some(t) => compose(&m, &transform(t)),
        None => m,
    };
    let tag = n.tag_name().name();
    if n.attribute("display") == Some("none") {
        return;
    }
    let mut out = Out { m, elements };
    match tag {
        "path" => path(n.attribute("d").unwrap_or(""), &mut out),
        "rect" => {
            let (x, y, w, h) = (
                attr(&n, "x"),
                attr(&n, "y"),
                attr(&n, "width"),
                attr(&n, "height"),
            );
            let (mut rx, mut ry) = (attr(&n, "rx"), attr(&n, "ry"));
            if rx == 0.0 {
                rx = ry;
            }
            if ry == 0.0 {
                ry = rx;
            }
            let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
            if w > 0.0 && h > 0.0 {
                if rx > 0.0 {
                    let d = format!(
                        "M{} {} H{} A{rx} {ry} 0 0 1 {} {} V{} A{rx} {ry} 0 0 1 {} {} H{} A{rx} {ry} 0 0 1 {} {} V{} A{rx} {ry} 0 0 1 {} {} Z",
                        x + rx,
                        y,
                        x + w - rx,
                        x + w,
                        y + ry,
                        y + h - ry,
                        x + w - rx,
                        y + h,
                        x + rx,
                        x,
                        y + h - ry,
                        y + ry,
                        x + rx,
                        y
                    );
                    path(&d, &mut out);
                } else {
                    out.line_run(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], true);
                }
            }
        }
        "circle" => {
            let r = attr(&n, "r");
            if r > 0.0 {
                out.circle([attr(&n, "cx"), attr(&n, "cy")], r, r);
            }
        }
        "ellipse" => {
            let (rx, ry) = (attr(&n, "rx"), attr(&n, "ry"));
            if rx > 0.0 && ry > 0.0 {
                out.circle([attr(&n, "cx"), attr(&n, "cy")], rx, ry);
            }
        }
        "line" => out.line_run(
            &[
                [attr(&n, "x1"), attr(&n, "y1")],
                [attr(&n, "x2"), attr(&n, "y2")],
            ],
            false,
        ),
        "polyline" | "polygon" => {
            let v = numbers(n.attribute("points").unwrap_or(""));
            let pts: Vec<[f64; 2]> = v.as_chunks::<2>().0.iter().map(|c| [c[0], c[1]]).collect();
            out.line_run(&pts, tag == "polygon");
        }
        "text" | "image" | "use" | "foreignObject" => {
            *skipped.entry(tag.to_owned()).or_default() += 1;
            return;
        }
        "defs" | "clipPath" | "mask" | "symbol" | "marker" | "pattern" | "style" | "metadata"
        | "title" | "desc" => return,
        _ => {}
    }
    for child in n.children().filter(roxmltree::Node::is_element) {
        walk(child, m, out.elements, skipped, depth + 1);
    }
}

pub fn read(bytes: &[u8]) -> Result<Drawing> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::new("the SVG is not UTF-8"))?;
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: 5_000_000,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| Error::new(format!("the SVG is not XML: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err(Error::new("not an SVG file"));
    }
    // User units to millimetres: the size over the view box, or 96 px/in.
    let view: Vec<f64> = root.attribute("viewBox").map(numbers).unwrap_or_default();
    let px = 25.4 / 96.0;
    let (kx, ky, ox, oy) = match (
        &view[..],
        root.attribute("width").and_then(length_mm),
        root.attribute("height").and_then(length_mm),
    ) {
        ([x, y, w, h], Some(wm), Some(hm)) if *w > 0.0 && *h > 0.0 => (wm / w, hm / h, *x, *y),
        ([x, y, ..], _, _) => (px, px, *x, *y),
        _ => (px, px, 0.0, 0.0),
    };
    let k = (kx + ky) / 2.0;
    let base: Affine = [k, 0.0, 0.0, k, -ox * k, -oy * k];
    let mut elements = Vec::new();
    let mut skipped = BTreeMap::new();
    walk(root, base, &mut elements, &mut skipped, 0);
    if elements.is_empty() {
        return Err(Error::new("the SVG has no shapes"));
    }
    let drawing = Drawing {
        elements,
        skipped: skipped
            .into_iter()
            .map(|(k, n)| format!("{n} {k}"))
            .collect(),
    };
    Ok(drawing.flipped_y())
}

fn num(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// An SVG in millimetres; y goes up as in the sketch.
pub fn write(drawing: &Drawing) -> Vec<u8> {
    let (lo, hi) = drawing.bounds().unwrap_or(([0.0, 0.0], [1.0, 1.0]));
    let margin = 1.0;
    let (w, h) = (hi[0] - lo[0] + 2.0 * margin, hi[1] - lo[1] + 2.0 * margin);
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}mm\" height=\"{}mm\" viewBox=\"0 0 {} {}\">\n<g transform=\"translate({} {}) scale(1 -1)\" fill=\"none\" stroke=\"#000\" stroke-width=\"0.1\">\n",
        num(w),
        num(h),
        num(w),
        num(h),
        num(margin - lo[0]),
        num(hi[1] + margin)
    );
    for e in &drawing.elements {
        match e {
            Element::Line { a, b } => s.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>\n",
                num(a[0]),
                num(a[1]),
                num(b[0]),
                num(b[1])
            )),
            Element::Circle { center, radius } => s.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\"/>\n",
                num(center[0]),
                num(center[1]),
                num(*radius)
            )),
            Element::Arc {
                center,
                radius,
                start,
                end,
            } => {
                let (a0, a1) = (start.to_radians(), end.to_radians());
                let mut sweep = a1 - a0;
                while sweep <= 0.0 {
                    sweep += TAU;
                }
                let p0 = [center[0] + radius * a0.cos(), center[1] + radius * a0.sin()];
                let p1 = [center[0] + radius * a1.cos(), center[1] + radius * a1.sin()];
                s.push_str(&format!(
                    "<path d=\"M{} {} A{} {} 0 {} 1 {} {}\"/>\n",
                    num(p0[0]),
                    num(p0[1]),
                    num(*radius),
                    num(*radius),
                    i32::from(sweep > PI),
                    num(p1[0]),
                    num(p1[1])
                ));
            }
            other => {
                let (pts, closed) = crate::dxf::sampled(other);
                let list: Vec<String> = pts
                    .iter()
                    .map(|p| format!("{},{}", num(p[0]), num(p[1])))
                    .collect();
                s.push_str(&format!(
                    "<{} points=\"{}\"/>\n",
                    if closed { "polygon" } else { "polyline" },
                    list.join(" ")
                ));
            }
        }
    }
    s.push_str("</g>\n</svg>\n");
    s.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapeit_sketch::{SketchPlane, regions::regions};

    fn sketch_regions(d: &Drawing) -> usize {
        regions(&d.to_sketch(SketchPlane::xy())).len()
    }

    #[test]
    fn a_logo_of_paths_gives_closed_regions() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50">
<g transform="translate(10 10)">
  <path d="M0 0 h30 v30 h-30 z"/>
  <path d="M40,0 C60,0 60,30 40,30 Q35,15 40,0 Z"/>
  <circle cx="15" cy="15" r="5"/>
  <rect x="60" y="0" width="20" height="10" rx="2"/>
  <path d="M0 40 A10 10 0 0 0 20 40 L0 40 Z"/>
</g>
<text x="0" y="0">Logo</text>
</svg>"#;
        let d = read(svg.as_bytes()).unwrap_or_default();
        assert_eq!(d.skipped, vec!["1 text".to_owned()]);
        // Square with a round hole, the lens, the rounded rectangle, the
        // half disc.
        assert_eq!(sketch_regions(&d), 5, "{:#?}", d.elements);
        let (lo, hi) = d.bounds().unwrap_or_default();
        assert!((lo[0] - 10.0).abs() < 1e-9 && (hi[0] - 90.0).abs() < 1e-9);
        // y turned up: the square's top (svg y 10) is at y −10.
        assert!((hi[1] + 10.0).abs() < 1e-9, "{hi:?}");
    }

    #[test]
    fn written_svg_reads_back() {
        let d = Drawing {
            elements: vec![
                Element::Polyline {
                    points: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]],
                    closed: true,
                },
                Element::Circle {
                    center: [20.0, 10.0],
                    radius: 4.0,
                },
            ],
            skipped: Vec::new(),
        };
        let back = read(&write(&d)).unwrap_or_default();
        assert_eq!(sketch_regions(&back), 2);
        let (lo, hi) = back.bounds().unwrap_or_default();
        assert!((hi[0] - lo[0] - 40.0).abs() < 1e-3 && (hi[1] - lo[1] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn transforms_units_and_rubbish() {
        assert!((length_mm("1in").unwrap_or(0.0) - 25.4).abs() < 1e-12);
        let m = transform("translate(10,0) rotate(90) scale(2)");
        let p = ap(&m, [1.0, 0.0]);
        assert!((p[0] - 10.0).abs() < 1e-12 && (p[1] - 2.0).abs() < 1e-12);
        assert!(read(b"<html/>").is_err());
        assert!(read(b"<svg").is_err());
        assert!(
            read(b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M 1 e\"/></svg>").is_err()
        );
        assert_eq!(numbers("1.5.5-2e3"), vec![1.5, 0.5, -2000.0]);
    }
}
