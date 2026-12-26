//! Views of a mesh with hidden lines removed, and a section.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{P2, V3};

/// A body as the views take it: a closed mesh and the edges between its
/// faces.
#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    pub edges: Vec<Vec<V3>>,
}

/// The standard views; the model stands with Z up and faces −Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Front,
    Top,
    Left,
    Isometric,
}

impl View {
    /// Right, up and towards the eye.
    pub fn axes(self) -> (V3, V3, V3) {
        match self {
            View::Front => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
            View::Top => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            View::Left => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
            View::Isometric => {
                let (a, b, c) = (
                    0.5_f64.sqrt(),
                    (1.0_f64 / 6.0).sqrt(),
                    (1.0_f64 / 3.0).sqrt(),
                );
                ([a, a, 0.0], [-b, b, 2.0 * b], [c, -c, c])
            }
        }
    }
}

/// A section by a plane square to the Y axis: what is before it (towards
/// the eye of the front view) is taken away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub y: f64,
}

/// The lines of one view, in model millimetres on the view plane.
#[derive(Clone, Debug, Default)]
pub struct Projected {
    pub visible: Vec<[P2; 2]>,
    pub hidden: Vec<[P2; 2]>,
    /// Whole circles seen face on and in the open: centre and radius.
    pub circles: Vec<(P2, f64)>,
    /// Parts of circles likewise, such as rounded corners: centre, radius
    /// and the point halfway along.
    pub arcs: Vec<(P2, f64, P2)>,
    /// The outline of the cut faces.
    pub cut: Vec<[P2; 2]>,
    pub min: P2,
    pub max: P2,
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn lerp(a: V3, b: V3, t: f64) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The part of the segment with y at least `y`.
fn clip(a: V3, b: V3, y: f64) -> Option<[V3; 2]> {
    let (da, db) = (a[1] - y, b[1] - y);
    if da < 0.0 && db < 0.0 {
        return None;
    }
    let at = |t| lerp(a, b, t);
    Some(match (da < 0.0, db < 0.0) {
        (true, _) => [at(da / (da - db)), b],
        (_, true) => [a, at(da / (da - db))],
        _ => [a, b],
    })
}

/// The triangles behind the plane and the segments where it cuts them.
fn section(triangles: &[[V3; 3]], y: f64) -> (Vec<[V3; 3]>, Vec<[V3; 2]>) {
    let mut kept = Vec::new();
    let mut cuts = Vec::new();
    for t in triangles {
        let mut polygon = Vec::with_capacity(4);
        let mut on = Vec::with_capacity(2);
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            let (da, db) = (a[1] - y, b[1] - y);
            if da >= 0.0 {
                polygon.push(a);
            }
            if (da < 0.0) != (db < 0.0) {
                let p = lerp(a, b, da / (da - db));
                polygon.push(p);
                on.push(p);
            }
        }
        for i in 1..polygon.len().saturating_sub(1) {
            kept.push([polygon[0], polygon[i], polygon[i + 1]]);
        }
        if let [a, b] = on[..] {
            cuts.push([a, b]);
        }
    }
    (kept, cuts)
}

/// Triangles on the view plane, in buckets, to ask what covers a point.
struct Cover {
    faces: Vec<[V3; 3]>,
    cells: HashMap<(i64, i64), Vec<usize>>,
    size: f64,
    slack: f64,
}

impl Cover {
    /// `faces` as (u, v, depth towards the eye).
    fn new(faces: Vec<[V3; 3]>, extent: f64) -> Self {
        let size = (extent / 64.0).max(1e-6);
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, f) in faces.iter().enumerate() {
            let range = |k: usize| {
                let lo = f.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
                let hi = f.iter().map(|p| p[k]).fold(f64::MIN, f64::max);
                ((lo / size).floor() as i64, (hi / size).floor() as i64)
            };
            let ((u0, u1), (v0, v1)) = (range(0), range(1));
            for u in u0..=u1 {
                for v in v0..=v1 {
                    cells.entry((u, v)).or_default().push(i);
                }
            }
        }
        Cover {
            faces,
            cells,
            size,
            slack: extent * 2e-3,
        }
    }

    fn covered(&self, p: V3) -> bool {
        let key = (
            (p[0] / self.size).floor() as i64,
            (p[1] / self.size).floor() as i64,
        );
        let Some(list) = self.cells.get(&key) else {
            return false;
        };
        list.iter().any(|&i| {
            let [a, b, c] = self.faces[i];
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-12 {
                return false;
            }
            let w = |q: V3, r: V3| {
                ((r[0] - q[0]) * (p[1] - q[1]) - (r[1] - q[1]) * (p[0] - q[0])) / area
            };
            let (wa, wb, wc) = (w(b, c), w(c, a), w(a, b));
            // Sides count, or a line would show through where two
            // triangles of a face meet. An outline does not hide itself:
            // what covers must be nearer by more than the slack.
            wa >= -1e-9
                && wb >= -1e-9
                && wc >= -1e-9
                && wa * a[2] + wb * b[2] + wc * c[2] > p[2] + self.slack
        })
    }
}

