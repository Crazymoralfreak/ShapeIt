#![allow(clippy::unwrap_used, clippy::panic)]
//! Linked copies keep the shape of their original, each in its own place.

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::regen::Model;
use shapeit_document::{Document, StepId, file};

fn with(document: &mut Document, name: &str, args: serde_json::Value) {
    let c = command(document, name, &args).unwrap();
    apply(document, c);
}

fn built(document: &Document) -> Model {
    let mut model = Model::new();
    model.rebuild_all(document);
    assert_eq!(model.errors(), vec![]);
    model
}

fn volume(model: &Model, body: u64) -> f64 {
    model.bodies()[&StepId(body)].mass_properties(0.01).volume
}

fn low(model: &Model, body: u64) -> [f64; 3] {
    model.bodies()[&StepId(body)].bounding_box().0
}

fn near(a: [f64; 3], b: [f64; 3]) {
    assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.2), "{a:?} {b:?}");
}

/// A block and a linked copy of it 100 along X.
fn pair() -> Document {
    let mut d = Document::default();
    with(&mut d, "model.box", json!({ "size": [20, 20, 10] }));
    with(
        &mut d,
        "model.copy",
        json!({ "body": "b1", "offset": [100, 0, 0], "linked": true }),
    );
    d
}

fn drill(d: &mut Document, body: &str, x: f64) {
    with(
        d,
        "model.hole",
        json!({ "body": body, "at": [x, 10, 10], "diameter": 6 }),
    );
}

#[test]
fn a_change_of_the_original_shows_in_the_copy() {
    let mut d = pair();
    drill(&mut d, "b1", 10.0);
    let model = built(&d);
    assert!(volume(&model, 2) < 3999.0);
    assert!((volume(&model, 2) - volume(&model, 1)).abs() < 1e-6);
    near(low(&model, 2), [100.0, 0.0, 0.0]);
    assert_eq!(model.links().get(&StepId(2)), Some(&StepId(1)));
}

#[test]
fn moving_either_leaves_the_other_and_keeps_the_link() {
    let mut d = pair();
    with(
        &mut d,
        "model.move",
        json!({ "bodies": ["b1"], "offset": [0, 50, 0] }),
    );
    with(
        &mut d,
        "model.move",
        json!({ "bodies": ["b2"], "offset": [0, 0, 30] }),
    );
    with(
        &mut d,
        "model.rotate",
        json!({ "bodies": ["b1"], "about": [0, 50, 0], "degrees": 90 }),
    );
    drill(&mut d, "b1", -10.0);
    // The drill point is on the turned original.
    d.steps.pop();
    with(
        &mut d,
        "model.hole",
        json!({ "body": "b1", "at": [-10, 60, 10], "diameter": 6 }),
    );
    let model = built(&d);
    near(low(&model, 2), [100.0, 0.0, 30.0]);
    near(low(&model, 1), [-20.0, 50.0, 0.0]);
    assert!((volume(&model, 2) - volume(&model, 1)).abs() < 1e-6);
}

#[test]
fn a_copy_that_is_worked_is_its_own_body_from_then_on() {
    let mut d = pair();
    drill(&mut d, "b2", 110.0);
    let own = volume(&built(&d), 2);
    with(
        &mut d,
        "model.hole",
        json!({ "body": "b1", "at": [5, 5, 10], "diameter": 3 }),
    );
    let model = built(&d);
    assert!((volume(&model, 2) - own).abs() < 1e-6);
    assert!(model.links().is_empty());
}

#[test]
fn a_copy_of_a_copy_follows_too_and_an_ordinary_copy_does_not() {
    let mut d = pair();
    with(
        &mut d,
        "model.copy",
        json!({ "body": "b2", "offset": [100, 0, 0], "linked": true }),
    );
    with(
        &mut d,
        "model.copy",
        json!({ "body": "b1", "offset": [0, 100, 0] }),
    );
    drill(&mut d, "b1", 10.0);
    let model = built(&d);
    assert!((volume(&model, 3) - volume(&model, 1)).abs() < 1e-6);
    near(low(&model, 3), [200.0, 0.0, 0.0]);
    assert!((volume(&model, 4) - 4000.0).abs() < 1e-6);
}

#[test]
fn deleting_the_original_leaves_the_copy() {
    let mut d = pair();
    with(&mut d, "edit.delete", json!({ "bodies": ["b1"] }));
    let model = built(&d);
    assert!((volume(&model, 2) - 4000.0).abs() < 1e-6);
    assert!(model.links().is_empty());
}

#[test]
fn a_saved_model_keeps_the_links() {
    let mut d = pair();
    drill(&mut d, "b1", 10.0);
    let model = built(&d);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pair.shapeit");
    let stored = model.snapshot(&d).unwrap();
    file::save_with(&d, Some(&stored), &path).unwrap();
    let cache = file::load_cache(&path).unwrap();
    let mut again = Model::new();
    assert_eq!(again.restore(&d, &cache), d.steps.len());
    assert_eq!(again.links(), model.links());
    assert!((volume(&again, 2) - volume(&model, 2)).abs() < 1e-6);
    near(low(&again, 2), [100.0, 0.0, 0.0]);
    // And goes on following.
    with(
        &mut d,
        "model.hole",
        json!({ "body": "b1", "at": [4, 4, 10], "diameter": 3 }),
    );
    again.rebuild_all(&d);
    assert!((volume(&again, 2) - volume(&again, 1)).abs() < 1e-6);
}

#[test]
fn a_mated_copy_stays_where_it_was_put_and_goes_on_following() {
    let mut d = pair();
    with(
        &mut d,
        "model.box",
        json!({ "size": [40, 40, 10], "at": [0, 100, 0] }),
    );
    // The bottom of the copy onto the top of the third body.
    with(
        &mut d,
        "assembly.mate",
        json!({ "bodies": ["b2"], "mates": [
            { "kind": "coincident", "at": [110, 10, 0], "to": "b3", "to_at": [20, 120, 10] }
        ]}),
    );
    let placed = low(&built(&d), 2);
    assert!((placed[2] - 10.0).abs() < 0.2, "{placed:?}");
    with(
        &mut d,
        "model.hole",
        json!({ "body": "b1", "at": [10, 10, 10], "diameter": 6 }),
    );
    let model = built(&d);
    near(low(&model, 2), placed);
    assert!((volume(&model, 2) - volume(&model, 1)).abs() < 1e-6);
}
