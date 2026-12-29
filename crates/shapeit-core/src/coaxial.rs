//! Exact booleans of solids turned about one axis: cylinders, cones, discs,
//! rings and what was made of them. The kernel cannot combine such bodies
//! when their faces coincide (a boss flush with a flange), so it is done in
//! the half-plane instead: each body is the flat figure that sweeps it, the
//! two figures are combined, and the result is swept round again.

use std::f64::consts::{PI, TAU};

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::Facets;
use crate::fillet::EdgeProfile;
use crate::measure::circle;
use crate::profile::{Profile, Segment};

/// A point of the half-plane: distance from the axis and height along it.
type P = [f64; 2];
type Side = [P; 2];

struct Axis {
    origin: Point3,
    direction: Vector3,
}

impl Axis {
    fn of(&self, p: Point3) -> P {
        let d = p - self.origin;
        let z = d.dot(self.direction);
        [(d - self.direction * z).magnitude(), z]
    }

    fn holds(&self, p: Point3, tolerance: f64) -> bool {
        self.of(p)[0] <= tolerance
    }

    fn along(&self, direction: Vector3) -> bool {
        direction.cross(self.direction).magnitude() < 1e-7
    }
}

/// The first circular edge gives the axis; every other edge must be a
/// circle round it or a straight line in a plane through it.
fn axis_of(solid: &Solid, tolerance: f64) -> Option<Axis> {
    let edges: Vec<Edge> = solid
        .boundaries()
        .iter()
        .flat_map(|s| s.edge_iter())
        .collect();
    let (origin, direction, _) = edges.iter().find_map(|e| circle(&e.curve()))?;
    let axis = Axis { origin, direction };
    for edge in &edges {
        let curve = edge.curve();
        if let Some((centre, normal, _)) = circle(&curve) {
            if !(axis.holds(centre, tolerance) && axis.along(normal)) {
                return None;
            }
            continue;
        }
        // Straight, and in one half-plane with the axis.
        let (t0, t1) = curve.range_tuple();
        let (a, m, b) = (curve.subs(t0), curve.subs((t0 + t1) / 2.0), curve.subs(t1));
        if (m - a.midpoint(b)).magnitude() > tolerance {
            return None;
        }
        let across = |p: Point3| {
            let d = p - axis.origin;
            d - axis.direction * d.dot(axis.direction)
        };
        let (u, v) = (across(a), across(b));
        if u.cross(v).magnitude() > tolerance * (u.magnitude() + v.magnitude()) {
            return None;
        }
    }
    Some(axis)
}

/// A round tool turned about its own axis: the same shape with its seam
/// elsewhere. `None` when it is not turned about one axis.
pub(crate) fn about_own_axis(tool: &Body, degrees: f64) -> Option<Body> {
    let Shape::Exact(solid) = &tool.shape else {
        return None;
    };
    let (min, max) = tool.bounding_box();
    let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
    let axis = axis_of(solid, size * 1e-6)?;
    tool.rotated(axis.origin.into(), axis.direction.into(), degrees)
        .ok()
}

/// Whether the origin of a plane lies in the triangle (or on its edge).
fn covers_origin(t: [[f64; 2]; 3], tolerance: f64) -> bool {
    let side = |a: [f64; 2], b: [f64; 2]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        (d[0] * -a[1] - d[1] * -a[0]) / d[0].hypot(d[1]).max(1e-300)
    };
    let s = [side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0])];
    s.iter().all(|&v| v >= -tolerance) || s.iter().all(|&v| v <= tolerance)
}

