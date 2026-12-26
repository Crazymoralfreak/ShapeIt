//! A picture traced into curves (Д-12): a threshold splits it into shape
//! and background, the outlines are followed between pixels, smoothed and
//! simplified, and runs that bend evenly become arcs and whole outlines
//! that are round become circles. The result is a drawing in millimetres
//! from the scale the user calibrated.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use shapeit_sketch::{Constraint, Geometry, Sketch};

use crate::{Drawing, Element, Error, Result};

/// The largest side a picture is traced at; larger ones are scaled down.
pub const MAX_SIDE: u32 = 2048;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Options {
    /// Brightness 0–255 between shape and background; none: chosen from
    /// the picture (Otsu).
    pub threshold: Option<u8>,
    /// The shape is dark on light (the usual logo); else light on dark.
    pub dark: bool,
    /// Rounds of smoothing of the outlines.
    pub smooth: u32,
    /// How far, in pixels, a simplified outline may stray.
    pub detail: f64,
    /// Outlines smaller than this many square pixels are noise.
    pub min_area: f64,
    /// Millimetres per pixel of the picture as given.
    pub mm_per_px: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threshold: None,
            dark: true,
            smooth: 2,
            detail: 0.8,
            min_area: 9.0,
            mm_per_px: 0.1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Traced {
    pub drawing: Drawing,
    /// The picture's size in pixels (before any scaling down).
    pub size: [u32; 2],
    pub threshold: u8,
    /// Outlines found (after the noise is dropped).
    pub outlines: usize,
}

/// Brightness of each pixel, transparent ones as white.
pub fn grey(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32, f64)> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| Error::new(format!("the picture cannot be read: {e}")))?;
    let (w0, h0) = (img.width(), img.height());
    if w0 == 0 || h0 == 0 {
        return Err(Error::new("the picture is empty"));
    }
    let side = w0.max(h0);
    let (img, scale) = if side > MAX_SIDE {
        let k = f64::from(MAX_SIDE) / f64::from(side);
        let (w, h) = (
            ((f64::from(w0) * k).round() as u32).max(1),
            ((f64::from(h0) * k).round() as u32).max(1),
        );
        (
            img.resize_exact(w, h, image::imageops::FilterType::Triangle),
            f64::from(side) / f64::from(MAX_SIDE),
        )
    } else {
        (img, 1.0)
    };
    let la = img.to_luma_alpha8();
    let (w, h) = (la.width(), la.height());
    let pixels = la
        .pixels()
        .map(|p| {
            let (l, a) = (f64::from(p.0[0]), f64::from(p.0[1]) / 255.0);
            (l * a + 255.0 * (1.0 - a)).round() as u8
        })
        .collect();
    Ok((pixels, w, h, scale))
}

/// The threshold that best splits the brightness into two groups.
pub fn otsu(pixels: &[u8]) -> u8 {
    let mut hist = [0u64; 256];
    for &p in pixels {
        hist[p as usize] += 1;
    }
    let total = pixels.len() as f64;
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &n)| i as f64 * n as f64)
        .sum();
    let (mut w0, mut sum0, mut best, mut at) = (0.0, 0.0, -1.0, 127u8);
    for (t, &n) in hist.iter().enumerate() {
        w0 += n as f64;
        if w0 == 0.0 {
            continue;
        }
        let w1 = total - w0;
        if w1 == 0.0 {
            break;
        }
        sum0 += t as f64 * n as f64;
        let (m0, m1) = (sum0 / w0, (sum - sum0) / w1);
        let between = w0 * w1 * (m0 - m1) * (m0 - m1);
        if between > best {
            best = between;
            at = t as u8;
        }
    }
    at
}

