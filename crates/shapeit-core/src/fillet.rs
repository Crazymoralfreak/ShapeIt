//! Fillets and chamfers on edges of an exact body. Edges are named by a
//! point on or near each, so a step keeps its edges when the history
//! before it changes how edges are numbered.

use std::panic::{AssertUnwindSafe, catch_unwind};

use monstertruck_meshing::prelude::*;
use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::profile::{Extent, Profile, Segment};

/// How an edge is rounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeProfile {
    /// A circular arc.
    Round,
    /// A flat bevel.
    Chamfer,
}

/// Samples along each edge used to find the edge nearest a point.
const SAMPLES: usize = 48;

/// The distance from `p` to the nearest point of `edge`'s curve.
fn distance_to(edge: &Edge, p: Point3) -> f64 {
    let curve = edge.curve();
    let (t0, t1) = curve.range_tuple();
    (0..=SAMPLES)
        .map(|i| {
            let t = t0 + (t1 - t0) * i as f64 / SAMPLES as f64;
            curve.subs(t).distance(p)
        })
        .fold(f64::INFINITY, f64::min)
}

impl Body {
    /// Rounds or bevels the edges nearest `points` with `radius` (for a
    /// chamfer, the setback along each face). Each point must be within
    /// `reach` millimetres of an edge.
    pub fn fillet(
        &self,
        points: &[[f64; 3]],
        radius: f64,
        profile: EdgeProfile,
        reach: f64,
    ) -> Result<Body> {
        // The rims of a turned body are worked in its half-plane: exact, and
        // the whole rim however the kernel split it.
        if let Some(done) = crate::coaxial::fillet(self, points, radius, profile, reach)
            && !matches!(&done, Err(e) if e.kind != ErrorKind::InvalidInput)
        {
            return done;
        }
        // Some shapes make the kernel give up in the middle of its own
        // work; that is a refusal like any other.
        let exact = catch_unwind(AssertUnwindSafe(|| {
            self.rounded(points, radius, profile, reach)
        }))
        .unwrap_or_else(|_| {
            Err(CoreError::new(
                ErrorKind::InvalidResult,
                "these edges cannot be rounded with this size",
            ))
        });
        // What the kernel cannot round (a faceted body, a concave edge) is
        // rounded on the mesh. A size that does not fit stays refused.
        match exact {
            Err(e) if e.kind != ErrorKind::InvalidInput => self
                .mesh_fillet(points, radius, profile, reach)
                .map_err(|mesh| {
                    // A body that is a mesh has nothing exact to say.
                    if mesh.kind == ErrorKind::InvalidInput
                        || matches!(self.shape, Shape::Faceted(_))
                    {
                        mesh
                    } else {
                        e
                    }
                }),
            other => other,
        }
    }

