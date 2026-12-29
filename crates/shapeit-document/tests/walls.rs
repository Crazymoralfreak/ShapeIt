//! Walls that meet are cut to each other, so a corner has no notch and no
//! wall runs into another.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use shapeit_document::commands::command;
use shapeit_document::model::{Document, StepId};
use shapeit_document::regen::Model;

fn wall(d: &mut Document, from: [f64; 2], to: [f64; 2], thickness: f64) -> StepId {
    let args = json!({
        "from": [from[0], from[1], 0], "to": [to[0], to[1], 0],
        "height": 1000, "thickness": thickness
    });
    let operation = command(d, "bim.wall", &args).unwrap().operation;
    d.push(operation)
}

/// The corners of the box round the body's mesh.
fn extent(model: &Model, id: StepId) -> ([f32; 3], [f32; 3]) {
    let mesh = model.bodies()[&id].mesh(0.1);
    let fold = |f: fn(f32, f32) -> f32, start: f32| {
        std::array::from_fn(|i| mesh.positions.iter().map(|p| p[i]).fold(start, f))
    };
    (fold(f32::min, f32::MAX), fold(f32::max, f32::MIN))
}

/// The volume of a wall in litres.
fn volume(model: &Model, id: StepId) -> f64 {
    model.bodies()[&id].mass_properties(0.5).volume / 1e6
}

#[test]
fn a_corner_is_mitred_when_the_second_wall_comes() {
    let mut d = Document::default();
    let a = wall(&mut d, [0.0, 0.0], [4000.0, 0.0], 200.0);
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!((volume(&model, a) - 800.0).abs() < 0.01);
    // The first wall is built anew once the second meets it.
    let b = wall(&mut d, [4000.0, 0.0], [4000.0, 3000.0], 200.0);
    model.rebuild_all(&d);
    assert!(model.states().iter().all(|s| s.error.is_none()));
    // Each keeps its length along the middle: together the whole corner.
    assert!((volume(&model, a) - 800.0).abs() < 0.01);
    assert!((volume(&model, b) - 600.0).abs() < 0.01);
    let (_, high) = extent(&model, a);
    assert!(
        (high[0] - 4100.0).abs() < 0.1,
        "{high:?} reaches the outer face"
    );
    let (low, _) = extent(&model, b);
    assert!((low[1] + 100.0).abs() < 0.1, "{low:?}");
    // Taken away again, the first is square once more.
    d.steps.pop();
    model.rebuild_all(&d);
    let (_, high) = extent(&model, a);
    assert!((high[0] - 4000.0).abs() < 0.1, "{high:?}");
}

#[test]
fn corners_of_other_thicknesses_and_angles_do_not_overlap() {
    for (end, thickness) in [([4000.0, 3000.0], 400.0), ([6000.0, 2000.0], 120.0)] {
        let mut d = Document::default();
        let a = wall(&mut d, [0.0, 0.0], [4000.0, 0.0], 200.0);
        let b = wall(&mut d, end, [4000.0, 0.0], thickness);
        let mut model = Model::new();
        model.rebuild_all(&d);
        let bodies = model.bodies();
        let both = bodies[&a].boolean(shapeit_core::Boolean::Intersection, &bodies[&b]);
        // Nothing is in both walls.
        if let Ok(both) = both {
            assert!(both.mass_properties(0.5).volume < 1e3);
        }
        let (_, high) = extent(&model, a);
        assert!(high[0] > 4000.0, "the outer corner is filled: {high:?}");
    }
}

#[test]
fn a_partition_stops_at_the_face_of_the_wall_it_meets() {
    let mut d = Document::default();
    let long = wall(&mut d, [0.0, 0.0], [4000.0, 0.0], 300.0);
    let partition = wall(&mut d, [2000.0, 0.0], [2000.0, 2000.0], 100.0);
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!((volume(&model, long) - 1200.0).abs() < 0.01);
    let (low, _) = extent(&model, partition);
    assert!((low[1] - 150.0).abs() < 0.1, "{low:?}");
    assert!((volume(&model, partition) - 185.0).abs() < 0.01);
}
