//! The model as the drawing takes it (plan phase 11).

use shapeit_drawing::{Sheet, Solid, Spec, compose};

use crate::model::Document;
use crate::regen::Bodies;

/// Tolerance of the mesh the views are made from, mm.
const TOLERANCE: f64 = 0.02;

pub fn solids(bodies: &Bodies) -> Vec<Solid> {
    let wide = |p: [f32; 3]| p.map(f64::from);
    bodies
        .values()
        .map(|body| {
            let mesh = body.mesh(TOLERANCE);
            Solid {
                points: mesh.positions.iter().map(|p| wide(*p)).collect(),
                triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
                edges: mesh
                    .edges
                    .iter()
                    .map(|e| e.iter().map(|p| wide(*p)).collect())
                    .collect(),
            }
        })
        .collect()
}

/// The sheet of the built `bodies` of `document` and the scale of its
/// views; the mass comes from the bodies' materials.
pub fn sheet(document: &Document, bodies: &Bodies, spec: &Spec) -> (Sheet, f64) {
    let mass: f64 = bodies
        .iter()
        .map(|(id, body)| {
            let volume = body.mass_properties(0.01).volume;
            document.material_of(*id).mass(volume)
        })
        .sum();
    compose(&solids(bodies), spec, (mass > 0.0).then_some(mass))
}
