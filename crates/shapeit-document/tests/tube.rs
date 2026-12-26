#![allow(clippy::unwrap_used, clippy::panic)]
//! A tube follows the path drawn, smooth curves and all.

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::regen::Model;
use shapeit_document::{Document, StepId};

fn with(document: &mut Document, name: &str, args: serde_json::Value) {
    let c = command(document, name, &args).unwrap();
    apply(document, c);
}

fn volume(document: &Document, body: u64) -> f64 {
    let mut model = Model::new();
    model.rebuild_all(document);
    assert_eq!(model.errors(), vec![]);
    model.bodies()[&StepId(body)].mass_properties(0.01).volume
}

#[test]
fn a_tube_runs_along_a_spline_with_its_wall() {
    let mut d = Document::default();
    with(&mut d, "sketch.new", json!({ "plane": "xz" }));
    with(
        &mut d,
        "sketch.spline",
        json!({ "sketch": "s1", "points": [[0, 0], [60, 30], [120, -10], [180, 20]] }),
    );
    let mut rod = d.clone();
    with(
        &mut rod,
        "model.tube",
        json!({ "path": "s1", "diameter": 20 }),
    );
    with(
        &mut d,
        "model.tube",
        json!({ "path": "s1", "diameter": 20, "wall": 2 }),
    );
    let (solid, hollow) = (volume(&rod, 2), volume(&d, 2));
    // Longer than the straight 180 mm between its ends.
    let length = solid / (std::f64::consts::PI * 100.0);
    assert!(length > 190.0 && length < 260.0, "{length}");
    // A ring of 2 mm in 20 mm is 36 % of the disc.
    assert!((hollow / solid - 0.36).abs() < 0.02, "{}", hollow / solid);
    assert!(
        command(
            &d,
            "model.tube",
            &json!({ "path": "s1", "diameter": 4, "wall": 2 })
        )
        .is_err()
    );
}

#[test]
fn links_of_a_chain_stand_along_a_path_and_follow_the_first() {
    let mut d = Document::default();
    with(
        &mut d,
        "model.box",
        json!({ "size": [8, 5, 1.5], "at": [-4, -2.5, -0.75] }),
    );
    with(&mut d, "sketch.new", json!({ "plane": "xy" }));
    with(
        &mut d,
        "sketch.spline",
        json!({ "sketch": "s2", "points": [[0, 0], [60, 20], [120, 0]] }),
    );
    with(
        &mut d,
        "model.pattern_path",
        json!({ "body": "b1", "path": "s2", "count": 12, "turn": 90 }),
    );
    assert!((volume(&d, 1) - 12.0 * 60.0).abs() < 1.0);
    // The first link changed: every link changes with it.
    if let shapeit_document::Operation::Primitive { primitive, .. } = &mut d.steps[0].operation {
        *primitive = shapeit_core::Primitive::Box {
            size: [8.0, 5.0, 3.0],
        };
    }
    assert!((volume(&d, 1) - 12.0 * 120.0).abs() < 2.0);
}
