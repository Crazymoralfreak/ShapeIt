//! Closed regions of a sketch: what extrusion and the other profile
//! operations take (plan phase 3, "поиск замкнутых областей").
//!
//! Curves are split where they cross or touch, the pieces make a planar
//! graph, and its faces are traced with the area on their left. A face
//! traced counter-clockwise is a region; the clockwise outline of a
//! separate group of curves inside it is one of its holes. Crossing
//! contours therefore give every piece of their overlap as a region of
//! its own, as in Shapr3D.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use crate::Sketch;
use crate::model::*;

/// A piece of a region's boundary.
#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Line {
        a: [f64; 2],
        b: [f64; 2],
        curve: CurveId,
    },
    /// From the angle `start`, turning by `sweep` radians (positive is
    /// counter-clockwise).
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        sweep: f64,
        curve: CurveId,
    },
}

impl Segment {
    pub fn curve(&self) -> CurveId {
        match self {
            Segment::Line { curve, .. } | Segment::Arc { curve, .. } => *curve,
        }
    }

    pub fn point_at(&self, t: f64) -> [f64; 2] {
        match self {
            Segment::Line { a, b, .. } => [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])],
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                let angle = start + t * sweep;
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ]
            }
        }
    }

    pub fn start(&self) -> [f64; 2] {
        self.point_at(0.0)
    }

    pub fn end(&self) -> [f64; 2] {
        self.point_at(1.0)
    }

    /// The direction it leaves its start in, as an angle.
    fn leaving(&self) -> f64 {
        match self {
            Segment::Line { a, b, .. } => (b[1] - a[1]).atan2(b[0] - a[0]),
            Segment::Arc { start, sweep, .. } => {
                let turn = if *sweep > 0.0 { PI / 2.0 } else { -PI / 2.0 };
                normalise(start + turn)
            }
        }
    }

    /// Signed curvature: positive turns left.
    fn curvature(&self) -> f64 {
        match self {
            Segment::Line { .. } => 0.0,
            Segment::Arc { radius, sweep, .. } => sweep.signum() / radius,
        }
    }

    pub fn reversed(&self) -> Segment {
        match self {
            Segment::Line { a, b, curve } => Segment::Line {
                a: *b,
                b: *a,
                curve: *curve,
            },
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
                curve,
            } => Segment::Arc {
                center: *center,
                radius: *radius,
                start: start + sweep,
                sweep: -sweep,
                curve: *curve,
            },
        }
    }

    /// The part between parameters `t0` and `t1`.
    fn piece(&self, t0: f64, t1: f64) -> Segment {
        match self {
            Segment::Line { curve, .. } => Segment::Line {
                a: self.point_at(t0),
                b: self.point_at(t1),
                curve: *curve,
            },
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
                curve,
            } => Segment::Arc {
                center: *center,
                radius: *radius,
                start: start + t0 * sweep,
                sweep: (t1 - t0) * sweep,
                curve: *curve,
            },
        }
    }

    /// Points along it, without its end: a chord error under 0.01 mm.
    pub fn tessellate(&self, out: &mut Vec<[f64; 2]>) {
        match self {
            Segment::Line { a, .. } => out.push(*a),
            Segment::Arc { radius, sweep, .. } => {
                let step = (2.0 * (1.0 - 0.01 / radius.max(0.01)).acos()).clamp(1e-3, PI / 36.0);
                let n = ((sweep.abs() / step).ceil() as usize).max(2);
                for i in 0..n {
                    out.push(self.point_at(i as f64 / n as f64));
                }
            }
        }
    }

    fn length(&self) -> f64 {
        match self {
            Segment::Line { a, b, .. } => (b[0] - a[0]).hypot(b[1] - a[1]),
            Segment::Arc { radius, sweep, .. } => radius * sweep.abs(),
        }
    }
}

fn normalise(angle: f64) -> f64 {
    let a = angle.rem_euclid(TAU);
    if a > PI { a - TAU } else { a }
}

/// A closed chain of segments, each starting where the last ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub segments: Vec<Segment>,
}