/// Closed outlines between shape and background, in pixel coordinates
/// (corners of pixels at whole numbers), shape on the left.
fn outlines(inside: &dyn Fn(i64, i64) -> bool, w: i64, h: i64) -> Vec<Vec<[f64; 2]>> {
    // Directed edges along pixel borders, keyed by doubled coordinates.
    let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    for y in -1..=h {
        for x in -1..=w {
            if !inside(x, y) {
                continue;
            }
            // Each side of the pixel that faces background, going round
            // the pixel counter-clockwise (y down: left, bottom, right, top).
            let (x0, y0, x1, y1) = (x, y, x + 1, y + 1);
            if !inside(x, y - 1) {
                next.entry((x1, y0)).or_default().push((x0, y0));
            }
            if !inside(x - 1, y) {
                next.entry((x0, y0)).or_default().push((x0, y1));
            }
            if !inside(x, y + 1) {
                next.entry((x0, y1)).or_default().push((x1, y1));
            }
            if !inside(x + 1, y) {
                next.entry((x1, y1)).or_default().push((x1, y0));
            }
        }
    }
    let mut keys: Vec<(i64, i64)> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut loops = Vec::new();
    for start in keys {
        while next.get(&start).is_some_and(|l| !l.is_empty()) {
            let mut path = vec![start];
            let mut at = start;
            let mut prev_dir: Option<(i64, i64)> = None;
            while let Some(list) = next.get_mut(&at) {
                if list.is_empty() {
                    break;
                }
                // At a corner where two outlines touch, turn left first so
                // they stay apart.
                let pick = match (prev_dir, list.len()) {
                    (Some(d), n) if n > 1 => {
                        let left = (d.1, -d.0);
                        list.iter()
                            .position(|&p| (p.0 - at.0, p.1 - at.1) == left)
                            .unwrap_or(0)
                    }
                    _ => 0,
                };
                let to = list.swap_remove(pick);
                prev_dir = Some((to.0 - at.0, to.1 - at.1));
                at = to;
                if at == start {
                    break;
                }
                path.push(at);
            }
            if path.len() >= 4 {
                loops.push(
                    path.into_iter()
                        .map(|(x, y)| [x as f64, y as f64])
                        .collect(),
                );
            }
        }
    }
    loops
}