/// Points within a tolerance are one.
fn key(p: V3, tolerance: f64) -> (i64, i64, i64) {
    let q = |v: f64| (v / tolerance).round() as i64;
    (q(p[0]), q(p[1]), q(p[2]))
}

type Key = (i64, i64, i64);
/// The triangle sides of a mesh with the normals of the triangles on them.
type Sides = HashMap<(Key, Key), ([V3; 2], Vec<V3>)>;

fn pair_of(a: V3, b: V3, tolerance: f64) -> (Key, Key) {
    let (a, b) = (key(a, tolerance), key(b, tolerance));
    if a < b { (a, b) } else { (b, a) }
}

fn sides_of(triangles: &[[V3; 3]], tolerance: f64) -> Sides {
    let mut sides = Sides::new();
    for t in triangles {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let length = dot(n, n).sqrt();
        if length < 1e-12 {
            continue;
        }
        let n = [n[0] / length, n[1] / length, n[2] / length];
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            let side = sides.entry(pair_of(a, b, tolerance));
            side.or_insert(([a, b], Vec::new())).1.push(n);
        }
    }
    sides
}

/// Whether an edge only parts two pieces of one smooth surface, such as
/// the seam of a cylinder: a drawing does not show it.
fn seam(edge: &[V3], sides: &Sides, tolerance: f64) -> bool {
    edge.windows(2).all(|w| {
        matches!(
            sides.get(&pair_of(w[0], w[1], tolerance)).map(|s| &s.1[..]),
            Some(&[a, b]) if dot(a, b) > 0.995
        )
    })
}

/// Edges of smooth faces where they turn away from the eye.
fn silhouettes(sides: Sides, eye: V3) -> Vec<[V3; 2]> {
    let mut out: Vec<((Key, Key), [V3; 2])> = sides
        .into_iter()
        .filter_map(|(pair, (edge, normals))| {
            let [a, b] = normals[..] else { return None };
            let (fa, fb) = (dot(a, eye), dot(b, eye));
            // Sharp edges are the model's own, given separately.
            let smooth = dot(a, b) > 0.8;
            (smooth && ((fa > 1e-6) != (fb > 1e-6))).then_some((pair, edge))
        })
        .collect();
    out.sort_by_key(|(pair, _)| *pair);
    out.into_iter().map(|(_, e)| e).collect()
}

/// Edges joined end to end where they go on without a corner. A cut made
/// in a mesh leaves a round rim as many short edges; a circle shows only
/// in the whole of it.
fn chains(edges: Vec<&Vec<V3>>, tolerance: f64) -> Vec<Vec<V3>> {
    let mut lines: Vec<Vec<V3>> = edges.into_iter().filter(|e| e.len() > 1).cloned().collect();
    let mut at: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        for end in [line.first(), line.last()].into_iter().flatten() {
            at.entry(key(*end, tolerance)).or_default().push(i);
        }
    }
    let goes_on = |a: V3, b: V3, c: V3| {
        let (u, v) = (sub(b, a), sub(c, b));
        let (long_u, long_v) = (dot(u, u).sqrt(), dot(v, v).sqrt());
        // Less than 40 degrees of turn: a corner is more. A side that
        // runs on into a rounding is far longer than its pieces, and
        // stays apart from them.
        long_u > 0.0
            && long_v > 0.0
            && long_u < 4.0 * long_v
            && long_v < 4.0 * long_u
            && dot(u, v) > 0.766 * long_u * long_v
    };
    let mut used = vec![false; lines.len()];
    let mut out = Vec::new();
    for first in 0..lines.len() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let mut chain = std::mem::take(&mut lines[first]);
        // Forwards, then the other way round.
        for _ in 0..2 {
            while let Some(&end) = chain.last() {
                let here = key(end, tolerance);
                let Some(meeting) = at.get(&here) else { break };
                // Where more than two edges meet, each stops.
                if meeting.len() != 2 {
                    break;
                }
                let Some(&next) = meeting.iter().find(|i| !used[**i]) else {
                    break;
                };
                let mut piece = lines[next].clone();
                if piece.first().map(|p| key(*p, tolerance)) != Some(here) {
                    piece.reverse();
                }
                let before = chain[chain.len() - 2];
                if piece.len() < 2 || !goes_on(before, end, piece[1]) {
                    break;
                }
                used[next] = true;
                chain.extend_from_slice(&piece[1..]);
            }
            chain.reverse();
        }
        out.push(chain);
    }
    out
}

