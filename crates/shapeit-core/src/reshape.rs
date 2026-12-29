//! Taking a face, an edge or a corner of a body and moving it by itself:
//! what touches it follows. A flat face moved straight out or in stays
//! exact; anything else makes the body a mesh, whose points are carried.

use monstertruck_modeling::Point3;
use serde::{Deserialize, Serialize};

use crate::body::{Body, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::Facets;
use crate::measure::{FaceShape, Measure};
use crate::mesh::{DISPLAY_TOLERANCE, Mesh};

/// What is taken hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Element {
    Face,
    Edge,
    Vertex,
}

fn bad(message: &str) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn wide(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

/// The distance from `p` to the segment from `a` to `b`.
fn to_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = [0, 1, 2].map(|i| b[i] - a[i]);
    let ap = [0, 1, 2].map(|i| p[i] - a[i]);
    let length: f64 = ab.iter().map(|v| v * v).sum();
    let t = if length > 0.0 {
        ((0..3).map(|i| ap[i] * ab[i]).sum::<f64>() / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (0..3)
        .map(|i| (ap[i] - ab[i] * t).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The element of `mesh` nearest `at`: its points, and how far it is.
/// A face is its triangles, an edge the segments along it (each a triangle
/// with two corners alike), a corner one such triangle.
fn nearest(mesh: &Mesh, element: Element, at: [f64; 3]) -> Option<(Vec<[[f64; 3]; 3]>, f64)> {
    let away = |shapes: &[[[f64; 3]; 3]]| {
        shapes
            .iter()
            .map(|&[a, b, c]| distance(at, a, b, c))
            .fold(f64::INFINITY, f64::min)
    };
    let found: Vec<Vec<[[f64; 3]; 3]>> = match element {
        Element::Face => (0..mesh.faces.len())
            .map(|k| {
                let (start, end) = mesh.faces[k];
                (start..end)
                    .filter_map(|t| {
                        let c = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
                        Some([0, 1, 2].map(|i| wide(mesh.positions[c[i] as usize])))
                    })
                    .collect()
            })
            .collect(),
        Element::Edge => (0..mesh.edges.len())
            .map(|k| {
                mesh.edges[k]
                    .windows(2)
                    .map(|w| [wide(w[0]), wide(w[1]), wide(w[1])])
                    .collect()
            })
            .collect(),
        Element::Vertex => mesh
            .corners()
            .into_iter()
            .map(|p| vec![[wide(p); 3]])
            .collect(),
    };
    let (k, gap) = found
        .iter()
        .enumerate()
        .map(|(k, shapes)| (k, away(shapes)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    // The whole logical face or edge the nearest piece belongs to.
    let members = match element {
        Element::Face => mesh.face_members(k),
        Element::Edge => mesh.edge_members(k),
        Element::Vertex => vec![k],
    };
    let mut shapes: Vec<[[f64; 3]; 3]> = members
        .into_iter()
        .filter_map(|m| found.get(m))
        .flatten()
        .copied()
        .collect();
    if shapes.is_empty() {
        shapes.clone_from(&found[k]);
    }
    Some((shapes, gap))
}

/// The distance from `p` to the triangle, which may have collapsed to a
/// segment or a point.
fn distance(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    if a == b || b == c || c == a {
        return to_segment(p, a, b)
            .min(to_segment(p, b, c))
            .min(to_segment(p, c, a));
    }
    let point = |v: [f64; 3]| Point3::new(v[0], v[1], v[2]);
    crate::push_pull::triangle_distance(point(p), point(a), point(b), point(c))
}

impl Body {
    /// Moves the face, edge or corner nearest `at` (within `reach`) by `by`.
    pub fn move_element(
        &self,
        element: Element,
        at: [f64; 3],
        by: [f64; 3],
        reach: f64,
    ) -> Result<Body> {
        if !by.iter().all(|v| v.is_finite()) || by.iter().all(|v| v.abs() < 1e-6) {
            return Err(bad("the move must be a distance other than zero"));
        }
        crate::body::check_position(at)?;
        let mesh = self.mesh(DISPLAY_TOLERANCE);
        let (shapes, gap) =
            nearest(&mesh, element, at).ok_or_else(|| bad("the body has no such part"))?;
        if gap > reach {
            return Err(crate::faces::lost());
        }
        if element == Element::Face
            && let Some(distance) = self.straight(at, by, reach)
        {
            return self.offset_faces(&[at], distance, reach);
        }
        let facets = match &self.shape {
            Shape::Faceted(f) => f.clone(),
            Shape::Exact(_) => match &self.meshed_beside(self)?.shape {
                Shape::Faceted(f) => f.clone(),
                Shape::Exact(_) => return Err(bad("the body could not be meshed")),
            },
        };
        let body = Body {
            shown: Default::default(),
            shape: Shape::Faceted(carried(facets, element, &shapes, by)?),
        };
        body.check_extent()?;
        Ok(body)
    }

    /// How far along its normal a move takes the flat face at `at` of an
    /// exact body, when it moves it straight out or in.
    fn straight(&self, at: [f64; 3], by: [f64; 3], reach: f64) -> Option<f64> {
        if !self.is_exact() {
            return None;
        }
        let (k, gap) = self.face_near(at)?;
        if gap > reach {
            return None;
        }
        let Measure::Face {
            shape: FaceShape::Plane { normal, .. },
            ..
        } = self.measure(crate::measure::Element::Face(k)).ok()?.measure
        else {
            return None;
        };
        let along: f64 = (0..3).map(|i| by[i] * normal[i]).sum();
        let aside: f64 = (0..3)
            .map(|i| (by[i] - along * normal[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        (aside < 1e-6 && along.abs() > 1e-6).then_some(along)
    }
}

/// `facets` with the points lying on the element moved by `by`.
fn carried(
    mut facets: Facets,
    element: Element,
    shapes: &[[[f64; 3]; 3]],
    by: [f64; 3],
) -> Result<Facets> {
    let (lo, hi) = facets.bounds();
    let size = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt();
    // The body's mesh and the one shown differ by no more than this.
    let near = (2.0 * DISPLAY_TOLERANCE).max(size * 1e-6);
    let off = |p: [f64; 3]| {
        shapes
            .iter()
            .map(|&[a, b, c]| distance(p, a, b, c))
            .fold(f64::INFINITY, f64::min)
    };
    let mut moved: Vec<usize> = Vec::new();
    if element == Element::Vertex {
        let closest = (0..facets.positions.len())
            .min_by(|&a, &b| off(facets.positions[a]).total_cmp(&off(facets.positions[b])));
        moved.extend(closest.filter(|&i| off(facets.positions[i]) <= near));
    } else {
        moved.extend((0..facets.positions.len()).filter(|&i| off(facets.positions[i]) <= near));
    }
    if moved.is_empty() {
        return Err(crate::faces::lost());
    }
    for i in moved {
        let p = &mut facets.positions[i];
        *p = [0, 1, 2].map(|k| p[k] + by[k]);
    }
    facets.check()?;
    if facets.mass_properties().volume <= 0.0 {
        return Err(CoreError::new(
            ErrorKind::InvalidResult,
            "the move turns the body inside out",
        ));
    }
    Ok(facets)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::body::Primitive;

    fn cube() -> Body {
        Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap()
    }

    fn volume(body: &Body) -> f64 {
        body.mass_properties(0.01).volume
    }

    /// The box of the body and the corners nearest its far top corner.
    fn top(body: &Body) -> [f64; 3] {
        body.mass_properties(0.01).max
    }

    #[test]
    fn a_face_moved_straight_stays_exact_and_aside_shears_the_body() {
        // The base of the box stands on the grid: its top is at z = 10.
        let body = cube();
        let (lo, hi) = (body.mass_properties(0.01).min, top(&body));
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2]];
        let up = body
            .move_element(Element::Face, middle, [0.0, 0.0, 5.0], 0.1)
            .unwrap();
        assert!(up.is_exact());
        assert!((volume(&up) - 1500.0).abs() < 0.1, "{}", volume(&up));
        let sheared = body
            .move_element(Element::Face, middle, [3.0, 0.0, 0.0], 0.1)
            .unwrap();
        assert!(!sheared.is_exact());
        assert!((volume(&sheared) - 1000.0).abs() < 0.1);
        assert!((top(&sheared)[0] - hi[0] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn an_edge_and_a_corner_are_carried_with_what_touches_them() {
        let body = cube();
        let (lo, hi) = (body.mass_properties(0.01).min, top(&body));
        // The top edge along Y at the far X.
        let edge = [hi[0], (lo[1] + hi[1]) / 2.0, hi[2]];
        let wedge = body
            .move_element(Element::Edge, edge, [4.0, 0.0, 0.0], 0.1)
            .unwrap();
        // The side becomes a slope: half of 4 by 10 by 10 more.
        assert!((volume(&wedge) - 1200.0).abs() < 0.1, "{}", volume(&wedge));
        let pulled = body
            .move_element(Element::Vertex, hi, [0.0, 0.0, 6.0], 0.1)
            .unwrap();
        assert!(volume(&pulled) > 1000.0);
        assert!((top(&pulled)[2] - hi[2] - 6.0).abs() < 1e-6);
        // Nothing there, and a move to nowhere.
        assert!(
            body.move_element(Element::Vertex, [99.0; 3], [1.0; 3], 0.1)
                .is_err()
        );
        assert!(
            body.move_element(Element::Face, edge, [0.0; 3], 0.1)
                .is_err()
        );
    }
}
