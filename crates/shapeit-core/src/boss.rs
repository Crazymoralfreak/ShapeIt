//! A shaft with prisms threaded on it: cam lobes, journals, collars. The
//! kernel's union loses the exact surfaces after a few of them, and none is
//! needed: each cap of a prism gets the shaft's circle as a hole, and the
//! shaft is made of the lengths between, on the same edges.

use monstertruck_modeling::*;

use crate::body::{Body, Shape};
use crate::error::Result;

struct Shaft {
    origin: Point3,
    direction: Vector3,
    radius: f64,
    from: f64,
    to: f64,
}

impl Shaft {
    /// Distance from the axis and height along it.
    fn of(&self, p: Point3) -> (f64, f64) {
        let d = p - self.origin;
        let h = d.dot(self.direction);
        ((d - self.direction * h).magnitude(), h)
    }

    /// The circle of the shaft at height `h`, run counter-clockwise about
    /// the axis.
    fn circle(&self, h: f64) -> Wire {
        let other = if self.direction.x.abs() < 0.9 {
            Vector3::unit_x()
        } else {
            Vector3::unit_y()
        };
        let u = (other - self.direction * other.dot(self.direction)).normalize();
        let foot = self.origin + self.direction * h;
        let start = builder::vertex(foot + u * self.radius);
        builder::revolve(&start, foot, self.direction, builder::SweepAngle::Closed, 4)
    }
}

struct Prism {
    from: f64,
    to: f64,
    faces: Vec<Face>,
    /// Which of `faces` are the caps at `from` and at `to`.
    caps: [usize; 2],
}

/// A solid cylinder: one circle's radius all the way, and the volume of it.
fn shaft_of(body: &Body) -> Option<Shaft> {
    let Shape::Exact(solid) = &body.shape else {
        return None;
    };
    let mut circles = Vec::new();
    for shell in solid.boundaries() {
        for edge in shell.edge_iter() {
            let curve = edge.oriented_curve();
            let (a, b) = curve.range_tuple();
            let at = |k: f64| curve.subs(a + (b - a) * k);
            let (p, q, r) = (at(0.0), at(0.5), at(1.0));
            let (u, v) = (q - p, r - p);
            let n = u.cross(v);
            if n.magnitude2() < 1e-12 {
                continue;
            }
            // The centre of the circle through the three points.
            let centre = p
                + (v.magnitude2() * n.cross(u) + u.magnitude2() * v.cross(n))
                    / (2.0 * n.magnitude2());
            circles.push((centre, n.normalize(), (p - centre).magnitude()));
        }
    }
    let &(origin, direction, radius) = circles.first()?;
    let direction = if direction.x + direction.y + direction.z < 0.0 {
        -direction
    } else {
        direction
    };
    let mut shaft = Shaft {
        origin,
        direction,
        radius,
        from: f64::MAX,
        to: f64::MIN,
    };
    let near = radius * 1e-6 + 1e-7;
    for shell in solid.boundaries() {
        for vertex in shell.vertex_iter() {
            let (r, h) = shaft.of(vertex.point());
            if (r - radius).abs() > near {
                return None;
            }
            shaft.from = shaft.from.min(h);
            shaft.to = shaft.to.max(h);
        }
    }
    let same = circles.iter().all(|(c, n, r)| {
        (r - radius).abs() <= near
            && shaft.of(*c).0 <= near
            && n.cross(direction).magnitude() < 1e-6
    });
    let full = std::f64::consts::PI * radius * radius * (shaft.to - shaft.from);
    let volume = body.mass_properties(radius * 1e-3).volume;
    (same && (volume - full).abs() <= full * 0.02).then_some(shaft)
}

