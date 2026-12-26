//! Small vector helpers and flat loops of the sheet's walls.

use shapeit_core::profile::Segment;

use crate::Wall;

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { scale(a, 1.0 / l) } else { a }
}

/// `v` turned by `theta` about the unit `axis`, right-hand rule.
pub fn rodrigues(v: V3, axis: V3, theta: f64) -> V3 {
    let (s, c) = theta.sin_cos();
    add(
        add(scale(v, c), scale(cross(axis, v), s)),
        scale(axis, dot(axis, v) * (1.0 - c)),
    )
}

pub fn add2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn scale2(a: [f64; 2], s: f64) -> [f64; 2] {
    [a[0] * s, a[1] * s]
}
pub fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub fn mid2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}
pub fn unit2(a: [f64; 2]) -> [f64; 2] {
    let l = a[0].hypot(a[1]);
    if l > 0.0 { scale2(a, 1.0 / l) } else { a }
}

/// The distance from `p` to the segment `a → b`.
pub fn point_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = sub2(b, a);
    let len2 = dot2(ab, ab);
    let t = if len2 > 0.0 {
        (dot2(sub2(p, a), ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist2(p, add2(a, scale2(ab, t)))
}

/// A rectangle `[0, w] × [0, h]`, counter-clockwise.
pub fn rectangle(w: f64, h: f64) -> Vec<Segment> {
    segments(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]])
}

/// The same as [`rectangle`], for a bend's end face.
pub fn rectangle_at(w: f64, h: f64) -> Vec<Segment> {
    rectangle(w, h)
}

/// A closed loop of lines through `points`.
pub fn segments(points: &[[f64; 2]]) -> Vec<Segment> {
    (0..points.len())
        .map(|i| Segment::Line {
            a: points[i],
            b: points[(i + 1) % points.len()],
        })
        .collect()
}

pub fn segment_point(s: &Segment, t: f64) -> [f64; 2] {
    match *s {
        Segment::Line { a, b } => add2(a, scale2(sub2(b, a), t)),
        Segment::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let angle = start + t * sweep;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        }
    }
}

/// The loop as points: line starts, and arcs as short chords.
pub fn line_points(loop_: &[Segment]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for s in loop_ {
        match s {
            Segment::Line { a, .. } => out.push(*a),
            Segment::Arc { sweep, .. } => {
                let n = ((sweep.abs() / 0.1).ceil() as usize).max(2);
                for i in 0..n {
                    out.push(segment_point(s, i as f64 / n as f64));
                }
            }
        }
    }
    out
}

/// Twice the signed area of the loop, positive counter-clockwise.
pub fn signed_area(loop_: &[Segment]) -> f64 {
    area_points(&line_points(loop_))
}

pub fn area(loop_: &[Segment]) -> f64 {
    signed_area(loop_).abs() / 2.0
}

/// Twice the signed area of a polygon.
pub fn area_points(p: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s
}

/// The loop the other way round.
pub fn reverse(loop_: &[Segment]) -> Vec<Segment> {
    loop_
        .iter()
        .rev()
        .map(|s| match *s {
            Segment::Line { a, b } => Segment::Line { a: b, b: a },
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
            } => Segment::Arc {
                center,
                radius,
                start: start + sweep,
                sweep: -sweep,
            },
        })
        .collect()
}

/// A segment through a map of the plane that keeps lengths; `mirrored`
/// when it turns the plane over.
pub fn map_segment(s: Segment, map: &impl Fn([f64; 2]) -> [f64; 2], mirrored: bool) -> Segment {
    match s {
        Segment::Line { a, b } => Segment::Line {
            a: map(a),
            b: map(b),
        },
        Segment::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let c = map(center);
            let p = map([
                center[0] + radius * start.cos(),
                center[1] + radius * start.sin(),
            ]);
            let start = (p[1] - c[1]).atan2(p[0] - c[0]);
            Segment::Arc {
                center: c,
                radius,
                start,
                sweep: if mirrored { -sweep } else { sweep },
            }
        }
    }
}

/// Whether `p` is inside the wall (in its outer loop and outside its
/// holes).
pub fn inside(wall: &Wall, p: [f64; 2]) -> bool {
    in_polygon(&line_points(&wall.outer), p)
        && !wall.holes.iter().any(|h| in_polygon(&line_points(h), p))
}

pub fn in_polygon(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The part of the polygon where `side(p) <= 0`, by Sutherland–Hodgman.
pub fn clip(poly: &[[f64; 2]], side: impl Fn([f64; 2]) -> f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (sa, sb) = (side(a), side(b));
        if sa <= 0.0 {
            out.push(a);
        }
        if (sa < 0.0 && sb > 0.0) || (sa > 0.0 && sb < 0.0) {
            let t = sa / (sa - sb);
            out.push(add2(a, scale2(sub2(b, a), t)));
        }
    }
    // Drop repeated points.
    let mut clean: Vec<[f64; 2]> = Vec::new();
    for p in out {
        if clean.last().is_none_or(|q| dist2(*q, p) > 1e-9) {
            clean.push(p);
        }
    }
    if clean.len() > 1 && dist2(clean[0], clean[clean.len() - 1]) < 1e-9 {
        clean.pop();
    }
    clean
}

/// Whether segments `a → b` and `c → d` cross inside both (not at ends).
pub fn crosses(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let o = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let eps = 1e-7;
    let (d1, d2) = (o(a, b, c), o(a, b, d));
    let (d3, d4) = (o(c, d, a), o(c, d, b));
    ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps))
        && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps))
}
