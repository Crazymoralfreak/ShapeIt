//! What changed between two meshes of a body, face by face.
//!
//! Faces are matched by where they are: the same centre, normal, area and
//! bounds, within a tolerance. A face of the new mesh with no match is new
//! or changed; a face of the old one with no match is gone. Until faces
//! have stable references (phase 5) this is how a proposal shows what it
//! does, and it does not depend on how the kernel numbered the faces.

use crate::mesh::{FaceInfo, Mesh};

/// Faces that differ between two meshes of a body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Faces of the new mesh that are new: nothing of the old one lies on
    /// the same surface.
    pub added: Vec<usize>,
    /// Faces of the new mesh that replace an old face on the same surface
    /// (the top of a block with a hole through it now).
    pub changed: Vec<usize>,
    /// Faces of the old mesh that are gone or changed.
    pub removed: Vec<usize>,
}

impl Comparison {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty()
    }
}

/// `a` and `b` lie on one surface: the same plane, or for curved faces the
/// same direction and overlapping bounds.
fn same_surface(a: &FaceInfo, b: &FaceInfo, tolerance: f64) -> bool {
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    if a.flat != b.flat || dot(a.normal, b.normal) < 1.0 - 1e-4 {
        return false;
    }
    if a.flat {
        (dot(a.normal, a.centre) - dot(b.normal, b.centre)).abs() <= tolerance
    } else {
        (0..3).all(|i| a.min[i] <= b.max[i] + tolerance && b.min[i] <= a.max[i] + tolerance)
    }
}

/// The tolerance for comparing faces of meshes this size, in millimetres.
pub fn tolerance(size: f64) -> f64 {
    (size * 1e-4).max(0.01)
}

fn same(a: &FaceInfo, b: &FaceInfo, tolerance: f64) -> bool {
    let near = |p: [f64; 3], q: [f64; 3]| (0..3).all(|i| (p[i] - q[i]).abs() <= tolerance);
    let turn: f64 = (0..3).map(|i| a.normal[i] * b.normal[i]).sum();
    a.flat == b.flat
        && turn >= 1.0 - 1e-4
        && (a.area - b.area).abs() <= (a.area.max(b.area) * 5e-3).max(tolerance * tolerance)
        && near(a.centre, b.centre)
        && near(a.min, b.min)
        && near(a.max, b.max)
}

/// The faces that differ between `before` and `after`.
pub fn faces(before: &Mesh, after: &Mesh, tolerance: f64) -> Comparison {
    let old: Vec<FaceInfo> = (0..before.faces.len())
        .map(|k| before.face_info(k))
        .collect();
    let new: Vec<FaceInfo> = (0..after.faces.len()).map(|k| after.face_info(k)).collect();
    let mut matched = vec![false; old.len()];
    let mut added = Vec::new();
    for face in &new {
        match old
            .iter()
            .enumerate()
            .find(|(k, o)| !matched[*k] && same(o, face, tolerance))
        {
            Some((k, _)) => matched[k] = true,
            None => added.push(face.index),
        }
    }
    let removed: Vec<usize> = matched
        .iter()
        .enumerate()
        .filter(|(_, m)| !**m)
        .map(|(k, _)| k)
        .collect();
    let (changed, added) = added.into_iter().partition(|&k| {
        removed
            .iter()
            .any(|&r| same_surface(&old[r], &new[k], tolerance))
    });
    Comparison {
        added,
        changed,
        removed,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Body, Boolean, Primitive};

    fn mesh(body: &Body) -> Mesh {
        body.mesh(0.05)
    }

    #[test]
    fn the_same_body_has_no_changes() {
        let body = Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        assert!(faces(&mesh(&body), &mesh(&body), tolerance(10.0)).is_empty());
    }

    #[test]
    fn a_hole_adds_its_wall_and_changes_the_faces_it_goes_through() {
        let block = Primitive::Box {
            size: [20.0, 20.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let pin = Primitive::Cylinder {
            radius: 3.0,
            height: 30.0,
        }
        .build([10.0, 10.0, -10.0])
        .unwrap();
        let holed = block.boolean(Boolean::Difference, &pin).unwrap();
        let diff = faces(&mesh(&block), &mesh(&holed), tolerance(20.0));
        // Top and bottom changed; the four sides did not.
        assert_eq!(diff.removed.len(), 2, "{diff:?}");
        assert_eq!(diff.changed.len(), 2, "{diff:?}");
        // The wall of the hole is new (one or more faces).
        assert!(!diff.added.is_empty(), "{diff:?}");
    }

    #[test]
    fn a_moved_body_changes_everywhere() {
        let a = Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let b = Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build([1.0, 0.0, 0.0])
        .unwrap();
        let diff = faces(&mesh(&a), &mesh(&b), tolerance(10.0));
        // The two sides along x moved; so did the bounds of the other four,
        // which stay on their planes: changed, not new.
        assert_eq!(diff.removed.len(), 6);
        assert_eq!(diff.changed.len(), 4, "{diff:?}");
        assert_eq!(diff.added.len(), 2, "{diff:?}");
    }
}
