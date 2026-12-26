//! Pushing and pulling a flat face (plan Д-39): the face is swept along
//! its normal into a slab, which is joined to the body when pulled out and
//! cut from it when pushed in. The face is found as the one nearest a
//! point, so the step survives a rebuild that renumbers faces.

use monstertruck_modeling::*;

use crate::Mesh;
use crate::body::{Body, Boolean, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::measure::{Element, FaceShape, Measure};
use crate::mesh::DISPLAY_TOLERANCE;

/// Shorter moves than this change nothing worth a step.
const LEAST: f64 = 1e-6;

impl Body {
    /// The index of the face of this body nearest `at`, and how far it is.
    pub fn face_near(&self, at: [f64; 3]) -> Option<(usize, f64)> {
        self.face_near_on(&self.mesh(DISPLAY_TOLERANCE), at)
    }

    /// The same with the mesh at [`DISPLAY_TOLERANCE`] at hand.
    pub(crate) fn face_near_on(&self, mesh: &Mesh, at: [f64; 3]) -> Option<(usize, f64)> {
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
        if let Shape::Faceted(facets) = &self.shape
            && distance.is_finite()
            && distance.abs() >= LEAST
        {
            let (k, normal) = self.flat_face(at, reach)?;
            let members = self.mesh(DISPLAY_TOLERANCE).face_members(k);
            if let Some(shifted) = facets.shifted(&members, normal, distance) {
                return Ok(Body {
                    shown: Default::default(),
                    shape: Shape::Faceted(shifted),
                });
            }
        }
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
                shown: Default::default(),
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
pub(crate) fn triangle_distance(p: Point3, a: Point3, b: Point3, c: Point3) -> f64 {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::body::Primitive;

    #[test]
    fn a_face_of_a_mesh_body_moves_without_leaving_slivers() {
        let block = Primitive::Box {
            size: [40.0, 30.0, 20.0],
        }
        .build([0.0; 3])
        .unwrap();
        let pin = Primitive::Cylinder {
            radius: 5.0,
            height: 40.0,
        }
        .build([12.0, 15.0, -10.0])
        .unwrap();
        let exact = block.boolean(Boolean::Difference, &pin).unwrap();
        let mesh = Body {
            shown: Default::default(),
            shape: Shape::Faceted(exact.facets(0.05).unwrap()),
        };
        let before = mesh.triangles(0.05).unwrap().1.len();
        let lower = mesh.push_pull([30.0, 15.0, 20.0], -1.5, 0.1).unwrap();
        assert_eq!(lower.triangles(0.05).unwrap().1.len(), before);
        let (_, max) = lower.bounding_box();
        assert!((max[2] - 18.5).abs() < 1e-9, "{max:?}");
        let was = mesh.mass_properties(0.05).volume;
        let now = lower.mass_properties(0.05).volume;
        let slab = was * 1.5 / 20.0;
        assert!((was - now - slab).abs() < 1e-3, "{was} {now}");
        // Past the far side it is not a mere shift.
        let Shape::Faceted(facets) = &mesh.shape else {
            unreachable!("made as a mesh above");
        };
        let members = mesh
            .mesh(DISPLAY_TOLERANCE)
            .face_members(mesh.face_near([30.0, 15.0, 20.0]).unwrap().0);
        assert!(facets.shifted(&members, [0.0, 0.0, 1.0], -25.0).is_none());
    }

    #[test]
    fn a_cut_from_a_face_of_a_mesh_body_leaves_no_slivers() {
        let cylinder = |radius: f64, height: f64, at: [f64; 3]| {
            Primitive::Cylinder { radius, height }.build(at).unwrap()
        };
        let mesh = |b: Body| Body {
            shown: Default::default(),
            shape: Shape::Faceted(b.facets(0.02).unwrap()),
        };
        let block = Primitive::Box {
            size: [120.0, 100.0, 80.0],
        }
        .build([0.0; 3])
        .unwrap();
        let block = mesh(
            block
                .boolean(
                    Boolean::Difference,
                    &cylinder(30.0, 100.0, [50.0, 50.0, -10.0]),
                )
                .unwrap(),
        );
        // A groove round the bore, its top in the top of the block.
        let ring = cylinder(36.0, 20.0, [50.0, 50.0, 60.0])
            .boolean(
                Boolean::Difference,
                &cylinder(32.0, 20.0, [50.0, 50.0, 60.0]),
            )
            .unwrap();
        let cut = block.boolean(Boolean::Difference, &ring).unwrap();
        let drawn = cut.mesh(0.05);
        // Of the edges drawn round the bore and the groove, each piece runs
        // along its circle; a sliver draws pieces across.
        let across: Vec<_> = drawn
            .edges
            .iter()
            .flat_map(|e| e.windows(2))
            .filter(|w| {
                let [a, b] = [w[0], w[1]].map(|p| [p[0] - 50.0, p[1] - 50.0, p[2]]);
                if a[0].hypot(a[1]) > 40.0 {
                    return false;
                }
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let out = (d[0] * a[0] + d[1] * a[1]) / a[0].hypot(a[1]);
                (out.abs() > 0.3 * length || d[2].abs() > 0.3 * length) && length > 1e-4
            })
            .collect();
        // Left: the seams of the round walls, a quarter turn apart.
        let seam = |p: [f32; 3]| (p[0] - 50.0).abs() < 1e-3 || (p[1] - 50.0).abs() < 1e-3;
        assert!(
            across.iter().all(|w| seam(w[0]) && seam(w[1])),
            "{across:?}"
        );
    }

    #[test]
    fn a_face_with_a_groove_in_it_moves_by_its_points() {
        let cylinder = |radius: f64, height: f64, at: [f64; 3]| {
            Primitive::Cylinder { radius, height }.build(at).unwrap()
        };
        let block = Primitive::Box {
            size: [120.0, 100.0, 80.0],
        }
        .build([0.0; 3])
        .unwrap();
        let block = Body {
            shown: Default::default(),
            shape: Shape::Faceted(block.facets(0.02).unwrap()),
        };
        let ring = cylinder(36.0, 20.0, [50.0, 50.0, 60.0])
            .boolean(
                Boolean::Difference,
                &cylinder(32.0, 20.0, [50.0, 50.0, 60.0]),
            )
            .unwrap();
        let grooved = block.boolean(Boolean::Difference, &ring).unwrap();
        let before = grooved.triangles(0.05).unwrap().1.len();
        let lower = grooved.push_pull([5.0, 5.0, 80.0], -1.5, 0.1).unwrap();
        // Only points moved: nothing was cut.
        assert_eq!(lower.triangles(0.05).unwrap().1.len(), before);
        assert!(lower.face_near([5.0, 5.0, 78.5]).unwrap().1 < 1e-9);
        // The disc within the groove is of the same face, and goes with it.
        assert!(lower.face_near([80.0, 50.0, 78.5]).unwrap().1 < 1e-9);
    }

    #[test]
    fn a_bore_in_a_mesh_body_is_still_a_cylinder() {
        use crate::measure::{Element, FaceShape, Measure};
        let block = Primitive::Box {
            size: [60.0, 60.0, 30.0],
        }
        .build([0.0; 3])
        .unwrap();
        let block = Body {
            shown: Default::default(),
            shape: Shape::Faceted(block.facets(0.13).unwrap()),
        };
        let bit = Primitive::Cylinder {
            radius: 4.25,
            height: 30.0,
        }
        .build([20.0, 20.0, 0.0])
        .unwrap();
        let bored = block.boolean(Boolean::Difference, &bit).unwrap();
        let mesh = bored.mesh(0.05);
        let k = bored.face_near([24.25, 20.0, 15.0]).unwrap().0;
        let measured = bored.measure_on(Element::Face(k), &mesh).unwrap();
        let Measure::Face {
            shape: FaceShape::Cylinder { radius, .. },
            ..
        } = measured.measure
        else {
            panic!("not a cylinder: {:?}", measured.measure);
        };
        assert!((radius - 4.25).abs() < 0.01, "{radius}");
    }
}