    fn rounded(
        &self,
        points: &[[f64; 3]],
        radius: f64,
        profile: EdgeProfile,
        reach: f64,
    ) -> Result<Body> {
        let Shape::Exact(solid) = &self.shape else {
            return Err(CoreError::new(
                ErrorKind::Unsupported,
                "a mesh body has no exact edges to round",
            ));
        };
        if !(radius.is_finite() && radius > 0.0) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the radius must be a positive number",
            ));
        }
        if points.is_empty() {
            return Err(CoreError::new(ErrorKind::InvalidInput, "no edges chosen"));
        }
        let [shell] = solid.boundaries().as_slice() else {
            return Err(CoreError::new(
                ErrorKind::Unsupported,
                "rounding works on bodies with one outer surface",
            ));
        };
        let mut seen = std::collections::HashSet::new();
        let edges: Vec<Edge> = shell.edge_iter().filter(|e| seen.insert(e.id())).collect();
        let mut chosen: Vec<Edge> = Vec::new();
        for p in points {
            let p = Point3::new(p[0], p[1], p[2]);
            let nearest = edges
                .iter()
                .map(|e| (distance_to(e, p), e))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((d, e)) if d <= reach => {
                    if !chosen.iter().any(|c| c.id() == e.id()) {
                        chosen.push(e.clone());
                    }
                }
                _ => {
                    return Err(CoreError::new(
                        ErrorKind::InvalidInput,
                        format!("no edge near ({:.3}, {:.3}, {:.3})", p.x, p.y, p.z),
                    ));
                }
            }
        }
        // A circle the kernel keeps as several arcs is one edge to the user,
        // and the kernel would round the one arc only.
        let split = chosen.iter().any(|c| {
            crate::measure::circle(&c.curve()).is_some_and(|(centre, _, r)| {
                edges.iter().any(|e| {
                    e.id() != c.id()
                        && crate::measure::circle(&e.curve()).is_some_and(|(other, _, q)| {
                            other.distance(centre) < r * 1e-6 && (q - r).abs() < r * 1e-6
                        })
                })
            })
        });
        if split {
            return Err(CoreError::new(
                ErrorKind::Unsupported,
                "the kernel keeps this circle in parts",
            ));
        }
        let size = self.size();
        let tolerance = (size * 1e-4).max(1e-4);
        // Centres of each face's triangles, in the shell's face order.
        let meshed: Vec<Vec<Point3>> = solid
            .robust_triangulation(size * 2e-3)
            .face_iter()
            .map(|face| {
                face.surface()
                    .map(|polygon| {
                        let p = polygon.positions();
                        polygon
                            .faces()
                            .triangle_iter()
                            .map(|t| {
                                let (a, b, c) = (p[t[0].pos], p[t[1].pos], p[t[2].pos]);
                                Point3::from_vec((a.to_vec() + b.to_vec() + c.to_vec()) / 3.0)
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();
        let frames: Option<Vec<EdgeFrame>> = chosen
            .iter()
            .map(|e| EdgeFrame::of(shell, &meshed, e))
            .collect();
        // A rounding wider than the faces beside the edge is no rounding:
        // the kernel and the cut both make something of it without a word.
        if let Some(frames) = &frames
            && let Some(limit) = largest(frames, profile)
            && radius > limit * (1.0 + 1e-6)
        {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!(
                    "a radius of {radius} mm does not fit the faces beside the edge: at most {limit:.2} mm here"
                ),
            ));
        }
        let before = self.mass_properties(tolerance).volume;
        let expected: Option<f64> = frames
            .as_ref()
            .map(|f| f.iter().map(|f| f.removed(radius, profile)).sum());
        let length: f64 = chosen.iter().map(edge_length).sum();
        // What the kernel gives is kept only if it took away about the
        // material the formula says: its fillet sometimes skips an edge or
        // returns a wrong surface without an error.
        let kernel = self.kernel_fillet(shell, &chosen, radius, profile);
        if let Ok(body) = &kernel {
            let removed = before - body.mass_properties(tolerance).volume;
            let plausible = match expected {
                Some(e) => (removed - e).abs() <= 0.2 * e + tolerance * size * size,
                None => removed > 0.0 && removed <= 2.0 * radius * radius * length,
            };
            if plausible {
                return kernel;
            }
        }
        // Otherwise: cut a sweep of the rounded corner's cross-section along
        // each edge.
        let Some(frames) = frames else {
            return Err(kernel.err().unwrap_or_else(|| {
                CoreError::new(
                    ErrorKind::Unsupported,
                    "this edge cannot be rounded: only convex straight and circular edges between faces are",
                )
            }));
        };
        let mut body = self.clone();
        for frame in &frames {
            let cutter = frame.cutter(radius, profile, size)?;
            body = body.boolean(Boolean::Difference, &cutter)?;
        }
        // A radius too large for the faces beside the edge cuts nothing:
        // say so rather than keep a body unchanged.
        let removed = before - body.mass_properties(tolerance).volume;
        if removed <= tolerance * size * size {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("a radius of {radius} mm does not fit the faces beside the edge"),
            ));
        }
        Ok(body)
    }

    fn kernel_fillet(
        &self,
        shell: &Shell,
        chosen: &[Edge],
        radius: f64,
        profile: EdgeProfile,
    ) -> Result<Body> {
        let options = FilletOptions {
            radius: RadiusSpec::Constant(radius),
            profile: match profile {
                EdgeProfile::Round => FilletProfile::Round,
                EdgeProfile::Chamfer => FilletProfile::Chamfer,
            },
            ..Default::default()
        };
        let mut result = shell.clone();
        fillet_edges(&mut result, chosen, Some(&options))
            .map_err(|e| CoreError::new(ErrorKind::Unsupported, format!("fillet: {e}")))?;
        let solid = Solid::try_new(vec![result])
            .map_err(|e| CoreError::new(ErrorKind::InvalidResult, format!("fillet: {e}")))?;
        Body::checked(solid)
    }
}