fn area(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn smooth(points: &[[f64; 2]], rounds: u32) -> Vec<[f64; 2]> {
    let mut p = points.to_vec();
    let n = p.len();
    for _ in 0..rounds {
        p = (0..n)
            .map(|i| {
                let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
                [
                    (a[0] + 2.0 * b[0] + c[0]) / 4.0,
                    (a[1] + 2.0 * b[1] + c[1]) / 4.0,
                ]
            })
            .collect();
    }
    p
}

fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Douglas–Peucker on `points[from..=to]`: the indices kept.
fn simplify(points: &[[f64; 2]], from: usize, to: usize, tolerance: f64, keep: &mut Vec<usize>) {
    let mut stack = vec![(from, to)];
    while let Some((a, b)) = stack.pop() {
        let (mut worst, mut at) = (0.0, a);
        for i in a + 1..b {
            let d = distance_to_segment(points[i], points[a], points[b % points.len()]);
            if d > worst {
                worst = d;
                at = i;
            }
        }
        if worst > tolerance {
            keep.push(at);
            stack.push((a, at));
            stack.push((at, b));
        }
    }
}

/// A circle through points by least squares, and its largest error.
fn circle(points: &[[f64; 2]]) -> Option<([f64; 2], f64, f64)> {
    if points.len() < 3 {
        return None;
    }
    let flat: Vec<[f64; 3]> = points.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let n = flat.len() as f64;
    let c = flat
        .iter()
        .fold([0.0; 2], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
    let mut m = [[0.0; 3]; 3];
    let mut v = [0.0; 3];
    for p in points {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        let row = [x, y, 1.0];
        let rhs = -(x * x + y * y);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            v[i] += row[i] * rhs;
        }
    }
    let s = shapeit_mesh::linalg::solve(m, v)?;
    let centre = [c[0] - s[0] / 2.0, c[1] - s[1] / 2.0];
    let r2 = (s[0] * s[0] + s[1] * s[1]) / 4.0 - s[2];
    if r2 <= 0.0 {
        return None;
    }
    let r = r2.sqrt();
    let worst = points
        .iter()
        .map(|p| ((p[0] - centre[0]).hypot(p[1] - centre[1]) - r).abs())
        .fold(0.0, f64::max);
    Some((centre, r, worst))
}

fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

/// One outline as lines and arcs, or as a circle.
fn fit_outline(dense: &[[f64; 2]], tolerance: f64, out: &mut Vec<Element>) {
    let n = dense.len();
    if let Some((c, r, worst)) = circle(dense)
        && worst <= tolerance.max(r * 0.02)
        && n >= 12
    {
        out.push(Element::Circle {
            center: c,
            radius: r,
        });
        return;
    }
    // Start at the sharpest corner, so a closed run does not begin in the
    // middle of an arc.
    let first = (0..n)
        .max_by(|&i, &j| {
            let t = |k: usize| turn(dense[(k + n - 1) % n], dense[k], dense[(k + 1) % n]).abs();
            t(i).total_cmp(&t(j))
        })
        .unwrap_or(0);
    let pts: Vec<[f64; 2]> = (0..=n).map(|k| dense[(first + k) % n]).collect();
    let mut keep = vec![0, n];
    simplify(&pts, 0, n, tolerance, &mut keep);
    keep.sort_unstable();
    keep.dedup();
    let mut i = 0;
    while i + 1 < keep.len() {
        // Grow an arc over evenly bending pieces.
        let mut best: Option<(usize, [f64; 2], f64)> = None;
        let mut j = i + 3;
        while j < keep.len() {
            let span = &pts[keep[i]..=keep[j]];
            let turns: Vec<f64> = (i + 1..j)
                .map(|k| turn(pts[keep[k - 1]], pts[keep[k]], pts[keep[k + 1]]))
                .collect();
            let same_way = turns
                .iter()
                .all(|t| t.signum() == turns[0].signum() && t.abs() < 0.8);
            match circle(span) {
                Some((c, r, worst)) if same_way && worst <= tolerance => best = Some((j, c, r)),
                _ => break,
            }
            j += 1;
        }
        match best {
            Some((j, c, r)) => {
                let (a, b) = (pts[keep[i]], pts[keep[j]]);
                let ang = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees();
                let mid = pts[(keep[i] + keep[j]) / 2];
                // Counter-clockwise from a to b passes the middle point?
                let ccw = turn(a, mid, b) > 0.0;
                let (s, e) = if ccw {
                    (ang(a), ang(b))
                } else {
                    (ang(b), ang(a))
                };
                out.push(Element::Arc {
                    center: c,
                    radius: r,
                    start: s,
                    end: e,
                });
                i = j;
            }
            None => {
                out.push(Element::Line {
                    a: pts[keep[i]],
                    b: pts[keep[i + 1]],
                });
                i += 1;
            }
        }
    }
}

/// Traces the outlines of a picture.
pub fn trace(bytes: &[u8], options: &Options) -> Result<Traced> {
    let (pixels, w, h, scale) = grey(bytes)?;
    let threshold = options.threshold.unwrap_or_else(|| otsu(&pixels));
    let (wi, hi) = (i64::from(w), i64::from(h));
    let inside = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= wi || y >= hi {
            return false;
        }
        let p = pixels[(y * wi + x) as usize];
        if options.dark {
            p <= threshold
        } else {
            p > threshold
        }
    };
    let mut elements = Vec::new();
    let mut count = 0;
    for outline in outlines(&inside, wi, hi) {
        if area(&outline).abs() < options.min_area {
            continue;
        }
        count += 1;
        let smoothed = smooth(&outline, options.smooth);
        fit_outline(&smoothed, options.detail, &mut elements);
    }
    if elements.is_empty() {
        return Err(Error::new(
            "no shapes found: change the threshold or invert the picture",
        ));
    }
    // Pixels to millimetres, y up, the picture's bottom-left at the origin.
    let k = options.mm_per_px * scale;
    let drawing = Drawing {
        elements,
        skipped: Vec::new(),
    }
    .scaled(k)
    .flipped_y()
    .translated([0.0, f64::from(h) * k]);
    let size = [
        (f64::from(w) * scale).round() as u32,
        (f64::from(h) * scale).round() as u32,
    ];
    Ok(Traced {
        drawing,
        size,
        threshold,
        outlines: count,
    })
}