/// The circle an edge lies on, seen face on, and the angle it sweeps.
fn arc(points: &[P2]) -> Option<(P2, f64, f64)> {
    if points.len() < 4 {
        return None;
    }
    let n = points.len();
    let (a, b, c) = (points[0], points[n / 3], points[2 * n / 3]);
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let sq = |p: P2| p[0] * p[0] + p[1] * p[1];
    let centre = [
        (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d,
        (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d,
    ];
    let radius = (a[0] - centre[0]).hypot(a[1] - centre[1]);
    let on = |p: &P2| ((p[0] - centre[0]).hypot(p[1] - centre[1]) - radius).abs() < radius * 0.01;
    if radius < 1e-6 || !points.iter().all(on) {
        return None;
    }
    let angle = |p: &P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let swept = points
        .windows(2)
        .map(|w| {
            let turn = angle(&w[1]) - angle(&w[0]);
            (turn + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
        })
        .sum::<f64>()
        .abs();
    // A straight line is a huge circle: it turns too little to be one.
    (swept > 0.2).then_some((centre, radius, swept))
}

/// Pieces of one circle gathered from several edges.
struct Ring {
    centre: P2,
    radius: f64,
    swept: f64,
    pieces: Vec<Vec<V3>>,
}

/// A hidden piece and the places it passes through.
type Run = ([P2; 2], Vec<(i64, i64)>);

/// The view of `solids`, cut first if asked.
pub fn project(solids: &[Solid], view: View, cut: Option<Cut>) -> Projected {
    let (right, up, eye) = view.axes();
    let on_view = |p: V3| [dot(p, right), dot(p, up), dot(p, eye)];
    let mut triangles: Vec<[V3; 3]> = Vec::new();
    let mut edges: Vec<Vec<V3>> = Vec::new();
    for s in solids {
        for t in &s.triangles {
            let p = |i: u32| s.points.get(i as usize).copied().unwrap_or_default();
            triangles.push([p(t[0]), p(t[1]), p(t[2])]);
        }
        edges.extend(s.edges.iter().cloned());
    }
    let mut cut_lines = Vec::new();
    if let Some(Cut { y }) = cut {
        let (kept, cuts) = section(&triangles, y);
        triangles = kept;
        cut_lines = cuts;
        edges = edges
            .iter()
            .flat_map(|e| {
                e.windows(2)
                    .filter_map(|w| clip(w[0], w[1], y).map(|s| s.to_vec()))
            })
            .collect();
    }
    let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in triangles.iter().flatten() {
        let q = on_view(*p);
        for i in 0..2 {
            min[i] = min[i].min(q[i]);
            max[i] = max[i].max(q[i]);
        }
    }
    if triangles.is_empty() {
        return Projected::default();
    }
    let extent = (max[0] - min[0]).max(max[1] - min[1]).max(1e-6);
    let tolerance = extent * 1e-5;
    let faces = triangles
        .iter()
        .map(|t| [on_view(t[0]), on_view(t[1]), on_view(t[2])])
        .collect();
    let cover = Cover::new(faces, extent);

    let mut out = Projected {
        min,
        max,
        ..Projected::default()
    };
    let spot = |p: V3| {
        let q = |v: f64| (v / (extent * 2e-3)).round() as i64;
        (q(p[0]), q(p[1]))
    };
    let mut seen: HashSet<(i64, i64)> = HashSet::new();
    let mut segments: Vec<[V3; 2]> = Vec::new();
    let mut rings: Vec<Ring> = Vec::new();
    let pairs = |line: &[V3]| line.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>();
    let sides = sides_of(&triangles, tolerance);
    let shown = edges.iter().filter(|e| !seam(e, &sides, tolerance));
    for edge in &chains(shown.collect(), tolerance) {
        let flat: Vec<V3> = edge.iter().map(|p| on_view(*p)).collect();
        let face_on: Vec<P2> = flat.iter().map(|p| [p[0], p[1]]).collect();
        // A round edge in the open may be part of a whole circle.
        let found = arc(&face_on).filter(|_| flat.iter().all(|p| !cover.covered(*p)));
        let Some((centre, radius, swept)) = found else {
            segments.extend(pairs(&flat));
            continue;
        };
        let near = extent * 2e-3;
        match rings.iter_mut().find(|r| {
            (r.centre[0] - centre[0]).hypot(r.centre[1] - centre[1]) < near
                && (r.radius - radius).abs() < near
        }) {
            Some(ring) => {
                ring.swept += swept;
                ring.pieces.push(flat);
            }
            None => rings.push(Ring {
                centre,
                radius,
                swept,
                pieces: vec![flat],
            }),
        }
    }
    for ring in rings {
        if ring.swept > std::f64::consts::TAU - 0.05 {
            out.circles.push((ring.centre, ring.radius));
        } else {
            // A quarter of a turn or so is worth naming.
            if ring.swept > 1.0
                && let Some(longest) = ring.pieces.iter().max_by_key(|p| p.len())
            {
                let mid = longest[longest.len() / 2];
                out.arcs.push((ring.centre, ring.radius, [mid[0], mid[1]]));
            }
            for piece in &ring.pieces {
                segments.extend(pairs(piece));
            }
        }
    }
    for [a, b] in silhouettes(sides, eye) {
        segments.push([on_view(a), on_view(b)]);
    }

    // Nothing is drawn again along a circle, such as the edge behind it.
    let near = extent * 2e-3;
    segments.retain(|[a, b]| {
        !out.circles.iter().any(|(c, r)| {
            [a, b]
                .iter()
                .all(|p| ((p[0] - c[0]).hypot(p[1] - c[1]) - r).abs() < near)
        })
    });

    let step = extent / 250.0;
    let mut hidden_runs: Vec<Run> = Vec::new();
    for [a, b] in segments {
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length < tolerance * 10.0 {
            continue;
        }
        let n = (length / step).ceil().clamp(1.0, 2000.0) as usize;
        #[allow(clippy::cast_precision_loss)]
        let at = |k: f64| lerp(a, b, k / n as f64);
        let mut start = 0;
        #[allow(clippy::cast_precision_loss)]
        let shown: Vec<bool> = (0..n).map(|k| !cover.covered(at(k as f64 + 0.5))).collect();
        for k in 1..=n {
            if k < n && shown[k] == shown[start] {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let (p, q) = (at(start as f64), at(k as f64));
            let line = [[p[0], p[1]], [q[0], q[1]]];
            #[allow(clippy::cast_precision_loss)]
            let spots = (start..k)
                .map(|i| spot(at(i as f64 + 0.5)))
                .collect::<Vec<_>>();
            if shown[start] {
                // The same line twice (near and far edges) is drawn once.
                if !spots.iter().all(|s| seen.contains(s)) {
                    out.visible.push(line);
                    seen.extend(spots);
                }
            } else {
                hidden_runs.push((line, spots));
            }
            start = k;
        }
    }
    for (line, spots) in hidden_runs {
        if !spots.iter().all(|s| seen.contains(s)) {
            out.hidden.push(line);
            seen.extend(spots);
        }
    }
    out.cut = cut_lines
        .iter()
        .map(|[a, b]| {
            let (p, q) = (on_view(*a), on_view(*b));
            [[p[0], p[1]], [q[0], q[1]]]
        })
        .collect();
    out
}

/// Lines at 45° filling what `outline` encloses, `gap` apart.
pub fn hatch(outline: &[[P2; 2]], gap: f64) -> Vec<[P2; 2]> {
    let k = std::f64::consts::FRAC_1_SQRT_2;
    // Turned so that the hatch lines are level.
    let turn = |p: P2| [(p[0] + p[1]) * k, (p[1] - p[0]) * k];
    let back = |p: P2| [(p[0] - p[1]) * k, (p[0] + p[1]) * k];
    let turned: Vec<[P2; 2]> = outline.iter().map(|[a, b]| [turn(*a), turn(*b)]).collect();
    let lo = turned
        .iter()
        .flatten()
        .map(|p| p[1])
        .fold(f64::MAX, f64::min);
    let hi = turned
        .iter()
        .flatten()
        .map(|p| p[1])
        .fold(f64::MIN, f64::max);
    let mut out = Vec::new();
    if gap <= 0.0 || lo > hi {
        return out;
    }
    // Off round numbers, so a line does not run through corners.
    let mut y = lo + gap * 0.4137;
    while y < hi && out.len() < 20_000 {
        let mut xs: Vec<f64> = turned
            .iter()
            .filter(|[a, b]| (a[1] <= y) != (b[1] <= y))
            .map(|[a, b]| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]))
            .collect();
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            out.push([back([pair[0], y]), back([pair[1], y])]);
        }
        y += gap;
    }
    out
}
