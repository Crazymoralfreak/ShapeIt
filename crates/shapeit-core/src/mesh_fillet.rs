//! Fillets and chamfers on a body seen as its mesh: for bodies a boolean
//! left faceted, and for edges the kernel cannot round. The cross-section
//! of the rounded corner is swept along the edge (straight or circular)
//! into a tool, which is cut off a convex edge or added into a concave one.

use monstertruck_modeling::*;

use crate::body::{Body, Boolean};
use crate::error::{CoreError, ErrorKind, Result};
use crate::fillet::EdgeProfile;
use crate::measure::{EdgeShape, Element, Measure, measure_mesh};
use crate::mesh::Mesh;

/// The widest piece of the arc of a rounding's cross-section, radians.
const ARC: f64 = 0.11;
/// The first piece beside a face is at most this wide, radians.
const FIRST: f64 = 0.03;
/// The fewest steps of a tool round a whole circle.
const ROUND: usize = 96;
/// How far off a chord a point may be and still lie on it, mm.
const STRAIGHT: f64 = 1e-3;
/// The share of a chosen chain that may be left sharp when its bits cannot
/// be rounded: earlier roundings leave such crumbs at the corners.
const CRUMBS: f64 = 0.05;

fn refuse(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn unsupported() -> CoreError {
    CoreError::new(
        ErrorKind::Unsupported,
        "only straight and circular edges between two faces can be rounded here",
    )
}

fn point(p: [f32; 3]) -> Point3 {
    Point3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

/// The distance from `p` to the segment `a b`.
fn off_segment(p: Point3, a: Point3, b: Point3) -> f64 {
    let d = b - a;
    let l = d.magnitude2();
    let t = if l > 0.0 {
        ((p - a).dot(d) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + d * t)
}

/// One side of an edge: a face's outward normal at it, the direction into
/// the face and how far the face reaches that way.
struct Side {
    normal: Vector3,
    into: Vector3,
    room: f64,
    face: usize,
}

enum Path {
    Straight {
        from: Point3,
        to: Point3,
    },
    /// An arc about `axis` through `centre`, from the direction `start`
    /// over `sweep` radians, in `steps` steps.
    Circle {
        centre: Point3,
        axis: Vector3,
        start: Vector3,
        sweep: f64,
        steps: usize,
    },
}

/// Where the arc of a rounding is cut into pieces, as shares of its `turn`.
///
/// Beside a face the arc is nearly flush with it, and so is that of another
/// rounding of the face. Where the two meet, a hair's difference between
/// their pieces moves the line far, to and fro. So the pieces end at depths
/// below the face that are the same for every radius, each twice the one
/// before: there the arcs truly are, and the line runs from one such depth
/// to the next. Wide pieces are halved, at depths that are again the same.
/// From both faces alike, up to the middle.
fn arc_stops(radius: f64, turn: f64) -> Vec<f64> {
    let angle = |depth: f64| (1.0 - depth / radius).clamp(-1.0, 1.0).acos();
    let mut half: Vec<f64> = Vec::new();
    let mut depth = 2f64.powf((radius * (1.0 - FIRST.cos())).log2().floor());
    let middle = turn / 2.0;
    'depths: while depth < radius * 2.0 {
        let wide = angle(depth * 2.0) - angle(depth);
        let parts = (wide / ARC).ceil().max(1.0);
        // A power of two, so the finer depths hold the coarser ones.
        let parts = 2f64.powf(parts.log2().ceil());
        let mut k = 0.0;
        while k < parts {
            let at = angle(depth * 2f64.powf(k / parts));
            if at > middle - ARC / 4.0 {
                break 'depths;
            }
            half.push(at);
            k += 1.0;
        }
        depth *= 2.0;
    }
    let last = half.last().copied().unwrap_or(0.0);
    let gap = turn - 2.0 * last;
    let parts = (gap / ARC).ceil().max(1.0) as usize;
    let mut out = half.clone();
    out.extend((1..parts).map(|i| last + gap * i as f64 / parts as f64));
    out.extend(half.iter().rev().map(|a| turn - a));
    out.iter().map(|a| a / turn).collect()
}

struct Edge {
    path: Path,
    /// A point of the true edge, where the cross-section is taken.
    at: Point3,
    sides: [Side; 2],
}

/// The two faces at the segment `a b` of an edge.
fn sides(mesh: &Mesh, a: Point3, b: Point3, tolerance: f64) -> Option<[Side; 2]> {
    let middle = a + (b - a) / 2.0;
    let along = (b - a).normalize();
    let mut found: Vec<Side> = Vec::new();
    for root in mesh.face_roots() {
        let members = mesh.face_members(root);
        let triangles: Vec<[Point3; 3]> = members
            .iter()
            .filter_map(|&m| mesh.faces.get(m))
            .flat_map(|&(s, e)| s..e)
            .filter_map(|t| {
                let c = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
                Some([0, 1, 2].map(|i| point(mesh.positions[c[i] as usize])))
            })
            .collect();
        for t in &triangles {
            let touches = (0..3).any(|i| off_segment(middle, t[i], t[(i + 1) % 3]) <= tolerance);
            if !touches {
                continue;
            }
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            if n.magnitude() < 1e-12 {
                continue;
            }
            let normal = n.normalize();
            let across = normal.cross(along);
            if across.magnitude() < 1e-6 {
                continue;
            }
            // Toward the corner of the triangle farthest off the edge.
            let far = t
                .iter()
                .map(|p| (*p - middle).dot(across.normalize()))
                .max_by(|x, y| x.abs().total_cmp(&y.abs()))?;
            let into = across.normalize() * far.signum();
            let room = triangles
                .iter()
                .flatten()
                .map(|p| (*p - middle).dot(into))
                .fold(0.0, f64::max);
            found.push(Side {
                normal,
                into,
                room,
                face: root,
            });
            break;
        }
    }
    let mut found = found.into_iter();
    let first = found.next()?;
    let second = found.find(|s| s.face != first.face)?;
    Some([first, second])
}

/// The pieces of a line once the points in the middle of a straight run
/// are left out.
fn corners(line: &[Point3]) -> usize {
    let mut pieces = 0;
    let mut from = line.first().copied();
    for pair in line.windows(2).skip(1) {
        let (here, next) = (pair[0], pair[1]);
        if from.is_some_and(|f| off_segment(here, f, next) > STRAIGHT) {
            pieces += 1;
            from = Some(here);
        }
    }
    pieces + 1
}

impl Edge {
    fn of(mesh: &Mesh, k: usize, tolerance: f64) -> Option<Edge> {
        let line: Vec<Point3> = mesh.edge_line(k).into_iter().map(point).collect();
        let (first, last) = (*line.first()?, *line.last()?);
        // The longest segment gives the steadiest directions.
        let (a, b) = line
            .windows(2)
            .map(|w| (w[0], w[1]))
            .max_by(|x, y| x.0.distance2(x.1).total_cmp(&y.0.distance2(y.1)))?;
        let sides = sides(mesh, a, b, tolerance)?;
        let middle = a + (b - a) / 2.0;
        let chord = last - first;
        let straight = chord.magnitude() > tolerance
            && line
                .iter()
                .all(|p| (*p - first).cross(chord.normalize()).magnitude() <= tolerance);
        if straight {
            return Some(Edge {
                path: Path::Straight {
                    from: first,
                    to: last,
                },
                at: middle,
                sides,
            });
        }
        let Some(Measure::Edge {
            shape:
                EdgeShape::Circle {
                    centre,
                    axis,
                    radius,
                    ..
                },
            ..
        }) = measure_mesh(mesh, Element::Edge(k))
        else {
            return None;
        };
        let centre = Point3::new(centre[0], centre[1], centre[2]);
        let mut axis = Vector3::new(axis[0], axis[1], axis[2]).normalize();
        let out = |p: Point3| {
            let d = p - centre;
            d - axis * d.dot(axis)
        };
        let start = out(first).normalize();
        // Turning the way the line runs.
        if start.cross(out(line[1])).dot(axis) < 0.0 {
            axis = -axis;
        }
        let out = |p: Point3| {
            let d = p - centre;
            d - axis * d.dot(axis)
        };
        let turned: f64 = line
            .windows(2)
            .map(|w| {
                let (u, v) = (out(w[0]), out(w[1]));
                u.cross(v).dot(axis).atan2(u.dot(v))
            })
            .sum();
        let closed = mesh.edge_closed(k) || turned > 6.0;
        // Booleans leave points along the chords of a circle; only the
        // body's own corners count, or each rounding would make a finer
        // tool than the one before it.
        let segments = corners(&line).min(2 * ROUND);
        let (sweep, steps) = if closed {
            // In step with the body's own corners, so no slivers come of
            // the boolean.
            let n = segments.max(3);
            (std::f64::consts::TAU, n * ROUND.div_ceil(n))
        } else {
            let steps = (turned / std::f64::consts::TAU * ROUND as f64).ceil();
            (turned, (steps as usize).max(segments))
        };
        let height = (middle - centre).dot(axis);
        let at = centre + axis * height + out(middle).normalize() * radius;
        Some(Edge {
            path: Path::Circle {
                centre,
                axis,
                start,
                sweep,
                steps,
            },
            at,
            sides,
        })
    }

    /// Whether material is cut off the edge; otherwise it fills a corner.
    fn convex(&self) -> bool {
        self.sides[0].normal.dot(self.sides[1].into) < 0.0
    }

    /// The angle between the two faces.
    fn angle(&self) -> f64 {
        self.sides[0]
            .into
            .dot(self.sides[1].into)
            .clamp(-1.0, 1.0)
            .acos()
    }

    /// The cross-section of what is taken off or added, round the edge.
    fn section(&self, size: f64, profile: EdgeProfile) -> Result<Vec<Point3>> {
        let theta = self.angle();
        if !(0.05..=std::f64::consts::PI - 0.02).contains(&theta) {
            return Err(refuse("the faces meet too smoothly to round this edge"));
        }
        let back = match profile {
            EdgeProfile::Chamfer => size,
            EdgeProfile::Round => size / (theta / 2.0).tan(),
        };
        let room = self.sides[0].room.min(self.sides[1].room);
        if back > room * (1.0 + 1e-3) {
            let most = match profile {
                EdgeProfile::Chamfer => room,
                EdgeProfile::Round => room * (theta / 2.0).tan(),
            };
            return Err(refuse(format!(
                "a radius of {size} mm does not fit the faces beside the edge: at most {most:.2} mm here"
            )));
        }
        let c = self.at;
        let [one, two] = &self.sides;
        let (a, b) = (c + one.into * back, c + two.into * back);
        // A little past the faces, so the tool meets them cleanly.
        let outward = if self.convex() { 1.0 } else { -1.0 };
        let margin = (back * 0.2).max(1e-2);
        let (n1, n2) = (one.normal * outward, two.normal * outward);
        let mut out = vec![a + n1 * margin, a];
        if profile == EdgeProfile::Round {
            let centre = c + (one.into + two.into).normalize() * (size / (theta / 2.0).sin());
            let (u, v) = (a - centre, b - centre);
            let turn = u.angle(v).0;
            for t in arc_stops(size, turn) {
                let w = (u * ((1.0 - t) * turn).sin() + v * (t * turn).sin()) / turn.sin();
                out.push(centre + w);
            }
        }
        let corner = c + (n1 + n2) * (margin / (1.0 + n1.dot(n2)));
        out.extend([b, b + n2 * margin, corner]);
        Ok(out)
    }

    /// The cross-section swept along the edge, as a closed mesh.
    fn tool(&self, size: f64, profile: EdgeProfile) -> Result<Body> {
        let section = self.section(size, profile)?;
        let n = section.len();
        let mut rings: Vec<Vec<Point3>> = Vec::new();
        let closed = match &self.path {
            Path::Straight { from, to } => {
                let along = (*to - *from).normalize();
                // Past the ends when cutting; a filled corner stops at them.
                let past = if self.convex() { size.max(0.1) } else { 0.0 };
                for end in [*from - along * past, *to + along * past] {
                    let shift = end - self.at;
                    let shift = along * shift.dot(along);
                    rings.push(section.iter().map(|p| *p + shift).collect());
                }
                false
            }
            Path::Circle {
                centre,
                axis,
                start,
                sweep,
                steps,
            } => {
                let d = self.at - *centre;
                let out = (d - *axis * d.dot(*axis)).normalize();
                let flat: Vec<(f64, f64)> = section
                    .iter()
                    .map(|p| ((*p - *centre).dot(out), (*p - *centre).dot(*axis)))
                    .collect();
                if flat.iter().any(|p| p.0 <= 1e-6) {
                    return Err(refuse(format!(
                        "a radius of {size} mm is too large for a circle this small"
                    )));
                }
                let closed = *sweep >= std::f64::consts::TAU - 1e-9;
                let across = axis.cross(*start);
                let count = if closed { *steps } else { steps + 1 };
                let past = if closed || !self.convex() { 0.0 } else { 0.02 };
                for i in 0..count {
                    let a = -past + (sweep + 2.0 * past) * i as f64 / *steps as f64;
                    let way = *start * a.cos() + across * a.sin();
                    rings.push(
                        flat.iter()
                            .map(|p| *centre + way * p.0 + *axis * p.1)
                            .collect(),
                    );
                }
                closed
            }
        };
        let points: Vec<[f64; 3]> = rings.iter().flatten().map(|p| [p.x, p.y, p.z]).collect();
        let mut triangles: Vec<([usize; 3], u32)> = Vec::new();
        let spans = if closed { rings.len() } else { rings.len() - 1 };
        for r in 0..spans {
            let s = (r + 1) % rings.len();
            for i in 0..n {
                let j = (i + 1) % n;
                // The pieces of an arc are one face.
                let face = if profile == EdgeProfile::Round && (1..=n - 4).contains(&i) {
                    1
                } else {
                    i as u32
                };
                triangles.push(([r * n + i, r * n + j, s * n + j], face));
                triangles.push(([r * n + i, s * n + j, s * n + i], face));
            }
        }
        if !closed {
            let t = self.sides[0].into;
            let across = self.sides[1].into - t * self.sides[1].into.dot(t);
            let across = across.normalize();
            let flat: Vec<[f64; 2]> = section
                .iter()
                .map(|p| [(*p - self.at).dot(t), (*p - self.at).dot(across)])
                .collect();
            let caps = ears(&flat).ok_or_else(unsupported)?;
            let last = (rings.len() - 1) * n;
            // The sides run `i -> j` in the first ring, so its cap runs the
            // other way round, and the last ring's the same way.
            let area: f64 = (0..n)
                .map(|i| {
                    let (p, q) = (flat[i], flat[(i + 1) % n]);
                    p[0] * q[1] - q[0] * p[1]
                })
                .sum();
            for c in caps {
                let c = if area > 0.0 { c } else { [c[0], c[2], c[1]] };
                triangles.push(([c[0], c[2], c[1]], n as u32));
                triangles.push(([last + c[0], last + c[1], last + c[2]], n as u32 + 1));
            }
        }
        let volume: f64 = triangles
            .iter()
            .map(|(t, _)| {
                let [a, b, c] = t.map(|i| Vector3::new(points[i][0], points[i][1], points[i][2]));
                a.dot(b.cross(c)) / 6.0
            })
            .sum();
        if volume < 0.0 {
            for (t, _) in &mut triangles {
                t.swap(1, 2);
            }
        }
        Body::from_triangles(&points, &triangles)
    }
}

/// Triangles of a simple polygon, counter-clockwise, by cutting ears.
fn ears(p: &[[f64; 2]]) -> Option<Vec<[usize; 3]>> {
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let n = p.len();
    let area: f64 = (0..n)
        .map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1])
        .sum();
    let mut left: Vec<usize> = (0..n).collect();
    if area < 0.0 {
        left.reverse();
    }
    let mut out = Vec::new();
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&i| {
            let [a, b, c] = [left[(i + m - 1) % m], left[i], left[(i + 1) % m]];
            turn(p[a], p[b], p[c]) > 0.0
                && !left.iter().any(|&q| {
                    q != a
                        && q != b
                        && q != c
                        && turn(p[a], p[b], p[q]) >= 0.0
                        && turn(p[b], p[c], p[q]) >= 0.0
                        && turn(p[c], p[a], p[q]) >= 0.0
                })
        })?;
        out.push([left[(ear + m - 1) % m], left[ear], left[(ear + 1) % m]]);
        left.remove(ear);
    }
    out.push([left[0], left[1], left[2]]);
    Some(out)
}

