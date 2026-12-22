//! Direct changes to faces (plan phase 4): offsetting flat and round
//! faces, deleting a round hole, and drafting flat faces. Each face is
//! named by a point on it, so the change survives a rebuild that
//! renumbers faces.

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Primitive};
use crate::error::{CoreError, ErrorKind, Result};
use crate::measure::{Element, FaceShape, Measure};
use crate::mesh::DISPLAY_TOLERANCE;

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

/// Where a face is, as far as these tools need.
enum Kind {
    Flat,
    /// A round face; `convex` when it bulges out (a boss), not in (a hole).
    Round {
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        height: f64,
        convex: bool,
    },
}

fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Body {
    fn face_kind(&self, at: [f64; 3], reach: f64) -> Result<(usize, Kind)> {
        let (k, gap) = self
            .face_near(at)
            .ok_or_else(|| bad("the body has no faces"))?;
        if gap > reach {
            return Err(bad("no face of the body is at the point given"));
        }
        match self.measure(Element::Face(k))?.measure {
            Measure::Face {
                shape: FaceShape::Plane { .. },
                ..
            } => Ok((k, Kind::Flat)),
            Measure::Face {
                shape:
                    FaceShape::Cylinder {
                        base,
                        axis,
                        radius,
                        height,
                    },
                ..
            } => {
                let convex = self.bulges(k, base, axis)?;
                Ok((
                    k,
                    Kind::Round {
                        base,
                        axis,
                        radius,
                        height,
                        convex,
                    },
                ))
            }
            _ => Err(bad("the face at the point given is neither flat nor round")),
        }
    }

    /// Whether the outward normal of face `k` points away from its axis.
    fn bulges(&self, k: usize, base: [f64; 3], axis: [f64; 3]) -> Result<bool> {
        let mesh = self.mesh(DISPLAY_TOLERANCE);
        let &(start, end) = mesh
            .faces
            .get(k)
            .ok_or_else(|| CoreError::new(ErrorKind::InvalidResult, "the face is gone"))?;
        let mut sum = 0.0;
        for t in start..end {
            let Some(c) = mesh.indices.get(3 * t as usize..3 * t as usize + 3) else {
                continue;
            };
            let p = [0, 1, 2].map(|i| mesh.positions[c[i] as usize].map(f64::from));
            let u = [0, 1, 2].map(|i| p[1][i] - p[0][i]);
            let v = [0, 1, 2].map(|i| p[2][i] - p[0][i]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let mid = [0, 1, 2].map(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
            let off = [0, 1, 2].map(|i| mid[i] - base[i]);
            let radial = add(off, axis, -dot(off, axis));
            sum += dot(n, radial);
        }
        Ok(sum > 0.0)
    }

    /// A round body along `axis` from `base`, `height` long, between radii
    /// `inner` (0: solid) and `outer`.
    fn tube(base: [f64; 3], axis: [f64; 3], height: f64, inner: f64, outer: f64) -> Result<Body> {
        let place = |b: Body| -> Result<Body> {
            Ok(b.z_onto(Vector3::new(axis[0], axis[1], axis[2]))?
                .translated(base))
        };
        let outer = place(
            Primitive::Cylinder {
                radius: outer,
                height,
            }
            .build([0.0; 3])?,
        )?;
        if inner <= 1e-9 {
            return Ok(outer);
        }
        let inner = place(
            Primitive::Cylinder {
                radius: inner,
                height,
            }
            .build([0.0; 3])?,
        )?;
        outer.boolean(Boolean::Difference, &inner)
    }

    /// Moves each face at `points` along its outward normal by `distance`
    /// (negative: into the body). A flat face is pushed or pulled; a round
    /// face keeps its axis and changes its radius.
    pub fn offset_faces(&self, points: &[[f64; 3]], distance: f64, reach: f64) -> Result<Body> {
        if points.is_empty() {
            return Err(bad("name at least one face"));
        }
        if !distance.is_finite() || distance.abs() < 1e-6 {
            return Err(bad("the distance must be a number other than zero"));
        }
        // Each face is found on the body as given: a body made by a
        // boolean may be a mesh, whose faces cannot be pushed.
        // The flat faces' slabs are joined first and change the body in
        // one boolean.
        let mut slabs: Option<(Body, Boolean)> = None;
        let mut round = Vec::new();
        for &at in points {
            match self.face_kind(at, reach)?.1 {
                Kind::Flat => {
                    let (slab, operation) = self.slab(at, distance, reach)?;
                    slabs = Some(match slabs {
                        None => (slab, operation),
                        Some((all, _)) => (all.boolean(Boolean::Union, &slab)?, operation),
                    });
                }
                kind => round.push(kind),
            }
        }
        let mut body = match slabs {
            Some((slab, operation)) => self.boolean(operation, &slab)?,
            None => self.clone(),
        };
        for kind in round {
            body = match kind {
                Kind::Flat => body,
                Kind::Round {
                    base,
                    axis,
                    radius,
                    height,
                    convex,
                } => {
                    let new = if convex {
                        radius + distance
                    } else {
                        radius - distance
                    };
                    if new < 1e-3 {
                        return Err(bad("the round face would have no radius left"));
                    }
                    if convex {
                        // A boss: a cylinder of the new radius joined, or a
                        // ring round it cut away.
                        if distance > 0.0 {
                            body.boolean(
                                Boolean::Union,
                                &Self::tube(base, axis, height, 0.0, new)?,
                            )?
                        } else {
                            let ring = Self::tube(base, axis, height, new, radius * 1.02 + 0.01)?;
                            body.boolean(Boolean::Difference, &ring)?
                        }
                    } else {
                        // A hole: filled, then cut again at the new radius.
                        let plug = Self::tube(base, axis, height, 0.0, radius * 1.02 + 0.01)?;
                        let filled = body.boolean(Boolean::Union, &plug)?;
                        filled.boolean(
                            Boolean::Difference,
                            &Self::tube(base, axis, height, 0.0, new)?,
                        )?
                    }
                }
            };
        }
        Ok(body)
    }

    /// Fills each round hole whose face is at `points`, as long as its
    /// round face; a drill point at the end of a blind hole stays.
    pub fn delete_faces(&self, points: &[[f64; 3]], reach: f64) -> Result<Body> {
        if points.is_empty() {
            return Err(bad("name at least one face"));
        }
        let mut body = self.clone();
        for &at in points {
            let Kind::Round {
                base,
                axis,
                radius,
                height,
                convex: false,
            } = self.face_kind(at, reach)?.1
            else {
                return Err(CoreError::new(
                    ErrorKind::Unsupported,
                    "only the round face of a hole can be deleted for now",
                ));
            };
            // Longer by the radius each way, to take a drill point too, but
            // kept inside the body's box so nothing is added outside.
            // As long as the round face, a little wider than the hole so
            // it reaches into the material round it.
            let plug = Self::tube(base, axis, height, 0.0, radius * 1.02 + 0.01)?;
            body = body.boolean(Boolean::Union, &plug)?;
        }
        Ok(body)
    }

    /// Tilts each flat face at `points` by `degrees` (0 to 45) towards the
    /// inside, about the line where it meets the lowest (or, with `top`,
    /// the highest) point along `pull`. The faces must stand along `pull`.
    pub fn draft(
        &self,
        points: &[[f64; 3]],
        degrees: f64,
        pull: [f64; 3],
        top: bool,
        reach: f64,
    ) -> Result<Body> {
        if points.is_empty() {
            return Err(bad("name at least one face"));
        }
        if !degrees.is_finite() || degrees <= 0.0 || degrees > 45.0 {
            return Err(bad("the draft angle must be above 0° and at most 45°"));
        }
        let length = dot(pull, pull).sqrt();
        if !length.is_finite() || length < 1e-9 {
            return Err(bad("the pull direction must not be zero"));
        }
        let p = pull.map(|v| v / length);
        let (s, c) = degrees.to_radians().sin_cos();
        let mut body = self.clone();
        for &at in points {
            let (k, kind) = body.face_kind(at, reach)?;
            if !matches!(kind, Kind::Flat) {
                return Err(bad("only a flat face can be drafted"));
            }
            let Measure::Face {
                shape: FaceShape::Plane { normal: n, .. },
                ..
            } = body.measure(Element::Face(k))?.measure
            else {
                return Err(bad("only a flat face can be drafted"));
            };
            if dot(n, p).abs() > 1e-6 {
                return Err(bad("a drafted face must stand along the pull direction"));
            }
            // The face's points along the pull: the hinge is at the lowest
            // (or highest).
            let mesh = body.mesh(DISPLAY_TOLERANCE);
            let (start, end) = mesh.faces.get(k).copied().unwrap_or((0, 0));
            let corners: Vec<[f64; 3]> = (3 * start as usize..3 * end as usize)
                .filter_map(|i| mesh.indices.get(i))
                .map(|&v| mesh.positions[v as usize].map(f64::from))
                .collect();
            let heights = corners.iter().map(|q| dot(*q, p));
            let hinge = if top {
                heights.fold(f64::NEG_INFINITY, f64::max)
            } else {
                heights.fold(f64::INFINITY, f64::min)
            };
            let Some(&any) = corners.first() else {
                return Err(bad("the face is empty"));
            };
            let q = add(any, p, hinge - dot(any, p));
            let sign = if top { -1.0 } else { 1.0 };
            let tilted = [0, 1, 2].map(|i| n[i] * c + p[i] * s * sign);
            // Everything beyond the tilted plane goes.
            body = body
                .split(q, tilted)
                .map_err(|_| {
                    bad("the draft takes nothing off; is the face on the outside of the body?")
                })?
                .1;
        }
        Ok(body)
    }
}