/// A straight prism along the shaft whose caps go right round it.
fn prism_of(body: &Body, shaft: &Shaft) -> Option<Prism> {
    let Shape::Exact(solid) = &body.shape else {
        return None;
    };
    let [shell] = solid.boundaries().as_slice() else {
        return None;
    };
    let near = shaft.radius * 1e-6 + 1e-7;
    let heights = shell.vertex_iter().map(|v| shaft.of(v.point()).1);
    let (from, to) = heights.fold((f64::MAX, f64::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
    if !(from > shaft.from + near && to < shaft.to - near && to - from > near) {
        return None;
    }
    let level = |h: f64, want: f64| (h - want).abs() <= near;
    if !shell.vertex_iter().all(|v| {
        let h = shaft.of(v.point()).1;
        level(h, from) || level(h, to)
    }) {
        return None;
    }
    let faces: Vec<Face> = shell.face_iter().cloned().collect();
    let mut caps = [None, None];
    for (i, face) in faces.iter().enumerate() {
        for (side, want) in [from, to].into_iter().enumerate() {
            let flat = face
                .boundaries()
                .iter()
                .flat_map(|w| w.vertex_iter())
                .all(|v| level(shaft.of(v.point()).1, want));
            if !flat {
                continue;
            }
            // Clear of the shaft everywhere; one outline goes once round
            // it, any others are holes beside it.
            let mut round = 0;
            for wire in face.boundaries() {
                let mut turned = 0.0;
                let mut last: Option<Vector3> = None;
                for edge in wire.edge_iter() {
                    let curve = edge.oriented_curve();
                    let (a, b) = curve.range_tuple();
                    for k in 0..=16 {
                        let p = curve.subs(a + (b - a) * f64::from(k) / 16.0);
                        let (r, h) = shaft.of(p);
                        if r <= shaft.radius + near || !level(h, want) {
                            return None;
                        }
                        let out = p - shaft.origin - shaft.direction * h;
                        if let Some(last) = last {
                            turned += last.cross(out).dot(shaft.direction).atan2(last.dot(out));
                        }
                        last = Some(out);
                    }
                }
                if turned.abs() > std::f64::consts::PI {
                    round += 1;
                }
            }
            if round != 1 || caps[side].replace(i).is_some() {
                return None;
            }
        }
    }
    Some(Prism {
        from,
        to,
        caps: [caps[0]?, caps[1]?],
        faces,
    })
}

/// The side of the shaft from `wire` over `length`, and the rim it ends in.
fn length_of(shaft: &Shaft, wire: &Wire, length: f64) -> Option<(Vec<Face>, Wire, Wire)> {
    let side: Shell = builder::extrude(wire, shaft.direction * length);
    let height = |w: &Wire| w.front_vertex().map(|v| shaft.of(v.point()).1);
    let mut rims = side.extract_boundaries();
    let [_, _] = rims.as_slice() else {
        return None;
    };
    if height(&rims[0])? > height(&rims[1])? {
        rims.swap(0, 1);
    }
    let (end, start) = (rims.pop()?, rims.pop()?);
    Some((side.face_iter().cloned().collect(), start, end))
}

impl Body {
    /// `self`, a cylinder, united with prisms threaded on it along its axis,
    /// clear of its ends and of each other. `None` when the bodies are not
    /// of that kind.
    pub fn with_collars(&self, others: &[Body]) -> Option<Result<Body>> {
        let shaft = shaft_of(self)?;
        let mut prisms = others
            .iter()
            .map(|b| prism_of(b, &shaft))
            .collect::<Option<Vec<_>>>()?;
        prisms.sort_by(|a, b| a.from.total_cmp(&b.from));
        let gap = shaft.radius * 1e-5;
        if prisms.is_empty() || prisms.windows(2).any(|w| w[1].from < w[0].to + gap) {
            return None;
        }
        let mut faces: Vec<Face> = Vec::new();
        let first = shaft.circle(shaft.from);
        faces.push(builder::try_attach_plane(vec![first.inverse()]).ok()?);
        let mut wire = first;
        let mut at = shaft.from;
        // The cap the next length of shaft starts from.
        let mut behind: Option<Face> = None;
        for mut prism in prisms {
            let (side, start, end) = length_of(&shaft, &wire, prism.from - at)?;
            if let Some(mut cap) = behind.take() {
                cap.add_boundary(start.inverse()).ok()?;
                faces.push(cap);
            }
            faces.extend(side);
            let [near_cap, far_cap] = prism.caps;
            prism.faces[near_cap].add_boundary(end.inverse()).ok()?;
            behind = Some(prism.faces[far_cap].clone());
            faces.extend(
                prism
                    .faces
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| *i != far_cap)
                    .map(|(_, f)| f),
            );
            wire = shaft.circle(prism.to);
            at = prism.to;
        }
        let (side, start, end) = length_of(&shaft, &wire, shaft.to - at)?;
        let mut cap = behind?;
        cap.add_boundary(start.inverse()).ok()?;
        faces.push(cap);
        faces.extend(side);
        faces.push(builder::try_attach_plane(vec![end.inverse()]).ok()?);
        Some(Body::checked(Solid::new(vec![faces.into_iter().collect()])))
    }
}
