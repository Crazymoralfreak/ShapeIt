//! Hollowing a body into a shell, and mirroring a body.
//!
//! The kernel has no offset of a whole body, so a shell is made on the
//! body's mesh: every vertex moves to where the planes of its faces meet
//! once each plane is moved inward by the thickness (exact for corners of
//! flat faces, the usual normal offset on curved ones). Faces left open
//! move outward instead, so the cavity cuts through them. The cavity is
//! then subtracted from the body.

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::{Facets, MIN_TOLERANCE, RELATIVE_TOLERANCE};

/// Normals closer than this (cosine) are one plane at a vertex.
const SAME_PLANE: f64 = 0.9999;

/// Keeps a vertex near its normal offset where its planes are close to
/// parallel (on curved faces), relative to the squared normals.
const DAMPING: f64 = 1e-4;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Twice the area times the unit normal of triangle `t`.
fn area_normal(points: &[[f64; 3]], t: [u32; 3]) -> [f64; 3] {
    let [a, b, c] = t.map(|i| points[i as usize]);
    cross(sub(b, a), sub(c, a))
}

/// The distance from `p` to triangle `abc`.
fn triangle_distance(p: [f64; 3], [a, b, c]: [[f64; 3]; 3]) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    let nn = dot(n, n);
    if nn > 0.0 {
        let along = dot(sub(p, a), n) / nn;
        let q = [
            p[0] - n[0] * along,
            p[1] - n[1] * along,
            p[2] - n[2] * along,
        ];
        let inside = [(a, b), (b, c), (c, a)]
            .iter()
            .all(|&(u, v)| dot(cross(sub(v, u), sub(q, u)), n) >= 0.0);
        if inside {
            return (along * along * nn).sqrt();
        }
    }
    [(a, b), (b, c), (c, a)]
        .iter()
        .map(|&(u, v)| {
            let d = sub(v, u);
            let s = (dot(sub(p, u), d) / dot(d, d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            let q = [u[0] + d[0] * s, u[1] + d[1] * s, u[2] + d[2] * s];
            dot(sub(p, q), sub(p, q)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// Solves the symmetric 3 × 3 system `m x = r`.
fn solve(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(m);
    if d.abs() < 1e-18 {
        return None;
    }
    let mut out = [0.0; 3];
    for (i, value) in out.iter_mut().enumerate() {
        let mut k = m;
        for row in 0..3 {
            k[row][i] = r[row];
        }
        *value = det(k) / d;
    }
    Some(out)
}

impl Body {
    /// The body hollowed to walls `thickness` millimetres thick, measured
    /// inward. The faces nearest `open` (each point within `reach` of a
    /// face) are removed, so the shell is open there. The result is a mesh.
    pub fn shell(&self, open: &[[f64; 3]], thickness: f64, reach: f64) -> Result<Body> {
        if !thickness.is_finite() || thickness <= 0.0 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the wall thickness must be more than 0",
            ));
        }
        let size = self.size();
        let tolerance = (size * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        // Walls from two sides meet in the middle of the thinnest extent.
        let (min, max) = self.bounding_box();
        let thinnest = (0..3)
            .map(|i| max[i] - min[i])
            .fold(f64::INFINITY, f64::min);
        if 2.0 * thickness >= thinnest {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("a wall of {thickness} mm does not fit inside the body"),
            ));
        }
        let before = self.mass_properties(tolerance).volume;
        let facets = self.facets(tolerance)?;
        let points = &facets.positions;
        // The faces to open.
        let mut opened = vec![false; facets.face_count as usize];
        for p in open {
            let nearest = facets
                .triangles
                .iter()
                .zip(&facets.faces)
                .map(|(t, f)| (triangle_distance(*p, t.map(|i| points[i as usize])), *f))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((d, face)) if d <= reach => opened[face as usize] = true,
                _ => {
                    return Err(CoreError::new(
                        ErrorKind::InvalidInput,
                        format!(
                            "no face near ({:.3}; {:.3}; {:.3}) to open",
                            p[0], p[1], p[2]
                        ),
                    ));
                }
            }
        }
        if opened.iter().all(|o| *o) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "every face would be open: nothing is left of the body",
            ));
        }
        // The planes at each vertex: unit normal and how far it moves.
        let mut planes: Vec<Vec<([f64; 3], f64)>> = vec![Vec::new(); points.len()];
        let normals: Vec<[f64; 3]> = facets
            .triangles
            .iter()
            .map(|t| {
                let n = area_normal(points, *t);
                let l = dot(n, n).sqrt().max(f64::MIN_POSITIVE);
                n.map(|v| v / l)
            })
            .collect();
        let through = thickness * 1.5;
        for ((t, face), n) in facets.triangles.iter().zip(&facets.faces).zip(&normals) {
            let shift = if opened[*face as usize] {
                through
            } else {
                -thickness
            };
            for &v in t {
                let list = &mut planes[v as usize];
                match list.iter_mut().find(|(m, _)| dot(*m, *n) > SAME_PLANE) {
                    // An open plane wins over a closed one at its corners.
                    Some(found) => found.1 = found.1.max(shift),
                    None => list.push((*n, shift)),
                }
            }
        }
        let mut moved = points.clone();
        for (v, list) in planes.iter().enumerate() {
            // Least squares of n·(x − p) = shift over the planes, damped.
            let mut m = [[0.0; 3]; 3];
            let mut r = [0.0; 3];
            for (n, shift) in list {
                for i in 0..3 {
                    for j in 0..3 {
                        m[i][j] += n[i] * n[j];
                    }
                    r[i] += n[i] * shift;
                }
            }
            let damping = DAMPING * list.len() as f64;
            for (i, row) in m.iter_mut().enumerate() {
                row[i] += damping;
            }
            let d = solve(m, r).ok_or_else(|| {
                CoreError::new(
                    ErrorKind::InvalidResult,
                    "a corner of the shell has no place",
                )
            })?;
            moved[v] = [
                points[v][0] + d[0],
                points[v][1] + d[1],
                points[v][2] + d[2],
            ];
        }
        // A wall thicker than the body folds the cavity inside out.
        for (t, n) in facets.triangles.iter().zip(&normals) {
            let after = area_normal(&moved, *t);
            if dot(after, *n) <= 0.0 {
                return Err(CoreError::new(
                    ErrorKind::InvalidInput,
                    format!("a wall of {thickness} mm does not fit inside the body"),
                ));
            }
        }
        let cavity = Body {
            shape: Shape::Faceted(Facets {
                positions: moved,
                ..facets.clone()
            }),
        };
        let shelled = Body {
            shape: Shape::Faceted(facets),
        }
        .boolean(Boolean::Difference, &cavity)?;
        let left = shelled.mass_properties(tolerance).volume;
        if left <= 0.0 {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the shell came out empty",
            ));
        }
        if left >= before {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the shell came out larger than the body",
            ));
        }
        Ok(shelled)
    }

    /// The body reflected in the plane through `origin` with `normal`.
    pub fn mirrored(&self, origin: [f64; 3], normal: [f64; 3]) -> Result<Body> {
        let l = dot(normal, normal).sqrt();
        if !l.is_finite() || l <= 1e-12 || origin.iter().any(|v| !v.is_finite()) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "a mirror needs a point and a direction across it",
            ));
        }
        let n = normal.map(|v| v / l);
        let k = dot(n, origin);
        // p' = p − 2 n (n·p − k)
        let mut m = [[0.0; 4]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().take(3).enumerate() {
                *value = if i == j { 1.0 } else { 0.0 } - 2.0 * n[i] * n[j];
            }
            row[3] = 2.0 * n[i] * k;
        }
        let shape = match &self.shape {
            Shape::Exact(solid) => {
                let matrix = Matrix4::new(
                    m[0][0], m[1][0], m[2][0], 0.0, m[0][1], m[1][1], m[2][1], 0.0, m[0][2],
                    m[1][2], m[2][2], 0.0, m[0][3], m[1][3], m[2][3], 1.0,
                );
                let mut out = builder::transformed(solid, matrix);
                // A reflection turns the faces inside out.
                out.not();
                return Body::checked(out);
            }
            Shape::Faceted(f) => {
                let mut out = f.transformed(m);
                for t in &mut out.triangles {
                    t.swap(1, 2);
                }
                Shape::Faceted(out)
            }
        };
        Ok(Body { shape })
    }
}
