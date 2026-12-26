//! Faces, edges and vertices are picked by number, and a rebuild may number
//! them anew. Where a part lies says which it is afterwards.

use shapeit_core::mesh::Mesh;
use shapeit_render::glam::DVec3;

use shapeit_document::commands::Part;

/// How far, mm, a part may seem to have moved and still be itself.
const NEAR: f64 = 1e-2;

/// Where a picked part lies.
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    Body,
    /// The middle of the face and the way it looks.
    Face {
        centre: DVec3,
        normal: DVec3,
    },
    /// A point on the edge and the way the edge runs there.
    Edge {
        at: DVec3,
        along: DVec3,
    },
    Vertex(DVec3),
}

fn point(p: [f32; 3]) -> DVec3 {
    DVec3::from_array(p.map(f64::from))
}

pub fn anchor(mesh: &Mesh, part: Part) -> Option<Anchor> {
    match part {
        Part::Body => Some(Anchor::Body),
        Part::Face(k) => (k < mesh.faces.len()).then(|| {
            let face = mesh.face_info(k);
            Anchor::Face {
                centre: DVec3::from_array(face.centre),
                normal: DVec3::from_array(face.normal),
            }
        }),
        Part::Edge(k) => {
            let line = mesh.edge_line(k);
            let at = line.len().checked_sub(1)? / 2;
            let (a, b) = (point(*line.get(at)?), point(*line.get(at + 1)?));
            Some(Anchor::Edge {
                at: (a + b) * 0.5,
                along: (b - a).normalize_or_zero(),
            })
        }
        Part::Vertex(k) => mesh.corners().get(k).map(|p| Anchor::Vertex(point(*p))),
    }
}

/// The part of `mesh` that lies where `anchor` says, if any still does.
pub fn find(mesh: &Mesh, anchor: Anchor) -> Option<Part> {
    match anchor {
        Anchor::Body => Some(Part::Body),
        Anchor::Face { centre, normal } => mesh
            .face_roots()
            .find(|&k| {
                let face = mesh.face_info(k);
                DVec3::from_array(face.centre).distance(centre) < NEAR
                    && DVec3::from_array(face.normal).dot(normal) > 0.999
            })
            .map(Part::Face),
        Anchor::Edge { at, along } => mesh
            .edge_roots()
            .find(|&k| {
                mesh.edge_line(k).windows(2).any(|w| {
                    let (Some(a), Some(b)) = (w.first(), w.get(1)) else {
                        return false;
                    };
                    let (a, b) = (point(*a), point(*b));
                    let d = b - a;
                    let t = ((at - a).dot(d) / d.length_squared().max(f64::MIN_POSITIVE))
                        .clamp(0.0, 1.0);
                    (a + d * t).distance(at) < NEAR && d.normalize_or_zero().dot(along).abs() > 0.99
                })
            })
            .map(Part::Edge),
        Anchor::Vertex(at) => mesh
            .corners()
            .iter()
            .position(|p| point(*p).distance(at) < NEAR)
            .map(Part::Vertex),
    }
}

/// `part` of `old` as it is named in `new`. A body whose faces and edges are
/// as many as before (moved, resized) keeps its numbers.
pub fn follow(old: &Mesh, new: &Mesh, part: Part) -> Option<Part> {
    if old.faces.len() == new.faces.len() && old.edges.len() == new.edges.len() {
        let there = match part {
            Part::Body => true,
            Part::Face(k) => k < new.faces.len() && new.face_root(k) == k,
            Part::Edge(k) => new.edge_root(k) == Some(k),
            Part::Vertex(k) => k < new.corners().len(),
        };
        return there.then_some(part);
    }
    let was = anchor(old, part)?;
    find(new, was).or_else(|| match (part, was) {
        // A face pushed along the way it looks has left its place; it is
        // still the one of that number looking that way.
        (Part::Face(k), Anchor::Face { normal, .. }) => (k < new.faces.len()
            && new.face_root(k) == k
            && DVec3::from_array(new.face_info(k).normal).dot(normal) > 0.999)
            .then_some(part),
        _ => None,
    })
}