/// The sides of the figure that sweeps the body, one or more for each face.
/// `None` when a face is not a plane across the axis, a cylinder or a cone.
fn sides(facets: &Facets, axis: &Axis, tolerance: f64) -> Option<Vec<Side>> {
    let count = facets.faces.iter().max().map_or(0, |&f| f as usize + 1);
    let mut faces: Vec<Vec<[u32; 3]>> = vec![Vec::new(); count];
    for (t, &f) in facets.triangles.iter().zip(&facets.faces) {
        faces[f as usize].push(*t);
    }
    let u = perpendicular(axis.direction);
    let v = axis.direction.cross(u);
    let mut out: Vec<Side> = Vec::new();
    // A face swept in quarters gives the same side four times.
    let add = |out: &mut Vec<Side>, side: Side| {
        let same =
            |p: P, q: P| (p[0] - q[0]).abs() <= tolerance && (p[1] - q[1]).abs() <= tolerance;
        if !out
            .iter()
            .any(|&[a, b]| same(a, side[0]) && same(b, side[1]))
        {
            out.push(side);
        }
    };
    for face in faces.iter().filter(|f| !f.is_empty()) {
        let points: Vec<Point3> = face
            .iter()
            .flatten()
            .map(|&i| {
                let p = facets.positions[i as usize];
                Point3::new(p[0], p[1], p[2])
            })
            .collect();
        let flat: Vec<P> = points.iter().map(|&p| axis.of(p)).collect();
        let low = flat.iter().copied().min_by(|a, b| a[1].total_cmp(&b[1]))?;
        let high = flat.iter().copied().max_by(|a, b| a[1].total_cmp(&b[1]))?;
        if high[1] - low[1] <= tolerance {
            // Across the axis: a disc, or a ring between two radii.
            let outer = flat.iter().map(|p| p[0]).fold(0.0, f64::max);
            let whole = points.chunks(3).any(|t| {
                let at = |p: Point3| {
                    let d = p - axis.origin;
                    [d.dot(u), d.dot(v)]
                };
                covers_origin([at(t[0]), at(t[1]), at(t[2])], tolerance)
            });
            let inner = if whole {
                0.0
            } else {
                flat.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min)
            };
            add(&mut out, [[inner, low[1]], [outer, low[1]]]);
            continue;
        }
        let slope = (high[0] - low[0]) / (high[1] - low[1]);
        if flat
            .iter()
            .any(|p| (p[0] - low[0] - (p[1] - low[1]) * slope).abs() > tolerance)
        {
            return None;
        }
        add(&mut out, [low, high]);
    }
    Some(out)
}

fn perpendicular(direction: Vector3) -> Vector3 {
    let other = if direction.x.abs() < 0.9 {
        Vector3::unit_x()
    } else {
        Vector3::unit_y()
    };
    (other - direction * other.dot(direction)).normalize()
}

