//! The model as the drawing takes it (plan phase 11).

use shapeit_drawing::{PartRow, Sheet, Solid, Spec, compose_with};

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

/// What the material column says.
fn material_text(document: &Document, body: crate::model::StepId) -> String {
    let material = document.material_of(body);
    if !material.name.is_empty() {
        material.name.clone()
    } else if material.id == shapeit_materials::DEFAULT {
        "—".to_owned()
    } else {
        material.id.clone()
    }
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
    let mut pulled = pulled_apart(bodies, spec.explode);
    if let Some(z) = spec.plan_at {
        pulled = pulled
            .iter()
            .filter_map(|(id, body)| Some((*id, shapeit_core::building::below(body, z)?)))
            .collect();
    }
    let rows: Vec<PartRow> = if spec.parts_list {
        crate::assembly::bill(document, bodies)
            .into_iter()
            .filter_map(|line| {
                let (min, max) = pulled.get(line.bodies.first()?)?.bounding_box();
                let id = line.bodies[0];
                Some(PartRow {
                    at: std::array::from_fn(|i| (min[i] + max[i]) / 2.0),
                    position: line.position,
                    name: if line.name == crate::commands::body_id(id) {
                        format!("Деталь {}", id.0)
                    } else {
                        line.name
                    },
                    count: line.count,
                    material: material_text(document, id),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    compose_with(&solids(&pulled), spec, (mass > 0.0).then_some(mass), &rows)
}

/// The bodies as the exploded view shows them.
pub fn pulled_apart(bodies: &Bodies, factor: f64) -> Bodies {
    if factor <= 0.0 {
        return bodies.clone();
    }
    let offsets = crate::assembly::explode(bodies, factor);
    bodies
        .iter()
        .map(|(id, body)| {
            let by = offsets.get(id).copied().unwrap_or_default();
            (*id, body.translated(by))
        })
        .collect()
}

/// The assembly instruction (plan Д-16): one page for each part in the
/// order they were made, with everything added so far and the new part
/// numbered.
pub fn instruction(document: &Document, bodies: &Bodies, spec: &Spec) -> Vec<Sheet> {
    let mut page = spec.clone();
    page.views = vec![shapeit_drawing::View::Isometric];
    page.dimensions = false;
    page.hidden = false;
    page.section = false;
    page.notes.clear();
    page.requirements.clear();
    let mut shown = Bodies::new();
    bodies
        .iter()
        .enumerate()
        .map(|(step, (id, body))| {
            shown.insert(*id, body.clone());
            let (min, max) = body.bounding_box();
            let name = document
                .looks
                .get(id)
                .map(|l| l.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Деталь {}", id.0));
            let row = PartRow {
                at: std::array::from_fn(|i| (min[i] + max[i]) / 2.0),
                position: step + 1,
                name,
                count: 1,
                material: material_text(document, *id),
            };
            compose_with(&solids(&shown), &page, None, &[row]).0
        })
        .collect()
}