/// Lines that are within a degree of level or upright get the constraint
/// that keeps them so.
pub fn constrain(sketch: &mut Sketch) {
    let lines: Vec<_> = sketch
        .curves
        .iter()
        .filter_map(|c| match c.geometry {
            Geometry::Line { a, b } => Some((c.id, sketch.at(a), sketch.at(b))),
            _ => None,
        })
        .collect();
    let limit = 1f64.to_radians().tan();
    for (id, a, b) in lines {
        let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
        let c = if dy <= dx * limit {
            Constraint::Horizontal { line: id }
        } else if dx <= dy * limit {
            Constraint::Vertical { line: id }
        } else {
            continue;
        };
        let _ = sketch.add_constraint(c);
    }
    let _ = sketch.solve();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG of a dark square with a round hole and a dark disc beside it.
    fn logo() -> Vec<u8> {
        let (w, h) = (200u32, 100u32);
        let img = image::GrayImage::from_fn(w, h, |x, y| {
            let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let square = (10.0..90.0).contains(&fx) && (10.0..90.0).contains(&fy);
            let hole = (fx - 50.0).hypot(fy - 50.0) < 20.0;
            let disc = (fx - 150.0).hypot(fy - 50.0) < 30.0;
            image::Luma([if (square && !hole) || disc { 20 } else { 235 }])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = img.write_to(&mut out, image::ImageFormat::Png);
        out.into_inner()
    }

    #[test]
    fn a_logo_becomes_closed_regions_that_extrude() {
        let t = trace(&logo(), &Options::default()).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(t.outlines, 3);
        assert_eq!(t.size, [200, 100]);
        let circles = t
            .drawing
            .elements
            .iter()
            .filter(|e| matches!(e, Element::Circle { .. }))
            .count();
        assert_eq!(circles, 2, "{:#?}", t.drawing.elements);
        let mut sketch = t.drawing.to_sketch(shapeit_sketch::SketchPlane::xy());
        constrain(&mut sketch);
        let regions = shapeit_sketch::regions::regions(&sketch);
        // The square with its hole, the hole itself, the disc.
        assert_eq!(regions.len(), 3);
        let (lo, hi) = t.drawing.bounds().unwrap_or_default();
        assert!(
            (lo[0] - 1.0).abs() < 0.1 && (hi[0] - 18.0).abs() < 0.1,
            "{lo:?} {hi:?}"
        );
        let squares = sketch
            .constraints
            .iter()
            .filter(|c| {
                matches!(
                    c.constraint,
                    Constraint::Horizontal { .. } | Constraint::Vertical { .. }
                )
            })
            .count();
        assert!(squares >= 4);
    }

    #[test]
    fn otsu_splits_two_levels_and_rubbish_is_refused() {
        let t = otsu(&[10, 10, 10, 200, 200, 200]);
        assert!((10..200).contains(&t));
        assert!(trace(b"not a picture", &Options::default()).is_err());
        let blank = image::GrayImage::from_pixel(10, 10, image::Luma([255]));
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = blank.write_to(&mut out, image::ImageFormat::Png);
        assert!(
            trace(
                &out.into_inner(),
                &Options {
                    threshold: Some(128),
                    ..Options::default()
                }
            )
            .is_err()
        );
    }
}