/// Whether `p` is inside the figure: a ray away from the axis crosses its
/// sides an odd number of times. The axis closes the figure and is never
/// crossed by such a ray.
fn inside(sides: &[Side], p: P) -> bool {
    sides
        .iter()
        .filter(|[a, b]| {
            (a[1] > p[1]) != (b[1] > p[1])
                && a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > p[0]
        })
        .count()
        % 2
        == 1
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The point of `points` equal to `p`, adding it if there is none.
fn vertex(points: &mut Vec<P>, p: P, tolerance: f64) -> usize {
    let near = |q: &P| (q[0] - p[0]).abs() <= tolerance && (q[1] - p[1]).abs() <= tolerance;
    points.iter().position(near).unwrap_or_else(|| {
        points.push(p);
        points.len() - 1
    })
}

/// The boundary of the two figures combined, as closed loops. A loop that
/// reaches the axis comes as an open chain from the top point of the axis to
/// the bottom one. The flag says which it is.
fn combine(
    a: &[Side],
    b: &[Side],
    operation: Boolean,
    tolerance: f64,
) -> Option<Vec<(Vec<P>, bool)>> {
    let mut points: Vec<P> = Vec::new();
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    let all: Vec<Side> = a.iter().chain(b).copied().collect();
    for &[p, q] in &all {
        let d = sub(q, p);
        let length = dot(d, d).sqrt();
        if length <= tolerance {
            continue;
        }
        // Cut the side where others cross it or end on it.
        let mut cuts = vec![0.0, 1.0];
        for &[r, s] in &all {
            for end in [r, s] {
                let w = sub(end, p);
                if (cross(d, w) / length).abs() <= tolerance {
                    cuts.push(dot(w, d) / (length * length));
                }
            }
            let e = sub(s, r);
            let denominator = cross(d, e);
            if denominator.abs() > 1e-9 * length * dot(e, e).sqrt() {
                let w = sub(r, p);
                let (t, k) = (cross(w, e) / denominator, cross(w, d) / denominator);
                if (-1e-9..=1.0 + 1e-9).contains(&k) {
                    cuts.push(t);
                }
            }
        }
        cuts.retain(|t| (0.0..=1.0).contains(t));
        cuts.sort_by(f64::total_cmp);
        let mut last = vertex(&mut points, p, tolerance);
        for t in cuts {
            let at = [p[0] + d[0] * t, p[1] + d[1] * t];
            let next = vertex(&mut points, at, tolerance);
            if next != last {
                let piece = (last.min(next), last.max(next));
                if !pieces.contains(&piece) {
                    pieces.push(piece);
                }
                last = next;
            }
        }
    }
    let keeps = |p: P| {
        let (x, y) = (inside(a, p), inside(b, p));
        match operation {
            Boolean::Union => x || y,
            Boolean::Difference => x && !y,
            Boolean::Intersection => x && y,
        }
    };
    // A piece bounds the result when it is inside on one side only.
    pieces.retain(|&(i, j)| {
        let (p, q) = (points[i], points[j]);
        let d = sub(q, p);
        let length = dot(d, d).sqrt();
        let step = tolerance * 4.0;
        let n = [-d[1] / length * step, d[0] / length * step];
        let m = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
        // The axis itself is no side.
        if m[0] <= tolerance {
            return false;
        }
        keeps([m[0] + n[0], m[1] + n[1]]) != keeps([m[0] - n[0], m[1] - n[1]])
    });
    // Join them into chains: first those ending on the axis, then rings.
    let degree = |pieces: &[(usize, usize)], i: usize| {
        pieces.iter().filter(|(a, b)| *a == i || *b == i).count()
    };
    for (i, point) in points.iter().enumerate() {
        let n = degree(&pieces, i);
        let on_axis = point[0] <= tolerance;
        if n != 0 && n != 2 && !(on_axis && n == 1) {
            return None;
        }
    }
    let mut starts: Vec<usize> = (0..points.len())
        .filter(|&i| points[i][0] <= tolerance && degree(&pieces, i) == 1)
        .collect();
    starts.sort_by(|&i, &j| points[j][1].total_cmp(&points[i][1]));
    let mut loops = Vec::new();
    let walk = |pieces: &mut Vec<(usize, usize)>, start: usize| -> Vec<P> {
        let mut chain = vec![start];
        let mut at = start;
        while let Some(k) = pieces.iter().position(|(a, b)| *a == at || *b == at) {
            let (a, b) = pieces.swap_remove(k);
            at = if a == at { b } else { a };
            if at == start {
                break;
            }
            chain.push(at);
        }
        straighten(
            chain.iter().map(|&i| points[i]).collect(),
            at == start,
            tolerance,
        )
    };
    for start in starts {
        if pieces.iter().any(|(a, b)| *a == start || *b == start) {
            loops.push((walk(&mut pieces, start), true));
        }
    }
    while let Some(&(start, _)) = pieces.first() {
        loops.push((walk(&mut pieces, start), false));
    }
    Some(loops)
}

/// The chain without points in the middle of a straight run.
fn straighten(mut chain: Vec<P>, ring: bool, tolerance: f64) -> Vec<P> {
    let mut i = 0;
    while chain.len() > 2 && i < chain.len() {
        let n = chain.len();
        if !ring && (i == 0 || i == n - 1) {
            i += 1;
            continue;
        }
        let (p, q, r) = (chain[(i + n - 1) % n], chain[i], chain[(i + 1) % n]);
        let d = sub(r, p);
        let length = dot(d, d).sqrt();
        if length > tolerance && (cross(d, sub(q, p)) / length).abs() <= tolerance {
            chain.remove(i);
        } else {
            i += 1;
        }
    }
    chain
}

fn area(ring: &[P]) -> f64 {
    (0..ring.len())
        .map(|i| cross(ring[i], ring[(i + 1) % ring.len()]) / 2.0)
        .sum()
}

/// The value without the noise of the last digits, so that points that are
/// one stay one.
fn clean(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

/// A corner of a figure's outline and the side that leaves it: straight,
/// or an arc round `centre`.
#[derive(Clone, Copy)]
struct Node {
    at: P,
    centre: Option<P>,
}

/// An outline and whether it ends on the axis (then it is open there).
type Outline = (Vec<Node>, bool);

fn outlines(loops: Vec<(Vec<P>, bool)>) -> Vec<Outline> {
    loops
        .into_iter()
        .map(|(c, open)| {
            let nodes = c
                .into_iter()
                .map(|p| Node {
                    at: [clean(p[0]), clean(p[1])],
                    centre: None,
                })
                .collect();
            (nodes, open)
        })
        .collect()
}

/// The point halfway along the side from `a` to `b` round `centre`.
fn halfway(a: P, b: P, centre: P) -> P {
    let radius = sub(a, centre);
    let radius = dot(radius, radius).sqrt();
    let chord = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let out = sub(chord, centre);
    let length = dot(out, out).sqrt().max(1e-300);
    [
        centre[0] + out[0] / length * radius,
        centre[1] + out[1] / length * radius,
    ]
}

/// The body that the loops sweep round the axis.
fn revolved(loops: &[Outline], axis: &Axis) -> Option<Result<Body>> {
    let axis = &Axis {
        origin: Point3::new(
            clean(axis.origin.x),
            clean(axis.origin.y),
            clean(axis.origin.z),
        ),
        // A hair off the axis is enough to open the swept mesh.
        direction: Vector3::new(
            clean(axis.direction.x),
            clean(axis.direction.y),
            clean(axis.direction.z),
        )
        .normalize(),
    };
    let u = perpendicular(axis.direction);
    let world = |p: P| axis.origin + axis.direction * p[1] + u * p[0];
    let mut shells = Vec::new();
    // A ring inside another figure is a hole in it, or a closed void:
    // leave those to the kernel.
    for (n, (ring, open)) in loops.iter().enumerate() {
        if *open {
            continue;
        }
        let others: Vec<Side> = loops
            .iter()
            .enumerate()
            .filter(|(m, _)| *m != n)
            .flat_map(|(_, (c, open))| {
                let sides = if *open { c.len() - 1 } else { c.len() };
                (0..sides).map(|i| [c[i].at, c[(i + 1) % c.len()].at])
            })
            .collect();
        if inside(&others, ring[0].at) {
            return None;
        }
        let points: Vec<P> = ring.iter().map(|n| n.at).collect();
        let count = ring.len();
        // Counter-clockwise; turned round, a side is found from its other end.
        let segments: Vec<Segment> = (0..count)
            .map(|i| {
                let (from, side) = if area(&points) < 0.0 {
                    (count - 1 - i, (2 * count - 2 - i) % count)
                } else {
                    (i, i)
                };
                let to = if area(&points) < 0.0 {
                    (from + count - 1) % count
                } else {
                    (from + 1) % count
                };
                let (a, b) = (points[from], points[to]);
                match ring[side].centre {
                    None => Segment::Line { a, b },
                    Some(centre) => {
                        let angle = |p: P| (p[1] - centre[1]).atan2(p[0] - centre[0]);
                        let start = angle(a);
                        let sweep = (angle(b) - start + PI).rem_euclid(TAU) - PI;
                        let radius = sub(a, centre);
                        Segment::Arc {
                            center: centre,
                            radius: dot(radius, radius).sqrt(),
                            start,
                            sweep,
                        }
                    }
                }
            })
            .collect();
        let profile = Profile {
            origin: axis.origin.into(),
            x_axis: u.into(),
            y_axis: axis.direction.into(),
            outer: segments,
            holes: Vec::new(),
        };
        match profile.revolve([0.0, 0.0], [0.0, 1.0], 360.0) {
            Ok(Body {
                shape: Shape::Exact(solid),
                ..
            }) => shells.extend(solid.boundaries().iter().cloned()),
            Ok(_) => return None,
            Err(e) => return Some(Err(e)),
        }
    }
    for (chain, _) in loops.iter().filter(|l| l.1) {
        let vertices: Vec<Vertex> = chain.iter().map(|n| builder::vertex(world(n.at))).collect();
        let mut wire = Wire::new();
        for (i, pair) in vertices.windows(2).enumerate() {
            let edge = match chain[i].centre {
                None => builder::line(&pair[0], &pair[1]),
                Some(centre) => {
                    let through = world(halfway(chain[i].at, chain[i + 1].at, centre));
                    builder::try_circle_arc(&pair[0], &pair[1], through).ok()?
                }
            };
            wire.push_back(edge);
        }
        shells.push(builder::revolve_wire(
            &wire,
            axis.origin,
            axis.direction,
            builder::SweepAngle::Closed,
            4,
        ));
    }
    let body = match Body::checked(Solid::new(shells)) {
        Ok(body) => body,
        Err(e) => return Some(Err(e)),
    };
    // Later steps mesh the body: one that does not close is no result.
    let size = diagonal(&body, &body);
    body.facets(size * 1e-3).ok()?;
    Some(Ok(body))
}

/// The axis the body is turned about and the figure that sweeps it; `None`
/// when it is no body of revolution.
fn turned(body: &Body, size: f64) -> Option<(Axis, Vec<Side>)> {
    let Shape::Exact(solid) = &body.shape else {
        return None;
    };
    let tolerance = size * 1e-7;
    let axis = axis_of(solid, tolerance)?;
    let facets = body.facets(size * 1e-3).ok()?;
    let figure = sides(&facets, &axis, tolerance.max(1e-6))?;
    // The figure must account for the body's volume: a turned part of a
    // ring would give the same figure as the whole.
    let swept: f64 = figure
        .iter()
        .map(|&[p, q]| {
            // The disc each side covers, summed with the way it faces.
            let m = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            let d = sub(q, p);
            let length = dot(d, d).sqrt().max(1e-300);
            let step = tolerance * 8.0;
            let n = [-d[1] / length * step, d[0] / length * step];
            let out = if inside(&figure, [m[0] + n[0], m[1] + n[1]]) {
                -1.0
            } else {
                1.0
            };
            // Outward normal (r part) times the integral of r² along it.
            let normal_r = out * -d[1] / length;
            let integral = (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) / 3.0 * length;
            PI * normal_r * integral
        })
        .sum();
    let volume = facets.mass_properties().volume;
    ((swept - volume).abs() <= volume * 0.03).then_some((axis, figure))
}

fn diagonal(a: &Body, b: &Body) -> f64 {
    let (a_min, a_max) = a.bounding_box();
    let (b_min, b_max) = b.bounding_box();
    (0..3)
        .map(|i| (a_max[i].max(b_max[i]) - a_min[i].min(b_min[i])).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// `a` combined with `b` when both are turned about one axis. `None` when
/// they are not, so the kernel has to do it.
pub(crate) fn boolean(a: &Body, b: &Body, operation: Boolean) -> Option<Result<Body>> {
    let size = diagonal(a, b);
    let tolerance = size * 1e-7;
    let (axis, x) = turned(a, size)?;
    let (other, y) = turned(b, size)?;
    if !(axis.along(other.direction) && axis.holds(other.origin, tolerance)) {
        return None;
    }
    // The other body may run the same axis the other way or from elsewhere.
    let start = axis.of(other.origin)[1];
    let way = other.direction.dot(axis.direction).signum();
    let y: Vec<Side> = y
        .iter()
        .map(|side| side.map(|p| [p[0], start + way * p[1]]))
        .collect();
    let loops = combine(&x, &y, operation, tolerance.max(1e-6))?;
    if loops.is_empty() {
        return None;
    }
    revolved(&outlines(loops), &axis)
}

/// The rims of a turned body at `points` rounded or bevelled by `size`,
/// exactly. `None` when the body or an edge is not of that kind.
pub(crate) fn fillet(
    body: &Body,
    points: &[[f64; 3]],
    size: f64,
    profile: EdgeProfile,
    reach: f64,
) -> Option<Result<Body>> {
    if !(size.is_finite() && size > 0.0) || points.is_empty() {
        return None;
    }
    let scale = diagonal(body, body);
    let tolerance = (scale * 1e-7).max(1e-6);
    let (axis, figure) = turned(body, scale)?;
    let mut loops = outlines(combine(&figure, &[], Boolean::Union, tolerance)?);
    // The corners asked for.
    let mut chosen: Vec<(usize, usize)> = Vec::new();
    for p in points {
        let at = axis.of(Point3::new(p[0], p[1], p[2]));
        let (distance, corner) = loops
            .iter()
            .enumerate()
            .flat_map(|(l, (c, open))| {
                let inner = if *open { 1..c.len() - 1 } else { 0..c.len() };
                inner.map(move |i| {
                    let d = sub(c[i].at, at);
                    (dot(d, d).sqrt(), (l, i))
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        if distance > reach {
            return None;
        }
        if !chosen.contains(&corner) {
            chosen.push(corner);
        }
    }
    // From the last corner of each outline, so that earlier ones keep their
    // places.
    chosen.sort_unstable_by(|a, b| b.cmp(a));
    for &(l, i) in &chosen {
        let nodes = &mut loops[l].0;
        let count = nodes.len();
        let before = nodes[(i + count - 1) % count];
        let after = nodes[(i + 1) % count];
        let corner = nodes[i];
        // A side already rounded at its other end keeps its arc's end.
        let (a, b) = (sub(before.at, corner.at), sub(after.at, corner.at));
        let (la, lb) = (dot(a, a).sqrt(), dot(b, b).sqrt());
        if before.centre.is_some() || corner.centre.is_some() {
            return None;
        }
        let (u, w) = ([a[0] / la, a[1] / la], [b[0] / lb, b[1] / lb]);
        let angle = dot(u, w).clamp(-1.0, 1.0).acos();
        let per_setback = match profile {
            EdgeProfile::Round => (angle / 2.0).tan(),
            EdgeProfile::Chamfer => 1.0,
        };
        let back = size / per_setback;
        // Two corners of one side share it.
        let shared = |j: usize| chosen.contains(&(l, j));
        let room = |length: f64, j: usize| {
            // A neighbour already done has taken its part of the side.
            if shared(j) && j < i {
                length / 2.0
            } else {
                length
            }
        };
        let most = room(la, (i + count - 1) % count).min(room(lb, (i + 1) % count));
        if back > most + tolerance {
            return Some(Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!(
                    "a radius of {size} mm does not fit the faces beside the edge: at most {:.2} mm here",
                    most * per_setback
                ),
            )));
        }
        let first = [corner.at[0] + u[0] * back, corner.at[1] + u[1] * back];
        let second = [corner.at[0] + w[0] * back, corner.at[1] + w[1] * back];
        let centre = match profile {
            EdgeProfile::Chamfer => None,
            EdgeProfile::Round => {
                let middle = [u[0] + w[0], u[1] + w[1]];
                let length = dot(middle, middle).sqrt();
                let reach = size / (angle / 2.0).sin();
                Some([
                    corner.at[0] + middle[0] / length * reach,
                    corner.at[1] + middle[1] / length * reach,
                ])
            }
        };
        nodes.splice(
            i..=i,
            [
                Node { at: first, centre },
                Node {
                    at: second,
                    centre: None,
                },
            ],
        );
    }
    // A side used up from both ends leaves two points in one place.
    for (nodes, _) in &mut loops {
        let mut i = 0;
        while i + 1 < nodes.len() {
            let d = sub(nodes[i + 1].at, nodes[i].at);
            if nodes[i].centre.is_none() && dot(d, d).sqrt() <= tolerance {
                nodes.remove(i);
            } else {
                i += 1;
            }
        }
    }
    revolved(&loops, &axis)
}