impl Loop {
    pub fn polygon(&self) -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for s in &self.segments {
            s.tessellate(&mut out);
        }
        out
    }

    /// Positive when counter-clockwise; exact for arcs.
    pub fn area(&self) -> f64 {
        self.segments
            .iter()
            .map(|s| {
                let (a, b) = (s.start(), s.end());
                let chord = (a[0] * b[1] - b[0] * a[1]) / 2.0;
                match s {
                    Segment::Line { .. } => chord,
                    // The circular segment between the chord and the arc.
                    Segment::Arc { radius, sweep, .. } => {
                        chord + radius * radius / 2.0 * (sweep - sweep.sin())
                    }
                }
            })
            .sum()
    }

    pub fn contains(&self, p: [f64; 2]) -> bool {
        inside(&self.polygon(), p)
    }

    /// The sketch curves it runs along.
    pub fn curves(&self) -> Vec<CurveId> {
        let mut out: Vec<CurveId> = self.segments.iter().map(Segment::curve).collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if p[0] < x {
                odd = !odd;
            }
        }
    }
    odd
}

/// An area bounded by an outer loop, less its holes.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// Counter-clockwise.
    pub outer: Loop,
    /// Clockwise.
    pub holes: Vec<Loop>,
    pub area: f64,
}

impl Region {
    pub fn contains(&self, p: [f64; 2]) -> bool {
        self.outer.contains(p) && !self.holes.iter().any(|h| h.contains(p))
    }

