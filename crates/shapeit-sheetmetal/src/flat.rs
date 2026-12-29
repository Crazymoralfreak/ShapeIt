//! The flat pattern: every wall laid in the base wall's plane, the bends as
//! strips as wide as their allowance, the outline with the edges walls and
//! strips share taken out, bend lines, and the bend table.

use std::collections::HashMap;

use serde::Serialize;
use shapeit_core::profile::Segment;
use shapeit_io::drawing::{Drawing, Element};

use crate::Sheet;
use crate::geometry::*;

/// One row of the bend table.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BendRow {
    /// 1, 2, … in the order the bends were made.
    pub number: usize,
    /// Degrees.
    pub angle: f64,
    /// The inner radius, mm.
    pub radius: f64,
    /// Toward the material's side of the base ("up") or away ("down").
    pub up: bool,
    /// The length of the bend line, mm.
    pub length: f64,
    /// The flat length of the bend, mm.
    pub allowance: f64,
}

/// The flat pattern, in the base wall's coordinates.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Flat {
    /// The outline to cut.
    pub outline: Vec<Segment>,
    /// Holes and cut-outs inside it.
    pub cuts: Vec<Vec<Segment>>,
    /// The middle line of each bend, with its row of the table.
    pub bend_lines: Vec<([f64; 2], [f64; 2], usize)>,
    pub table: Vec<BendRow>,
    /// Pairs of pieces (walls or bends) that lie on each other.
    pub overlaps: Vec<(String, String)>,
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl Flat {
    /// The flat pattern as a drawing: outline, cuts and bend lines up and
    /// down on their own layers, 1:1 in mm.
    pub fn drawing_layers(&self) -> Vec<(&'static str, Drawing)> {
        let outline = Drawing {
            elements: self.outline.iter().map(element).collect(),
            skipped: Vec::new(),
        };
        let cuts = Drawing {
            elements: self.cuts.iter().flatten().map(element).collect(),
            skipped: Vec::new(),
        };
        let line = |up: bool| Drawing {
            elements: self
                .bend_lines
                .iter()
                .filter(|(_, _, row)| self.table.get(*row).is_some_and(|r| r.up == up))
                .map(|(a, b, _)| Element::Line { a: *a, b: *b })
                .collect(),
            skipped: Vec::new(),
        };
        vec![
            ("OUTLINE", outline),
            ("CUTS", cuts),
            ("BEND_UP", line(true)),
            ("BEND_DOWN", line(false)),
        ]
    }

    /// The flat pattern as DXF.
    pub fn dxf(&self) -> Vec<u8> {
        let layers = self.drawing_layers();
        let refs: Vec<(&str, &Drawing)> = layers.iter().map(|(n, d)| (*n, d)).collect();
        shapeit_io::dxf::write(&refs)
    }

    /// The flat pattern as SVG, every layer in one picture.
    pub fn svg(&self) -> Vec<u8> {
        let mut all = Drawing::default();
        for (_, d) in self.drawing_layers() {
            all.elements.extend(d.elements);
        }
        shapeit_io::svg::write(&all)
    }

    pub fn size(&self) -> [f64; 2] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1]]
    }

    /// The outline as one closed polygon (arcs as short chords), its
    /// pieces chained end to end; `None` when they do not close.
    pub fn outline_polygon(&self) -> Option<Vec<[f64; 2]>> {
        chain(&self.outline)
    }

    /// The flat pattern as a part to lay out on sheets.
    pub fn nest_part(&self, name: &str, count: usize) -> Option<crate::nest::Part> {
        Some(crate::nest::Part {
            name: name.to_owned(),
            outline: self.outline_polygon()?,
            holes: self.cuts.iter().map(|c| line_points(c)).collect(),
            count,
        })
    }
}

/// Segments in any order chained into one closed polygon.
fn chain(segments: &[Segment]) -> Option<Vec<[f64; 2]>> {
    let ends: Vec<([f64; 2], [f64; 2])> = segments
        .iter()
        .map(|s| (segment_point(s, 0.0), segment_point(s, 1.0)))
        .collect();
    let first = ends.first()?;
    let mut used = vec![false; segments.len()];
    used[0] = true;
    let mut out = line_points(&segments[..1]);
    let start = first.0;
    let mut at = first.1;
    for _ in 1..segments.len() {
        let size = dist2(start, at).max(1.0);
        let next = (0..segments.len())
            .find(|&i| !used[i] && dist2(ends[i].0, at) < 1e-6 * size.max(1.0))?;
        used[next] = true;
        out.extend(line_points(&segments[next..=next]));
        at = ends[next].1;
    }
    (dist2(at, start) < 1e-6).then_some(out)
}

