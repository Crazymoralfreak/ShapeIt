#![allow(clippy::unwrap_used, clippy::panic)]
//! A body fixed as it is keeps its number and its shape, not its history.

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::fix::{NotFixed, fix};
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

/// A block with a boss joined to it and a hole, then moved along with a
/// second block.
fn part() -> Document {
    let mut d = Document::default();
    with(&mut d, "model.box", json!({ "size": [40, 30, 10] }));
    with(
        &mut d,
        "model.cylinder",
        json!({ "radius": 5, "height": 8, "at": [20, 15, 10] }),
    );
    with(
        &mut d,
        "model.union",
        json!({ "target": "b1", "tools": ["b2"] }),
    );
    with(
        &mut d,
        "model.hole",
        json!({ "body": "b1", "at": [8, 8, 10], "diameter": 6 }),
    );
    with(
        &mut d,
        "model.box",
        json!({ "size": [10, 10, 10], "at": [100, 0, 0] }),
    );
    with(
        &mut d,
        "model.move",
        json!({ "bodies": ["b1", "b5"], "offset": [0, 0, 7] }),
    );
    d
}

#[test]
fn the_steps_give_way_to_the_body_and_its_tools_go_with_them() {
    let d = part();
    let before = built(&d);
    let fixed = fix(&d, StepId(1), &before.bodies()[&StepId(1)]).unwrap();
    // The other block, the move of it alone, and the fixed body.
    assert_eq!(fixed.steps.len(), 3);
    let after = built(&fixed);
    assert_eq!(after.bodies().len(), 2);
    assert!((volume(&after, 1) - volume(&before, 1)).abs() < 1e-3);
    assert!((volume(&after, 5) - 1000.0).abs() < 1e-3);
    for body in [1, 5] {
        let (a, b) = (
            before.bodies()[&StepId(body)].bounding_box(),
            after.bodies()[&StepId(body)].bounding_box(),
        );
        assert!((0..3).all(|i| (a.0[i] - b.0[i]).abs() < 0.2), "{a:?} {b:?}");
    }
    // Saved and read again, and still to be worked on.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fixed.shapeit");
    file::save(&fixed, &path).unwrap();
    let mut again = file::load(&path).unwrap();
    assert_eq!(again, fixed);
    with(
        &mut again,
        "model.move",
        json!({ "bodies": ["b1"], "offset": [1, 0, 0] }),
    );
    built(&again);
}

#[test]
fn a_body_another_step_took_on_the_way_is_not_fixed() {
    let mut d = part();
    with(
        &mut d,
        "model.copy",
        json!({ "body": "b1", "offset": [0, 100, 0] }),
    );
    // Taken after its last change: nothing stands in the way.
    let model = built(&d);
    let fixed = fix(&d, StepId(1), &model.bodies()[&StepId(1)]).unwrap();
    assert!((volume(&built(&fixed), 7) - volume(&model, 7)).abs() < 1e-3);
    // Changed after being taken: the copy was of what it was then.
    with(
        &mut d,
        "model.move",
        json!({ "bodies": ["b1"], "offset": [0, 0, 1] }),
    );
    let model = built(&d);
    assert_eq!(
        fix(&d, StepId(1), &model.bodies()[&StepId(1)]),
        Err(NotFixed::Used(7))
    );
}
