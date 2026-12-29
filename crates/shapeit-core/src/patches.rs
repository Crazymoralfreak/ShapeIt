//! A body bounded by bicubic Bezier patches — the exact surface of a
//! subdivision cage. Patches share their borders point for point, so the
//! faces share edges and the shell is closed without any sewing.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use monstertruck_modeling::*;
use monstertruck_topology::compress::{
    CompressedEdge, CompressedEdgeIndex, CompressedFace, CompressedShell, CompressedSolid,
};

use crate::body::{Body, MIN_SIZE};
use crate::error::{CoreError, ErrorKind, Result};

/// A point as the key of a shared corner or border.
type Key = [u64; 3];

fn failed(why: &str) -> CoreError {
    CoreError::new(ErrorKind::InvalidResult, why)
}

fn key(p: [f64; 3]) -> Key {
    // +0.0 and -0.0 are one place.
    p.map(|v| (v + 0.0).to_bits())
}

/// The plane of a patch all of whose control points lie in one.
fn plane_of(patch: &[[[f64; 3]; 4]; 4]) -> Option<Plane> {
    let at = |p: [f64; 3]| Point3::new(p[0], p[1], p[2]);
    let (a, b, c, d) = (
        at(patch[0][0]),
        at(patch[3][0]),
        at(patch[3][3]),
        at(patch[0][3]),
    );
    let normal = (c - a).cross(d - b);
    let size = (c - a).magnitude().max((d - b).magnitude());
    if normal.magnitude() <= size * size * 1e-9 {
        return None;
    }
    let normal = normal.normalize();
    patch
        .iter()
        .flatten()
        .all(|&p| (at(p) - a).dot(normal).abs() <= size * 1e-9)
        .then(|| {
            let u = (c - a).normalize();
            Plane::new(a, a + u, a + normal.cross(u))
        })
}

impl Body {
    /// The body bounded by `patches`: rows of four control points run along
    /// `u`, and `u × v` points out of the body. Borders that are shared
    /// must have the same control points.
    pub fn from_patches(patches: &[[[[f64; 3]; 4]; 4]]) -> Result<Body> {
        let mut vertices: Vec<Point3> = Vec::new();
        let mut vertex_at: HashMap<Key, usize> = HashMap::new();
        let mut edges: Vec<CompressedEdge<Curve>> = Vec::new();
        let mut edge_at: HashMap<[Key; 4], usize> = HashMap::new();
        let mut faces = Vec::new();
        let point = |p: [f64; 3]| Point3::new(p[0], p[1], p[2]);
        for patch in patches {
            let net = |i: usize, j: usize| patch[i][j];
            // Round the patch: along u, along v, back along u, back along v.
            let borders: [[[f64; 3]; 4]; 4] = [
                std::array::from_fn(|i| net(i, 0)),
                std::array::from_fn(|j| net(3, j)),
                std::array::from_fn(|i| net(3 - i, 3)),
                std::array::from_fn(|j| net(0, 3 - j)),
            ];
            let mut boundary = Vec::new();
            for border in borders {
                let forward = border.map(key);
                let mut backward = forward;
                backward.reverse();
                // A border shrunk to a point bounds nothing.
                if forward.iter().all(|k| *k == forward[0]) {
                    continue;
                }
                if let Some(&index) = edge_at.get(&backward) {
                    boundary.push(CompressedEdgeIndex {
                        index,
                        orientation: false,
                    });
                    continue;
                }
                let mut end = |p: [f64; 3]| {
                    *vertex_at.entry(key(p)).or_insert_with(|| {
                        vertices.push(point(p));
                        vertices.len() - 1
                    })
                };
                let ends = (end(border[0]), end(border[3]));
                edges.push(CompressedEdge {
                    vertices: ends,
                    curve: Curve::BsplineCurve(BsplineCurve::new(
                        KnotVector::bezier_knot(3),
                        border.map(point).to_vec(),
                    )),
                });
                edge_at.insert(forward, edges.len() - 1);
                boundary.push(CompressedEdgeIndex {
                    index: edges.len() - 1,
                    orientation: true,
                });
            }
            faces.push(CompressedFace {
                boundaries: vec![boundary],
                orientation: true,
                // A flat patch is a plane: its corners can be straight
                // angles, where a patch has no normal of its own.
                surface: match plane_of(patch) {
                    Some(plane) => Surface::Plane(plane),
                    None => Surface::BsplineSurface(BsplineSurface::new(
                        (KnotVector::bezier_knot(3), KnotVector::bezier_knot(3)),
                        patch.iter().map(|row| row.map(point).to_vec()).collect(),
                    )),
                },
            });
        }
        let shell = CompressedShell {
            vertices,
            edges,
            faces,
            vertex_stable_ids: None,
            edge_stable_ids: None,
            face_stable_ids: None,
        };
        let solid = catch_unwind(AssertUnwindSafe(|| {
            Solid::extract(CompressedSolid {
                boundaries: vec![shell],
                id_allocator: None,
                attributes: None,
            })
        }))
        .map_err(|_| failed("the kernel failed on the patches"))?
        .map_err(|e| failed(&format!("the patches: {e}")))?;
        let body = Body::checked(solid)?;
        // Later steps mesh the body: one that does not close is no body.
        let size = {
            let (lo, hi) = body.bounding_box();
            (0..3).map(|i| hi[i] - lo[i]).fold(MIN_SIZE, f64::max)
        };
        body.facets(size * 2e-3)?;
        Ok(body)
    }
}