fn element(s: &Segment) -> Element {
    match *s {
        Segment::Line { a, b } => Element::Line { a, b },
        Segment::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let (from, to) = if sweep >= 0.0 {
                (start, start + sweep)
            } else {
                (start + sweep, start)
            };
            Element::Arc {
                center,
                radius,
                start: from.to_degrees(),
                end: to.to_degrees(),
            }
        }
    }
}

/// A point rounded to 0.01 µm, for matching ends.
type Key = (i64, i64);

struct Piece {
    name: String,
    outer: Vec<Segment>,
}

pub(crate) fn flatten(sheet: &Sheet) -> Flat {
    let frames = sheet.flat_frames();
    let base = sheet.base;
    let to_base = |w: usize, p: [f64; 2]| base.local(frames[w].at(p)).0;
    let mut pieces = Vec::new();
    let mut cuts = Vec::new();
    for (w, wall) in sheet.walls.iter().enumerate() {
        let map = |p: [f64; 2]| to_base(w, p);
        pieces.push(Piece {
            name: format!("wall {}", w + 1),
            outer: wall
                .outer
                .iter()
                .map(|s| map_segment(*s, &map, false))
                .collect(),
        });
        for hole in &wall.holes {
            cuts.push(hole.iter().map(|s| map_segment(*s, &map, false)).collect());
        }
    }
    let mut table = Vec::new();
    let mut bend_lines = Vec::new();
    for (k, bend) in sheet.bends.iter().enumerate() {
        let allowance = sheet.gauge.allowance(bend.angle, bend.radius);
        let a = to_base(bend.parent, bend.a);
        let b = to_base(bend.parent, bend.b);
        let edge = unit2(sub2(b, a));
        let out = [edge[1], -edge[0]];
        let shift = |p: [f64; 2], s: f64| add2(p, scale2(out, s));
        if allowance > 1e-9 {
            pieces.push(Piece {
                name: format!("bend {}", k + 1),
                outer: segments(&[a, shift(a, allowance), shift(b, allowance), b]),
            });
        }
        bend_lines.push((shift(a, allowance / 2.0), shift(b, allowance / 2.0), k));
        table.push(BendRow {
            number: k + 1,
            angle: bend.angle.abs().to_degrees(),
            radius: bend.radius,
            up: bend.angle > 0.0,
            length: dist2(a, b),
            allowance,
        });
    }
    let overlaps = overlaps(&pieces);
    let outline = merged_outline(&pieces);
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in pieces.iter().flat_map(|p| line_points(&p.outer)) {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    if !min[0].is_finite() {
        (min, max) = ([0.0; 2], [0.0; 2]);
    }
    Flat {
        outline,
        cuts,
        bend_lines,
        table,
        overlaps,
        min,
        max,
    }
}

/// Pieces that lie on each other: their edges cross, or one has a point
/// inside the other.
fn overlaps(pieces: &[Piece]) -> Vec<(String, String)> {
    let polys: Vec<Vec<[f64; 2]>> = pieces.iter().map(|p| line_points(&p.outer)).collect();
    // A point just inside each piece, off its first edge.
    let probes: Vec<Option<[f64; 2]>> = polys
        .iter()
        .map(|poly| {
            if poly.len() < 3 {
                return None;
            }
            let ccw = area_points(poly) > 0.0;
            (0..poly.len()).find_map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                let d = unit2(sub2(b, a));
                let left = if ccw { [-d[1], d[0]] } else { [d[1], -d[0]] };
                let step = (dist2(a, b) * 0.01).clamp(1e-4, 0.05);
                let p = add2(mid2(a, b), scale2(left, step));
                in_polygon(poly, p).then_some(p)
            })
        })
        .collect();
    let mut out = Vec::new();
    for i in 0..polys.len() {
        for j in i + 1..polys.len() {
            let (p, q) = (&polys[i], &polys[j]);
            let edges_cross = (0..p.len()).any(|a| {
                (0..q.len())
                    .any(|c| crosses(p[a], p[(a + 1) % p.len()], q[c], q[(c + 1) % q.len()]))
            });
            let inside = probes[i].is_some_and(|x| in_polygon(q, x))
                || probes[j].is_some_and(|x| in_polygon(p, x));
            if edges_cross || inside {
                out.push((pieces[i].name.clone(), pieces[j].name.clone()));
            }
        }
    }
    out
}