impl Body {
    /// [`Body::fillet`] on the body's mesh.
    pub(crate) fn mesh_fillet(
        &self,
        points: &[[f64; 3]],
        radius: f64,
        profile: EdgeProfile,
        reach: f64,
    ) -> Result<Body> {
        if !(radius.is_finite() && radius > 0.0) {
            return Err(refuse("the radius must be a positive number"));
        }
        if points.is_empty() {
            return Err(refuse("no edges chosen"));
        }
        let size = self.size();
        let mesh = self.mesh((size * 4e-4).max(2e-3));
        let tolerance = size * 2e-4 + 1e-3;
        let mut chosen: Vec<usize> = Vec::new();
        for p in points {
            let q = Point3::new(p[0], p[1], p[2]);
            let nearest = mesh
                .edge_roots()
                .map(|k| {
                    let line = mesh.edge_line(k);
                    let d = line
                        .windows(2)
                        .map(|w| off_segment(q, point(w[0]), point(w[1])))
                        .fold(f64::INFINITY, f64::min);
                    (d, k)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                // The mesh's chords lie a little off a true circle.
                Some((d, k)) if d <= reach + size * 2e-3 => {
                    if !chosen.contains(&k) {
                        chosen.push(k);
                    }
                }
                _ => {
                    return Err(refuse(format!(
                        "no edge near ({:.3}, {:.3}, {:.3})",
                        p[0], p[1], p[2]
                    )));
                }
            }
        }
        let length = |k: usize| {
            mesh.edge_line(k)
                .windows(2)
                .map(|w| point(w[0]).distance(point(w[1])))
                .sum::<f64>()
        };
        let mut spare = CRUMBS * chosen.iter().map(|&k| length(k)).sum::<f64>();
        let mut left = |k: usize, error: CoreError| {
            spare -= length(k);
            if spare < 0.0 { Err(error) } else { Ok(()) }
        };
        // All tools are built on the body as it was, then applied.
        let mut tools = Vec::new();
        for &k in &chosen {
            let tool = Edge::of(&mesh, k, tolerance)
                .ok_or_else(unsupported)
                .and_then(|edge| Ok((edge.convex(), edge.tool(radius, profile)?)));
            match tool {
                Ok((convex, tool)) => tools.push((k, convex, tool)),
                Err(e) => left(k, e)?,
            }
        }
        // On a mesh every boolean goes over the whole body, so tools that
        // are apart from each other are applied together.
        let groups = if self.is_exact() {
            (0..tools.len()).map(|i| vec![i]).collect()
        } else {
            apart(
                &tools
                    .iter()
                    .map(|(_, convex, tool)| (*convex, tool.bounding_box()))
                    .collect::<Vec<_>>(),
            )
        };
        let operation = |i: usize| {
            if tools[i].1 {
                Boolean::Difference
            } else {
                Boolean::Union
            }
        };
        let mut body = self.clone();
        for group in groups {
            if let [first, _, ..] = group[..] {
                let many: Vec<&Body> = group.iter().map(|&i| &tools[i].2).collect();
                let done = Body::together(&many, &body)
                    .and_then(|tool| body.boolean(operation(first), &tool));
                if let Ok(done) = done {
                    body = done;
                    continue;
                }
            }
            // One at a time: to find which of them will not go.
            for i in group {
                match body.boolean(operation(i), &tools[i].2) {
                    Ok(done) => body = done,
                    Err(e) => left(tools[i].0, e)?,
                }
            }
        }
        Ok(body)
    }
}

/// The least and the greatest corner of a box.
type Bounds = ([f64; 3], [f64; 3]);

/// The tools, each with whether it cuts and its box, in groups that can be
/// applied at once: alike, and clear of each other. A tool that meets one of
/// another group stays after it.
fn apart(tools: &[(bool, Bounds)]) -> Vec<Vec<usize>> {
    let meet = |a: &Bounds, b: &Bounds| (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k]);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, (cuts, bounds)) in tools.iter().enumerate() {
        let mut home = None;
        for (g, group) in groups.iter().enumerate().rev() {
            if group.iter().any(|&other| meet(bounds, &tools[other].1)) {
                break;
            }
            if tools[group[0]].0 == *cuts {
                home = Some(g);
            }
        }
        match home {
            Some(g) => groups[g].push(i),
            None => groups.push(vec![i]),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A 10 × 20 × 30 box as a faceted body.
    fn brick() -> Body {
        brick_at([0.0; 3], [10.0, 20.0, 30.0])
    }

    fn brick_at(min: [f64; 3], max: [f64; 3]) -> Body {
        let points: Vec<[f64; 3]> = (0..8)
            .map(|i| [0, 1, 2].map(|k| if i & (1 << k) == 0 { min[k] } else { max[k] }))
            .collect();
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let triangles: Vec<([usize; 3], u32)> = quads
            .iter()
            .enumerate()
            .flat_map(|(f, q)| {
                [
                    ([q[0], q[1], q[2]], f as u32),
                    ([q[0], q[2], q[3]], f as u32),
                ]
            })
            .collect();
        Body::from_triangles(&points, &triangles).unwrap()
    }

    #[test]
    fn a_straight_edge_of_a_faceted_body_is_bevelled_and_rounded() {
        let body = brick();
        let edge = [[0.0, 0.0, 15.0]];
        let bevelled = body.fillet(&edge, 3.0, EdgeProfile::Chamfer, 0.5).unwrap();
        let taken = 6000.0 - bevelled.mass_properties(0.01).volume;
        assert!((taken - 4.5 * 30.0).abs() < 0.5, "{taken}");
        let rounded = body.fillet(&edge, 3.0, EdgeProfile::Round, 0.5).unwrap();
        let taken = 6000.0 - rounded.mass_properties(0.01).volume;
        let expected = 9.0 * (1.0 - std::f64::consts::FRAC_PI_4) * 30.0;
        assert!((taken - expected).abs() < 1.0, "{taken} of {expected}");
    }

    #[test]
    fn a_crumb_of_a_chain_is_left_sharp_and_alone_it_is_refused() {
        // A speck of a cube on top: no rounding of 3 mm fits its edges.
        let speck = brick_at([5.0, 5.0, 30.0], [5.2, 5.2, 30.2]);
        let body = brick().boolean(Boolean::Union, &speck).unwrap();
        let chain = [[0.0, 0.0, 15.0], [5.1, 5.0, 30.2]];
        assert!(
            body.fillet(&chain[1..], 3.0, EdgeProfile::Round, 0.05)
                .is_err()
        );
        let done = body.fillet(&chain, 3.0, EdgeProfile::Round, 0.05).unwrap();
        let taken = body.mass_properties(0.01).volume - done.mass_properties(0.01).volume;
        assert!(taken > 50.0, "{taken}");
    }

    #[test]
    fn points_along_a_straight_run_are_not_corners() {
        let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
        let line = [
            p(0.0, 0.0),
            p(1.0, 0.0),
            p(2.0, 0.0),
            p(3.0, 0.0),
            p(3.0, 2.0),
            p(3.0, 3.0),
        ];
        assert_eq!(corners(&line), 2);
        assert_eq!(corners(&line[..2]), 1);
    }

    #[test]
    fn two_edges_at_a_corner_are_both_bevelled() {
        let body = brick();
        let edges = [[0.0, 0.0, 15.0], [0.0, 10.0, 30.0]];
        let done = body.fillet(&edges, 2.0, EdgeProfile::Chamfer, 0.5).unwrap();
        let taken = 6000.0 - done.mass_properties(0.01).volume;
        assert!(taken > 90.0 && taken < 100.0, "{taken}");
    }

    #[test]
    fn tools_apart_go_together_and_those_that_meet_keep_their_order() {
        let at = |x: f64| ([x, 0.0, 0.0], [x + 1.0, 1.0, 1.0]);
        // Two cuts apart, a filling apart from them, a cut into the first.
        let tools = [
            (true, at(0.0)),
            (true, at(5.0)),
            (false, at(10.0)),
            (true, at(0.5)),
            (true, at(20.0)),
        ];
        assert_eq!(apart(&tools), vec![vec![0, 1, 4], vec![2], vec![3]]);
    }

    #[test]
    fn many_edges_rounded_at_once_lose_what_each_would() {
        let points: Vec<[f64; 3]> = [[0.0, 0.0], [10.0, 0.0], [0.0, 20.0], [10.0, 20.0]]
            .iter()
            .map(|p| [p[0], p[1], 15.0])
            .collect();
        let rounded = brick()
            .mesh_fillet(&points, 2.0, EdgeProfile::Round, 0.5)
            .unwrap();
        let lost = 4.0 * (4.0 - std::f64::consts::PI) * 30.0;
        let volume = rounded.mass_properties(0.01).volume;
        assert!((6000.0 - volume - lost).abs() < 2.0, "{volume}");
    }

    /// A plate whose outline has a corner of 115 degrees, as a mesh.
    fn slanted_plate() -> Body {
        let slope = 115f64.to_radians();
        let far = [40.0 + 40.0 * -slope.cos(), 0.0];
        let low = [-40.0 * slope.sin(); 2];
        let outline = [[-20.0, 0.0], [40.0, 0.0], [far[0], low[0]], [-20.0, low[1]]];
        let mut points = Vec::new();
        for z in [-16.0, 0.0] {
            points.extend(outline.map(|p| [p[0], p[1], z]));
        }
        let mut t = vec![
            ([0, 1, 2], 0),
            ([0, 2, 3], 0),
            ([4, 6, 5], 1),
            ([4, 7, 6], 1),
        ];
        for i in 0..4 {
            let j = (i + 1) % 4;
            t.push(([i, i + 4, j + 4], 2 + i as u32));
            t.push(([i, j + 4, j], 2 + i as u32));
        }
        Body::from_triangles(&points, &t).unwrap()
    }

    /// The most a point of the lines between the roundings is pushed out to
    /// the side the line does not bend to, mm.
    fn jag(body: &Body) -> f64 {
        let mesh = body.mesh(1e-3);
        let mut worst: f64 = 0.0;
        for k in mesh.edge_roots() {
            let mut line: Vec<Point3> = mesh.edge_line(k).iter().map(|p| point(*p)).collect();
            line.dedup_by(|a, b| a.distance(*b) < 1e-5);
            let near = |p: &Point3| p.z > -3.5 && p.x > 30.0 && p.x < 45.0 && p.y > -8.0;
            if line.len() < 3 || !line.iter().all(near) {
                continue;
            }
            let bends: Vec<Vector3> = line
                .windows(3)
                .map(|w| {
                    let along = (w[2] - w[0]).normalize();
                    let d = w[1] - w[0];
                    d - along * d.dot(along)
                })
                .collect();
            let whole = bends.iter().fold(Vector3::zero(), |a, b| a + b);
            for b in &bends {
                if b.dot(whole) < 0.0 {
                    worst = worst.max(b.magnitude());
                }
            }
        }
        worst
    }

    #[test]
    fn roundings_that_meet_at_a_corner_meet_in_a_smooth_line() {
        for (one, two) in [
            (2.0, 3.0),
            (3.0, 3.0),
            (3.0, 2.0),
            (1.5, 3.5),
            (6.0, 4.0),
            (3.0, 5.0),
            (1.0, 5.0),
            (0.8, 3.0),
        ] {
            let body = slanted_plate()
                .mesh_fillet(&[[10.0, 0.0, 0.0]], one, EdgeProfile::Round, 0.5)
                .unwrap()
                .mesh_fillet(&[[48.45, -18.13, 0.0]], two, EdgeProfile::Round, 0.5)
                .unwrap();
            let jag = jag(&body);
            assert!(jag < 0.003 * f64::max(one, two), "{one} and {two}: {jag}");
        }
    }
}
