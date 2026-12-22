//! Strength and topology optimisation of one body (plan phase 17): the
//! study is kept with the document, an optimised shape becomes a new body.

use shapeit_core::Body;
use shapeit_mesh::Soup;
use shapeit_topopt::{Optimised, Region, Stress, Study, surface};

use crate::cam::part_mesh;
use crate::import::{MeshOptions, mesh_step};
use crate::model::{Operation, StepId};
use crate::regen::Bodies;

fn mesh_of(bodies: &Bodies, id: StepId) -> Result<shapeit_cam::Mesh, String> {
    let body: &Body = bodies.get(&id).ok_or("there is no such body")?;
    let mut one = Bodies::new();
    one.insert(id, body.clone());
    Ok(part_mesh(&one))
}

pub fn analyse(bodies: &Bodies, id: StepId, study: &Study) -> Result<Stress, String> {
    let mesh = mesh_of(bodies, id)?;
    shapeit_topopt::analyse(&mesh.points, &mesh.triangles, study)
}

pub fn optimise(
    bodies: &Bodies,
    id: StepId,
    study: &Study,
    step: &mut dyn FnMut(usize) -> bool,
) -> Result<Optimised, String> {
    let mesh = mesh_of(bodies, id)?;
    shapeit_topopt::optimise(&mesh.points, &mesh.triangles, study, step)
}

/// A CalculiX deck of the same study.
pub fn deck(bodies: &Bodies, id: StepId, study: &Study) -> Result<String, String> {
    let mesh = mesh_of(bodies, id)?;
    shapeit_topopt::deck(&mesh.points, &mesh.triangles, study)
}

/// The optimised shape as a step adding a mesh body.
pub fn result_step(made: &Optimised, name: &str) -> Result<Operation, String> {
    let (points, triangles) = surface(&made.grid, &made.density);
    let options = MeshOptions {
        recognise: false,
        ..MeshOptions::default()
    };
    let soup = Soup { points, triangles };
    mesh_step(name, &soup, &options)
        .map(|made| made.operation)
        .map_err(|e| e.detail)
}

/// The box a face of the body spans, to hold or load it.
pub fn face_region(body: &Body, face: usize) -> Option<Region> {
    let mesh = body.mesh(0.1);
    let &(start, end) = mesh.faces.get(face)?;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for i in mesh.indices.get(3 * start as usize..3 * end as usize)? {
        let p = mesh.positions.get(*i as usize)?;
        for k in 0..3 {
            min[k] = min[k].min(f64::from(p[k]));
            max[k] = max[k].max(f64::from(p[k]));
        }
    }
    min.iter()
        .all(|v| v.is_finite())
        .then_some(Region { min, max })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::Document;
    use crate::regen::Model;
    use shapeit_topopt::Load;

    #[test]
    fn an_optimised_bar_becomes_a_body_of_less_volume() {
        let mut d = Document::default();
        let args = serde_json::json!({"size": [30, 5, 15]});
        d.push(crate::commands::operation(&d, "model.box", &args).unwrap());
        let mut model = Model::new();
        model.rebuild_all(&d);
        let id = d.steps[0].id;
        let end = |x: f64| Region {
            min: [x, -1.0, -1.0],
            max: [x, 6.0, 16.0],
        };
        let study = Study {
            cell: 1.5,
            fixed: vec![end(0.0)],
            loads: vec![Load {
                at: end(30.0),
                force: [0.0, 0.0, -50.0],
            }],
            fraction: 0.5,
            iterations: 15,
            ..Study::default()
        };
        let made = optimise(&model.bodies(), id, &study, &mut |_| true).unwrap();
        let operation = result_step(&made, "lighter").unwrap();
        let added = d.push(operation);
        model.rebuild_all(&d);
        assert!(model.states().iter().all(|s| s.error.is_none()));
        let volume = |id| model.bodies()[&id].mass_properties(0.1).volume;
        let share = volume(added) / volume(id);
        assert!(share > 0.3 && share < 0.7, "{share}");
        assert!(
            deck(&model.bodies(), id, &study)
                .unwrap()
                .contains("*ELEMENT")
        );
        let region = face_region(&model.bodies()[&id], 0).unwrap();
        assert!((0..3).any(|k| (region.max[k] - region.min[k]).abs() < 1e-6));
    }
}
