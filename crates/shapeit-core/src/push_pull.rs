//! Pushing and pulling a flat face (plan Д-39): the face is swept along
//! its normal into a slab, which is joined to the body when pulled out and
//! cut from it when pushed in. The face is found as the one nearest a
//! point, so the step survives a rebuild that renumbers faces.

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::measure::{Element, FaceShape, Measure};
use crate::mesh::DISPLAY_TOLERANCE;

/// Shorter moves than this change nothing worth a step.
const LEAST: f64 = 1e-6;

impl Body {
    /// The index of the face of this body nearest `at`, and how far it is.
    pub fn face_near(&self, at: [f64; 3]) -> Option<(usize, f64)> {
        let mesh = self.mesh(DISPLAY_TOLERANCE);
        let p = Point3::new(at[0], at[1], at[2]);
        mesh.faces
            .iter()
            .enumerate()
            .map(|(k, &(start, end))| {
                let d = (start..end)
                    .filter_map(|t| {
                        let c = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
                        let [a, b, c] = [0, 1, 2].map(|i| {
                            let q = mesh.positions[c[i] as usize];
                            Point3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2]))
                        });
                        Some(triangle_distance(p, a, b, c))
                    })
                    .fold(f64::INFINITY, f64::min);
                (k, d)
            })
            .min_by(|x, y| x.1.total_cmp(&y.1))
    }

    /// The index and outward normal of the flat face at `at`.
    fn flat_face(&self, at: [f64; 3], reach: f64) -> Result<(usize, [f64; 3])> {
        let (k, gap) = self
            .face_near(at)
            .ok_or_else(|| CoreError::new(ErrorKind::InvalidInput, "the body has no faces"))?;
        if gap > reach {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "no face of the body is at the point given",
            ));
        }
        match self.measure(Element::Face(k))?.measure {
            Measure::Face {
                shape: FaceShape::Plane { normal, .. },
                ..
            } => Ok((k, normal)),
            _ => Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the face at the point given is not flat",
            )),
        }
    }

    /// The outward normal of the flat face at `at`.
    pub fn flat_face_normal(&self, at: [f64; 3], reach: f64) -> Result<[f64; 3]> {
        self.flat_face(at, reach).map(|(_, n)| n)
    }

    /// Moves the flat face nearest `at` along its outward normal by
    /// `distance` (negative: into the body).
    pub fn push_pull(&self, at: [f64; 3], distance: f64, reach: f64) -> Result<Body> {
        let (slab, operation) = self.slab(at, distance, reach)?;
        self.boolean(operation, &slab)
    }

    /// The slab a push or pull of the flat face at `at` adds or takes away,
    /// and which of the two.
    pub(crate) fn slab(&self, at: [f64; 3], distance: f64, reach: f64) -> Result<(Body, Boolean)> {
        if !distance.is_finite() || distance.abs() < LEAST {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the distance must be a number other than zero",
            ));
        }
        let (k, normal) = self.flat_face(at, reach)?;
        let n = Vector3::new(normal[0], normal[1], normal[2]);
        // A slab on the outside when pulled, on the inside when pushed;
        // swept the way the face looks, like a profile along its normal.
        let start = if distance > 0.0 { 0.0 } else { distance };
        let members = self.mesh(DISPLAY_TOLERANCE).face_members(k);
        // The kernel cannot sweep a face bounded by a curve where two
        // surfaces cross (what an exact cut leaves); such a face is pushed
        // as a mesh.
        let crossed = match &self.shape {
            Shape::Exact(solid) => members.iter().any(|&i| {
                solid.face_iter().nth(i).is_some_and(|f| {
                    f.boundaries()
                        .iter()
                        .flat_map(|w| w.edge_iter())
                        .any(|e| matches!(e.curve(), Curve::IntersectionCurve(_)))
                })
            }),
            Shape::Faceted(_) => false,
        };
        let meshed;
        let shape = if crossed {
            meshed = Shape::Faceted(self.facets(DISPLAY_TOLERANCE / 5.0)?);
            &meshed
        } else {
            &self.shape
        };
        let slab = match shape {
            Shape::Exact(solid) => {
                let mut all: Option<Body> = None;
                for i in members {
                    let face = solid.face_iter().nth(i).ok_or_else(|| {
                        CoreError::new(ErrorKind::InvalidResult, "the face is gone")
                    })?;
                    let base = builder::translated(face, n * start);
                    let piece: Solid = builder::extrude(&base, n * distance.abs());
                    let piece = Body::checked(piece)?;
                    all = Some(match all {
                        None => piece,
                        Some(all) => all.boolean(Boolean::Union, &piece)?,
                    });
                }
                all.ok_or_else(|| CoreError::new(ErrorKind::InvalidResult, "the face is gone"))?
            }
            Shape::Faceted(facets) => Body {
                shape: Shape::Faceted(facets.prism(
                    &members,
                    normal.map(|v| v * start),
                    normal.map(|v| v * distance.abs()),
                )?),
            },
        };
        let operation = if distance > 0.0 {
            Boolean::Union
        } else {
            Boolean::Difference
        };
        Ok((slab, operation))
    }
}

/// The distance from `p` to the triangle `a b c`.
fn triangle_distance(p: Point3, a: Point3, b: Point3, c: Point3) -> f64 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let n = ab.cross(ac);
    let area = n.magnitude();
    if area < 1e-18 {
        return [a, b, c]
            .iter()
            .map(|q| q.distance(p))
            .fold(f64::INFINITY, f64::min);
    }
    let n = n / area;
    let foot = p - n * ap.dot(n);
    // Barycentric test of the foot.
    let inside = [(a, b), (b, c), (c, a)]
        .iter()
        .all(|&(u, w)| (w - u).cross(foot - u).dot(n) >= -1e-12);
    if inside {
        return (p - foot).magnitude();
    }
    [(a, b), (b, c), (c, a)]
        .iter()
        .map(|&(u, w)| {
            let d = w - u;
            let t = ((p - u).dot(d) / d.dot(d)).clamp(0.0, 1.0);
            (u + d * t).distance(p)
        })
        .fold(f64::INFINITY, f64::min)
}
