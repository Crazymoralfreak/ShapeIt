//! Places of the bodies that a sketch can be drawn to: the corners, the
//! middles of edges, the centres of circles and faces that lie on its
//! plane.

use shapeit_render::glam::DVec3;
use shapeit_sketch::SketchPlane;
use shapeit_sketch::snap::Reference;

use crate::document::Workspace;

/// How far off the plane still counts as on it, in millimetres.
const ON: f64 = 0.05;

/// The places on `plane`, in the sketch's coordinates. The sketch's origin
/// is one of them.
pub fn on(workspace: &Workspace, plane: &SketchPlane) -> Vec<(Reference, [f64; 2])> {
    let origin = DVec3::from(plane.origin);
    let normal = DVec3::from(plane.normal());
    let mut out = vec![(Reference::Origin, [0.0, 0.0])];
    let mut put = |kind, p: DVec3| {
        if (p - origin).dot(normal).abs() < ON {
            out.push((kind, plane.to_sketch(p.to_array())));
        }
    };
    let wide = |p: [f32; 3]| DVec3::from(p.map(f64::from));
    let document = workspace.document();
    for (id, mesh) in &workspace.built.meshes {
        if document.looks.get(id).is_some_and(|l| l.hidden) {
            continue;
        }
        for corner in mesh.corners() {
            put(Reference::Vertex, wide(corner));
        }
        for k in mesh.edge_roots() {
            let line = mesh.edge_line(k);
            if mesh.edge_closed(k) {
                // A circle's centre is the middle of its points.
                let n = line.len().saturating_sub(1).max(1);
                let sum = line.iter().take(n).fold(DVec3::ZERO, |a, p| a + wide(*p));
                put(Reference::CircleCentre, sum / n as f64);
            } else if let Some(middle) = crate::picking::edge_middle(mesh, k) {
                put(Reference::EdgeMiddle, DVec3::from(middle));
            }
        }
        for k in mesh.face_roots() {
            let (mut area, mut at, mut flat) = (0.0, DVec3::ZERO, true);
            for m in mesh.face_members(k) {
                let info = mesh.face_info(m);
                flat &= info.flat;
                area += info.area;
                at += DVec3::from(info.centre) * info.area;
            }
            if flat && area > 0.0 {
                put(Reference::FaceCentre, at / area);
            }
        }
    }
    out
}