/// The outlines of all pieces with the edges two pieces share removed.
fn merged_outline(pieces: &[Piece]) -> Vec<Segment> {
    let mut lines: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut arcs = Vec::new();
    for p in pieces {
        for s in &p.outer {
            match *s {
                Segment::Line { a, b } => lines.push((a, b)),
                arc => arcs.push(arc),
            }
        }
    }
    // Split each line where another collinear line starts or ends on it.
    let mut pieces_of_lines: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for &(a, b) in &lines {
        let d = sub2(b, a);
        let len = dot2(d, d).sqrt();
        if len < 1e-9 {
            continue;
        }
        let dir = scale2(d, 1.0 / len);
        let mut cuts = vec![0.0, len];
        for &(c, e) in &lines {
            for p in [c, e] {
                let rel = sub2(p, a);
                let along = dot2(rel, dir);
                let off = (rel[0] * dir[1] - rel[1] * dir[0]).abs();
                if off < 1e-7 && along > 1e-7 && along < len - 1e-7 {
                    cuts.push(along);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-7);
        for w in cuts.windows(2) {
            pieces_of_lines.push((add2(a, scale2(dir, w[0])), add2(a, scale2(dir, w[1]))));
        }
    }
    let key = |p: [f64; 2]| ((p[0] * 1e5).round() as i64, (p[1] * 1e5).round() as i64);
    let mut count: HashMap<(Key, Key), i32> = HashMap::new();
    for &(a, b) in &pieces_of_lines {
        *count.entry((key(a), key(b))).or_insert(0) += 1;
    }
    let mut out: Vec<Segment> = pieces_of_lines
        .into_iter()
        .filter(|&(a, b)| !count.contains_key(&(key(b), key(a))))
        .map(|(a, b)| Segment::Line { a, b })
        .collect();
    // Merge pieces of one straight run back together.
    out = join_runs(out);
    out.extend(arcs);
    out
}

/// Consecutive collinear lines joined into one.
fn join_runs(lines: Vec<Segment>) -> Vec<Segment> {
    let key = |p: [f64; 2]| ((p[0] * 1e5).round() as i64, (p[1] * 1e5).round() as i64);
    let mut by_start: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let ends: Vec<([f64; 2], [f64; 2])> = lines
        .iter()
        .filter_map(|s| match *s {
            Segment::Line { a, b } => Some((a, b)),
            Segment::Arc { .. } => None,
        })
        .collect();
    for (i, (a, _)) in ends.iter().enumerate() {
        by_start.entry(key(*a)).or_default().push(i);
    }
    let mut used = vec![false; ends.len()];
    let mut out = Vec::new();
    // Start from lines no collinear line runs into.
    let mut has_prev = vec![false; ends.len()];
    for (i, (a, b)) in ends.iter().enumerate() {
        if let Some(next) = by_start.get(&key(*b)) {
            for &j in next {
                if j != i && collinear(*a, *b, ends[j].1) && by_start[&key(*b)].len() == 1 {
                    has_prev[j] = true;
                }
            }
        }
    }
    let order: Vec<usize> = (0..ends.len())
        .filter(|&i| !has_prev[i])
        .chain(0..ends.len())
        .collect();
    for i in order {
        if used[i] {
            continue;
        }
        used[i] = true;
        let (a, mut b) = ends[i];
        while let Some(next) = by_start.get(&key(b)) {
            if next.len() != 1 {
                break;
            }
            let j = next[0];
            if used[j] || !collinear(a, b, ends[j].1) {
                break;
            }
            used[j] = true;
            b = ends[j].1;
        }
        out.push(Segment::Line { a, b });
    }
    out
}

fn collinear(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let (u, v) = (sub2(b, a), sub2(c, b));
    let cross = u[0] * v[1] - u[1] * v[0];
    cross.abs() < 1e-9 * (dot2(u, u).sqrt() * dot2(v, v).sqrt()).max(1e-12) && dot2(u, v) > 0.0
}