    /// A point well inside: references to the region keep it, so they
    /// survive regions being found in another order.
    pub fn interior_point(&self) -> [f64; 2] {
        let outer = self.outer.polygon();
        let holes: Vec<Vec<[f64; 2]>> = self.holes.iter().map(Loop::polygon).collect();
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in &outer {
            low = low.min(p[1]);
            high = high.max(p[1]);
        }
        // The widest span over a few horizontal lines.
        let mut best = (0.0, outer.first().copied().unwrap_or_default());
        for k in 1..16 {
            let y = low + (high - low) * (k as f64 + 0.37) / 16.0;
            let mut xs = Vec::new();
            for poly in std::iter::once(&outer).chain(holes.iter()) {
                let n = poly.len();
                for i in 0..n {
                    let (a, b) = (poly[i], poly[(i + 1) % n]);
                    if (a[1] > y) != (b[1] > y) {
                        xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                if let [x0, x1] = pair {
                    let width = x1 - x0;
                    if width > best.0 {
                        best = (width, [(x0 + x1) / 2.0, y]);
                    }
                }
            }
        }
        best.1
    }
}

/// The segments a curve is made of; splines and ellipses as short lines.
pub fn segments_of(sketch: &Sketch, curve: &Curve) -> Vec<Segment> {
    let id = curve.id;
    let at = |p: PointId| sketch.at(p);
    match &curve.geometry {
        Geometry::Line { a, b } => vec![Segment::Line {
            a: at(*a),
            b: at(*b),
            curve: id,
        }],
        Geometry::Arc { center, start, end } => {
            let (c, s, e) = (at(*center), at(*start), at(*end));
            let radius = (s[0] - c[0]).hypot(s[1] - c[1]);
            let a0 = (s[1] - c[1]).atan2(s[0] - c[0]);
            let a1 = (e[1] - c[1]).atan2(e[0] - c[0]);
            let mut sweep = (a1 - a0).rem_euclid(TAU);
            if sweep < 1e-12 {
                sweep = TAU;
            }
            vec![Segment::Arc {
                center: c,
                radius,
                start: a0,
                sweep,
                curve: id,
            }]
        }
        Geometry::Circle { center, radius } => vec![Segment::Arc {
            center: at(*center),
            radius: *radius,
            start: 0.0,
            sweep: TAU,
            curve: id,
        }],
        Geometry::Ellipse {
            center,
            major,
            minor,
        } => {
            let (c, m) = (at(*center), at(*major));
            let axis = [m[0] - c[0], m[1] - c[1]];
            let a = axis[0].hypot(axis[1]);
            let u = [axis[0] / a.max(1e-12), axis[1] / a.max(1e-12)];
            let v = [-u[1], u[0]];
            let n = 96;
            let pts: Vec<[f64; 2]> = (0..n)
                .map(|i| {
                    let t = TAU * i as f64 / n as f64;
                    let (x, y) = (a * t.cos(), minor * t.sin());
                    [c[0] + x * u[0] + y * v[0], c[1] + x * u[1] + y * v[1]]
                })
                .collect();
            polyline(&pts, true, id)
        }
        Geometry::Spline {
            points,
            spline,
            closed,
        } => {
            let pts: Vec<[f64; 2]> = points.iter().map(|p| at(*p)).collect();
            polyline(&spline_points(&pts, *spline, *closed), *closed, id)
        }
        Geometry::Point { .. } => Vec::new(),
    }
}

fn polyline(pts: &[[f64; 2]], closed: bool, curve: CurveId) -> Vec<Segment> {
    let n = pts.len();
    let count = if closed { n } else { n.saturating_sub(1) };
    (0..count)
        .map(|i| Segment::Line {
            a: pts[i],
            b: pts[(i + 1) % n],
            curve,
        })
        .collect()
}

/// Points along a spline: Catmull-Rom through its points, or a uniform
/// cubic B-spline on its control polygon (clamped when open).
pub fn spline_points(pts: &[[f64; 2]], kind: SplineKind, closed: bool) -> Vec<[f64; 2]> {
    let n = pts.len();
    if n < 2 {
        return pts.to_vec();
    }
    let get = |i: isize| -> [f64; 2] {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let steps = 16;
    let mut out = Vec::new();
    match kind {
        SplineKind::Through => {
            let spans = if closed { n } else { n - 1 };
            for i in 0..spans as isize {
                let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
                for s in 0..steps {
                    let t = s as f64 / steps as f64;
                    let (t2, t3) = (t * t, t * t * t);
                    out.push(std::array::from_fn(|k| {
                        0.5 * (2.0 * p1[k]
                            + (-p0[k] + p2[k]) * t
                            + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                            + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3)
                    }));
                }
            }
            if !closed {
                out.push(pts[n - 1]);
            }
        }
        SplineKind::Control => {
            // Open: the ends are repeated so the curve starts and ends at them.
            let ext: Vec<[f64; 2]> = if closed {
                (0..n as isize + 3).map(get).collect()
            } else {
                let mut v = vec![pts[0], pts[0]];
                v.extend_from_slice(pts);
                v.push(pts[n - 1]);
                v.push(pts[n - 1]);
                v
            };
            for i in 0..ext.len().saturating_sub(3) {
                let (p0, p1, p2, p3) = (ext[i], ext[i + 1], ext[i + 2], ext[i + 3]);
                for s in 0..steps {
                    let t = s as f64 / steps as f64;
                    let (t2, t3) = (t * t, t * t * t);
                    let b0 = (1.0 - t).powi(3) / 6.0;
                    let b1 = (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0;
                    let b2 = (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0;
                    let b3 = t3 / 6.0;
                    out.push(std::array::from_fn(|k| {
                        b0 * p0[k] + b1 * p1[k] + b2 * p2[k] + b3 * p3[k]
                    }));
                }
            }
            if !closed {
                out.push(pts[n - 1]);
            }
        }
    }
    out
}

const EPS: f64 = 1e-7;

/// Where two segments meet, as parameters on each.
pub fn intersections(s: &Segment, t: &Segment) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    match (s, t) {
        (Segment::Line { a, b, .. }, Segment::Line { a: c, b: d, .. }) => {
            let r = [b[0] - a[0], b[1] - a[1]];
            let q = [d[0] - c[0], d[1] - c[1]];
            let den = r[0] * q[1] - r[1] * q[0];
            let ac = [c[0] - a[0], c[1] - a[1]];
            let (lr, lq) = (r[0].hypot(r[1]), q[0].hypot(q[1]));
            if den.abs() > 1e-12 * lr * lq {
                let u = (ac[0] * q[1] - ac[1] * q[0]) / den;
                let v = (ac[0] * r[1] - ac[1] * r[0]) / den;
                if within(u, lr) && within(v, lq) {
                    out.push((u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)));
                }
            } else if (ac[0] * r[1] - ac[1] * r[0]).abs() <= EPS * lr {
                // On one line: each one's ends that lie on the other.
                let on_s = |p: [f64; 2]| ((p[0] - a[0]) * r[0] + (p[1] - a[1]) * r[1]) / (lr * lr);
                let on_t = |p: [f64; 2]| ((p[0] - c[0]) * q[0] + (p[1] - c[1]) * q[1]) / (lq * lq);
                for p in [*c, *d] {
                    let u = on_s(p);
                    if within(u, lr) {
                        out.push((u.clamp(0.0, 1.0), on_t(p).clamp(0.0, 1.0)));
                    }
                }
                for p in [*a, *b] {
                    let v = on_t(p);
                    if within(v, lq) {
                        out.push((on_s(p).clamp(0.0, 1.0), v.clamp(0.0, 1.0)));
                    }
                }
            }
        }
        (Segment::Line { .. }, Segment::Arc { .. }) => {
            for (u, v) in intersections(t, s) {
                out.push((v, u));
            }
        }
        (Segment::Arc { center, radius, .. }, Segment::Line { a, b, .. }) => {
            let d = [b[0] - a[0], b[1] - a[1]];
            let f = [a[0] - center[0], a[1] - center[1]];
            let qa = d[0] * d[0] + d[1] * d[1];
            let qb = 2.0 * (f[0] * d[0] + f[1] * d[1]);
            let qc = f[0] * f[0] + f[1] * f[1] - radius * radius;
            let disc = qb * qb - 4.0 * qa * qc;
            let l = qa.sqrt();
            if disc >= -EPS * l * radius {
                let root = disc.max(0.0).sqrt();
                let mut ts = vec![(-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa)];
                if root < 1e-12 {
                    ts.truncate(1);
                }
                for v in ts {
                    if within(v, l) {
                        let v = v.clamp(0.0, 1.0);
                        let p = t.point_at(v);
                        if let Some(u) = arc_param(s, p) {
                            out.push((u, v));
                        }
                    }
                }
            }
        }
        (
            Segment::Arc {
                center: c0,
                radius: r0,
                ..
            },
            Segment::Arc {
                center: c1,
                radius: r1,
                ..
            },
        ) => {
            let d = (c1[0] - c0[0]).hypot(c1[1] - c0[1]);
            if d < EPS {
                return out;
            }
            if d > r0 + r1 + EPS || d < (r0 - r1).abs() - EPS {
                return out;
            }
            let a = (r0 * r0 - r1 * r1 + d * d) / (2.0 * d);
            let h = (r0 * r0 - a * a).max(0.0).sqrt();
            let m = [
                c0[0] + a * (c1[0] - c0[0]) / d,
                c0[1] + a * (c1[1] - c0[1]) / d,
            ];
            let off = [-(c1[1] - c0[1]) / d * h, (c1[0] - c0[0]) / d * h];
            let mut pts = vec![[m[0] + off[0], m[1] + off[1]]];
            if h > 1e-9 {
                pts.push([m[0] - off[0], m[1] - off[1]]);
            }
            for p in pts {
                if let (Some(u), Some(v)) = (arc_param(s, p), arc_param(t, p)) {
                    out.push((u, v));
                }
            }
        }
    }
    out
}

fn within(t: f64, length: f64) -> bool {
    let slack = EPS / length.max(EPS);
    (-slack..=1.0 + slack).contains(&t)
}

/// The parameter of a point on an arc's circle, if the arc covers it.
fn arc_param(arc: &Segment, p: [f64; 2]) -> Option<f64> {
    let Segment::Arc {
        center,
        radius,
        start,
        sweep,
        ..
    } = arc
    else {
        return None;
    };
    let angle = (p[1] - center[1]).atan2(p[0] - center[0]);
    let mut d = (angle - start) * sweep.signum();
    d = d.rem_euclid(TAU);
    let slack = EPS / radius.max(EPS);
    let span = sweep.abs();
    if d <= span + slack {
        Some((d / span).min(1.0))
    } else if d >= TAU - slack {
        Some(0.0)
    } else {
        None
    }
}

/// The regions that lie inside an even number of other outlines: what is
/// solid when outlines inside outlines are read as holes.
pub fn at_even_depth(found: &[Region]) -> Vec<usize> {
    (0..found.len())
        .filter(|&i| {
            // A point inside, not on the outline: regions side by side share
            // outlines and neither is inside the other.
            let p = found[i].interior_point();
            let depth = found
                .iter()
                .enumerate()
                .filter(|(j, r)| {
                    *j != i && r.outer.area() > found[i].outer.area() && r.outer.contains(p)
                })
                .count();
            depth % 2 == 0
        })
        .collect()
}

/// Every closed region of the sketch's curves (construction left out).
pub fn regions(sketch: &Sketch) -> Vec<Region> {
    let segments: Vec<Segment> = sketch
        .curves
        .iter()
        .filter(|c| !c.construction)
        .flat_map(|c| segments_of(sketch, c))
        .filter(|s| s.length() > EPS)
        .collect();
    regions_of(&segments)
}

/// The regions bounded by any segments.
pub fn regions_of(segments: &[Segment]) -> Vec<Region> {
    // Split every segment where others meet it.
    let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segments.len()];
    for i in 0..segments.len() {
        for j in i + 1..segments.len() {
            for (u, v) in intersections(&segments[i], &segments[j]) {
                cuts[i].push(u);
                cuts[j].push(v);
            }
        }
    }
    let mut graph = Graph::default();
    for (segment, cuts) in segments.iter().zip(&mut cuts) {
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() * segment.length() < EPS);
        for pair in cuts.windows(2) {
            let piece = segment.piece(pair[0], pair[1]);
            if piece.length() > EPS {
                graph.add(piece);
            }
        }
    }
    graph.prune();
    graph.faces()
}

#[derive(Default)]
struct Graph {
    vertices: Vec<[f64; 2]>,
    /// Vertex ids by their rounded place, for merging.
    grid: HashMap<(i64, i64), Vec<usize>>,
    edges: Vec<(usize, usize, Segment)>,
    removed: Vec<bool>,
}

impl Graph {
    fn vertex(&mut self, p: [f64; 2]) -> usize {
        let cell = 1e-5;
        let key = ((p[0] / cell).round() as i64, (p[1] / cell).round() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(ids) = self.grid.get(&(key.0 + dx, key.1 + dy)) {
                    for &id in ids {
                        let q = self.vertices[id];
                        if (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-6 {
                            return id;
                        }
                    }
                }
            }
        }
        let id = self.vertices.len();
        self.vertices.push(p);
        self.grid.entry(key).or_default().push(id);
        id
    }