/// The largest radius (or bevel) that stays on the faces beside the chosen
/// edges; two edges rounded from both sides of a face share its width.
fn largest(frames: &[EdgeFrame], profile: EdgeProfile) -> Option<f64> {
    let mut limit: Option<f64> = None;
    for frame in frames {
        let theta = frame.angle();
        let per_setback = match profile {
            EdgeProfile::Round => (theta / 2.0).tan(),
            EdgeProfile::Chamfer => 1.0,
        };
        for side in 0..2 {
            let shared = frames.iter().any(|other| {
                other.edge != frame.edge
                    && other.faces.contains(&frame.faces[side])
                    && (other.middle - frame.middle).dot(frame.inward[side])
                        >= frame.room[side] * 0.999
            });
            let room = frame.room[side] / if shared { 2.0 } else { 1.0 };
            let here = room * per_setback;
            limit = Some(limit.map_or(here, |l| l.min(here)));
        }
    }
    limit
}

/// The length of an edge, by samples.
fn edge_length(edge: &Edge) -> f64 {
    let curve = edge.curve();
    let (t0, t1) = curve.range_tuple();
    let points: Vec<Point3> = (0..=SAMPLES)
        .map(|i| curve.subs(t0 + (t1 - t0) * i as f64 / SAMPLES as f64))
        .collect();
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// What an edge looks like at its middle: where it is, which way it runs,
/// the two faces' outward normals and the directions into each face.
struct EdgeFrame {
    middle: Point3,
    direction: Vector3,
    normals: [Vector3; 2],
    inward: [Vector3; 2],
    length: f64,
    /// How far each face reaches from the edge.
    room: [f64; 2],
    /// Which edge of the shell, and which faces lie on it.
    edge: monstertruck_topology::EdgeId<Curve>,
    faces: [usize; 2],
    /// For a circular edge: its centre and axis.
    circle: Option<(Point3, Vector3)>,
}

fn normal_at(face: &Face, p: Point3) -> Option<Vector3> {
    let surface = face.oriented_surface();
    let (u, v) = surface.search_parameter(p, None, 100)?;
    let n = surface.normal(u, v);
    (n.magnitude() > 1e-9).then(|| n.normalize())
}

impl EdgeFrame {
    /// The frame of a convex straight or circular edge between two faces;
    /// `None` for anything else.
    fn of(shell: &Shell, meshed: &[Vec<Point3>], edge: &Edge) -> Option<EdgeFrame> {
        let curve = edge.curve();
        let (t0, t1) = curve.range_tuple();
        let mid = 0.5 * (t0 + t1);
        let middle = curve.subs(mid);
        let direction = curve.der(mid);
        if direction.magnitude() < 1e-12 {
            return None;
        }
        let direction = direction.normalize();
        let mut sides = Vec::new();
        let mut reaches = Vec::new();
        for (index, (face, centroids)) in shell.face_iter().zip(meshed).enumerate() {
            let touches = face
                .boundaries()
                .iter()
                .any(|w| w.edge_iter().any(|e| e.id() == edge.id()));
            if !touches {
                continue;
            }
            let n = normal_at(face, middle)?;
            let across = n.cross(direction);
            if across.magnitude() < 1e-9 {
                return None;
            }
            let across = across.normalize();
            // Which way the face lies: toward its triangle nearest the
            // edge's middle, whose centre is inside the face.
            let nearest = centroids
                .iter()
                .min_by(|a, b| a.distance2(middle).total_cmp(&b.distance2(middle)))?;
            let side = (*nearest - middle).dot(across);
            if side.abs() < 1e-12 {
                return None;
            }
            let inward = across * side.signum();
            let mut far = 0.0_f64;
            for other in face.boundaries().iter().flat_map(|w| w.edge_iter()) {
                let curve = other.curve();
                let (a, b) = curve.range_tuple();
                for i in 0..=SAMPLES {
                    let p = curve.subs(a + (b - a) * i as f64 / SAMPLES as f64);
                    far = far.max((p - middle).dot(inward));
                }
            }
            sides.push((n, inward));
            reaches.push((far, index));
        }
        let [(n0, t0v), (n1, t1v)] = sides.as_slice() else {
            return None;
        };
        // Convex: each face lies behind the other's outward normal.
        if t0v.dot(*n1) > -1e-6 || t1v.dot(*n0) > -1e-6 {
            return None;
        }
        let [(far0, face0), (far1, face1)] = reaches.as_slice() else {
            return None;
        };
        let mut room = [*far0, *far1];
        let length = edge_length(edge);
        let circle = if is_straight(&curve, t0, t1) {
            None
        } else {
            Some(circle_of(&curve, t0, t1)?)
        };
        // On the cap of a round edge the rounding stops at the centre.
        if let Some((centre, axis)) = circle {
            let inwards = [*t0v, *t1v];
            for (room, inward) in room.iter_mut().zip(inwards) {
                if inward.dot(axis).abs() < 1e-3 && inward.dot(centre - middle) > 0.0 {
                    *room = room.min((centre - middle).magnitude());
                }
            }
        }
        Some(EdgeFrame {
            room,
            edge: edge.id(),
            faces: [*face0, *face1],
            middle,
            direction,
            normals: [*n0, *n1],
            inward: [*t0v, *t1v],
            length,
            circle,
        })
    }

    /// The angle inside the body between the two faces, in radians.
    fn angle(&self) -> f64 {
        self.inward[0].dot(self.inward[1]).clamp(-1.0, 1.0).acos()
    }

    /// The material a fillet or chamfer of `radius` takes away, by the
    /// cross-section's area times the edge's length.
    fn removed(&self, radius: f64, profile: EdgeProfile) -> f64 {
        let theta = self.angle();
        let area = match profile {
            EdgeProfile::Round => {
                radius * radius * (1.0 / (theta / 2.0).tan() - (std::f64::consts::PI - theta) / 2.0)
            }
            EdgeProfile::Chamfer => 0.5 * radius * radius * theta.sin(),
        };
        area * self.length
    }

    /// A body to subtract: the corner's cross-section, a little proud of
    /// both faces, swept along the edge.
    fn cutter(&self, radius: f64, profile: EdgeProfile, size: f64) -> Result<Body> {
        let x = self.inward[0];
        let y = self.direction.cross(x);
        let flat = |v: Vector3| [v.dot(x), v.dot(y)];
        let theta = self.angle();
        let (t0, t1) = ([1.0, 0.0], flat(self.inward[1]));
        let (n0, n1) = (flat(self.normals[0]), flat(self.normals[1]));
        let setback = match profile {
            EdgeProfile::Round => radius / (theta / 2.0).tan(),
            EdgeProfile::Chamfer => radius,
        };
        let c0 = [t0[0] * setback, t0[1] * setback];
        let c1 = [t1[0] * setback, t1[1] * setback];
        let proud = (radius * 0.05).max(size * 1e-4).max(0.01);
        let p0 = [c0[0] + n0[0] * proud, c0[1] + n0[1] * proud];
        let p1 = [c1[0] + n1[0] * proud, c1[1] + n1[1] * proud];
        let k = proud / (1.0 + n0[0] * n1[0] + n0[1] * n1[1]).max(0.1);
        let corner = [(n0[0] + n1[0]) * k, (n0[1] + n1[1]) * k];
        let across = match profile {
            EdgeProfile::Chamfer => Segment::Line { a: c0, b: c1 },
            EdgeProfile::Round => {
                let bis = [t0[0] + t1[0], t0[1] + t1[1]];
                let m = bis[0].hypot(bis[1]);
                let reach = radius / (theta / 2.0).sin();
                let o = [bis[0] / m * reach, bis[1] / m * reach];
                let start = (c0[1] - o[1]).atan2(c0[0] - o[0]);
                let end = (c1[1] - o[1]).atan2(c1[0] - o[0]);
                let mut sweep = end - start;
                while sweep > std::f64::consts::PI {
                    sweep -= std::f64::consts::TAU;
                }
                while sweep <= -std::f64::consts::PI {
                    sweep += std::f64::consts::TAU;
                }
                Segment::Arc {
                    center: o,
                    radius,
                    start,
                    sweep,
                }
            }
        };
        let outer = vec![
            across,
            Segment::Line { a: c1, b: p1 },
            Segment::Line { a: p1, b: corner },
            Segment::Line { a: corner, b: p0 },
            Segment::Line { a: p0, b: c0 },
        ];
        let point = |p: Point3| [p.x, p.y, p.z];
        let vector = |v: Vector3| [v.x, v.y, v.z];
        match self.circle {
            None => {
                let hair = proud;
                let origin = self.middle - self.direction * (self.length / 2.0 + hair);
                Profile {
                    origin: point(origin),
                    x_axis: vector(x),
                    y_axis: vector(y),
                    outer,
                    holes: Vec::new(),
                }
                .extrude(Extent::Distance {
                    distance: self.length + 2.0 * hair,
                })
            }
            Some((centre, axis)) => Profile {
                origin: point(self.middle),
                x_axis: vector(x),
                y_axis: vector(y),
                outer,
                holes: Vec::new(),
            }
            .revolve(flat(centre - self.middle), flat(axis), 360.0),
        }
    }
}

/// Whether a curve runs straight between its ends, whatever its type: the
/// kernel's fillet hands back trimmed lines as splines.
fn is_straight(curve: &Curve, t0: f64, t1: f64) -> bool {
    let (a, b) = (curve.subs(t0), curve.subs(t1));
    let ab = b - a;
    let length = ab.magnitude();
    if length < 1e-12 {
        return false;
    }
    let dir = ab / length;
    (1..12).all(|i| {
        let p = curve.subs(t0 + (t1 - t0) * i as f64 / 12.0) - a;
        (p - dir * p.dot(dir)).magnitude() <= length * 1e-6
    })
}

/// The centre and axis of a curve that is a circle or an arc of one.
fn circle_of(curve: &Curve, t0: f64, t1: f64) -> Option<(Point3, Vector3)> {
    let at = |f: f64| curve.subs(t0 + (t1 - t0) * f);
    let (a, b, c) = (at(0.0), at(0.37), at(0.71));
    let (ab, ac) = (b - a, c - a);
    let normal = ab.cross(ac);
    let n2 = normal.magnitude2();
    if n2 < 1e-18 {
        return None;
    }
    // Circumcentre of the three points.
    let centre =
        a + (normal.cross(ab) * ac.magnitude2() + ac.cross(normal) * ab.magnitude2()) / (2.0 * n2);
    let radius = centre.distance(a);
    let round =
        (0..=12).all(|i| (centre.distance(at(i as f64 / 12.0)) - radius).abs() <= radius * 1e-4);
    round.then(|| (centre, normal.normalize()))
}