    fn add(&mut self, segment: Segment) {
        let (u, v) = (self.vertex(segment.start()), self.vertex(segment.end()));
        // The same piece twice (overlapping lines) is one edge.
        let mid = segment.point_at(0.5);
        let twin = self.edges.iter().any(|(a, b, s)| {
            ((*a == u && *b == v) || (*a == v && *b == u)) && {
                let m = s.point_at(0.5);
                (m[0] - mid[0]).hypot(m[1] - mid[1]) < 1e-6
            }
        });
        if !twin {
            self.edges.push((u, v, segment));
            self.removed.push(false);
        }
    }

    /// Removes ends that lead nowhere: they bound nothing.
    fn prune(&mut self) {
        loop {
            let mut degree = vec![0usize; self.vertices.len()];
            for (i, (u, v, _)) in self.edges.iter().enumerate() {
                if !self.removed[i] {
                    degree[*u] += 1;
                    degree[*v] += 1;
                }
            }
            let mut changed = false;
            for (i, (u, v, _)) in self.edges.iter().enumerate() {
                if !self.removed[i] && (degree[*u] == 1 || degree[*v] == 1) {
                    self.removed[i] = true;
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }

    fn faces(&self) -> Vec<Region> {
        // Half-edge 2e runs along edge e, 2e+1 against it.
        let live: Vec<usize> = (0..self.edges.len())
            .filter(|&e| !self.removed[e])
            .collect();
        let half = |h: usize| -> (usize, usize, Segment) {
            let (u, v, s) = &self.edges[h / 2];
            if h.is_multiple_of(2) {
                (*u, *v, s.clone())
            } else {
                (*v, *u, s.reversed())
            }
        };
        let mut outgoing: HashMap<usize, Vec<(f64, f64, usize)>> = HashMap::new();
        for &e in &live {
            for h in [2 * e, 2 * e + 1] {
                let (from, _, s) = half(h);
                outgoing
                    .entry(from)
                    .or_default()
                    .push((s.leaving(), s.curvature(), h));
            }
        }
        for list in outgoing.values_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        }
        let next = |h: usize| -> Option<usize> {
            let (_, to, _) = half(h);
            let list = outgoing.get(&to)?;
            let i = list.iter().position(|&(_, _, g)| g == h ^ 1)?;
            Some(list[(i + list.len() - 1) % list.len()].2)
        };
        // Which group of touching curves each vertex is in.
        let mut group: Vec<usize> = (0..self.vertices.len()).collect();
        fn root(g: &mut [usize], mut v: usize) -> usize {
            while g[v] != v {
                g[v] = g[g[v]];
                v = g[v];
            }
            v
        }
        for &e in &live {
            let (u, v, _) = &self.edges[e];
            let (a, b) = (root(&mut group, *u), root(&mut group, *v));
            group[a] = b;
        }
        let mut seen = vec![false; 2 * self.edges.len()];
        let mut cycles: Vec<(Loop, f64, usize)> = Vec::new();
        for &e in &live {
            for start in [2 * e, 2 * e + 1] {
                if seen[start] {
                    continue;
                }
                let mut segments = Vec::new();
                let mut h = start;
                let mut closed = false;
                for _ in 0..2 * self.edges.len() + 1 {
                    seen[h] = true;
                    segments.push(half(h).2);
                    match next(h) {
                        Some(n) if n == start => {
                            closed = true;
                            break;
                        }
                        Some(n) if !seen[n] => h = n,
                        _ => break,
                    }
                }
                if closed {
                    let lp = Loop { segments };
                    let area = lp.area();
                    let g = root(&mut group, half(start).0);
                    cycles.push((lp, area, g));
                }
            }
        }
        let mut regions: Vec<Region> = cycles
            .iter()
            .filter(|(_, area, _)| *area > EPS)
            .map(|(lp, area, _)| Region {
                outer: lp.clone(),
                holes: Vec::new(),
                area: *area,
            })
            .collect();
        let groups: Vec<usize> = cycles
            .iter()
            .filter(|(_, area, _)| *area > EPS)
            .map(|c| c.2)
            .collect();
        for (lp, area, g) in &cycles {
            if *area >= -EPS {
                continue;
            }
            let probe = lp.segments[0].point_at(0.5);
            let owner = regions
                .iter()
                .enumerate()
                .filter(|(i, r)| groups[*i] != *g && r.outer.contains(probe))
                .min_by(|a, b| a.1.area.total_cmp(&b.1.area))
                .map(|(i, _)| i);
            if let Some(i) = owner {
                regions[i].area += area;
                regions[i].holes.push(lp.clone());
            }
        }
        // Holes of holes are regions of their own already; a region keeps
        // only the holes directly in it.
        for region in &mut regions {
            let holes = std::mem::take(&mut region.holes);
            let kept: Vec<Loop> = holes
                .iter()
                .filter(|h| {
                    let p = h.segments[0].point_at(0.5);
                    !holes
                        .iter()
                        .any(|other| !std::ptr::eq(*h, other) && other.contains(p))
                })
                .cloned()
                .collect();
            region.area = region.outer.area() + kept.iter().map(Loop::area).sum::<f64>();
            region.holes = kept;
        }
        regions.sort_by(|a, b| {
            let (pa, pb) = (a.interior_point(), b.interior_point());
            pa[0].total_cmp(&pb[0]).then(pa[1].total_cmp(&pb[1]))
        });
        regions
    }
}

/// The region a point is in, if any.
pub fn region_at(regions: &[Region], p: [f64; 2]) -> Option<usize> {
    regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.contains(p))
        .min_by(|a, b| a.1.area.total_cmp(&b.1.area))
        .map(|(i, _)| i)
}
