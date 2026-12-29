#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_core::Primitive;
use shapeit_document::{Document, Model, Operation, StepId};

fn run(document: &mut Document, name: &str, args: Value) {
    let command = shapeit_document::commands::command(document, name, &args).unwrap();
    shapeit_document::commands::apply(document, command);
}

#[test]
fn a_plane_above_a_face_and_its_sketch_go_with_the_face() {
    let mut document = Document::default();
    run(&mut document, "model.box", json!({"size": [20, 20, 10]}));
    // 5 mm above the top.
    run(
        &mut document,
        "model.plane",
        json!({"how": "point_normal", "origin": [10, 10, 10], "normal": [0, 0, 1],
               "face": "b1.f1", "distance": 5}),
    );
    run(&mut document, "sketch.new", json!({"plane": "d2"}));
    let mut model = Model::new();
    model.rebuild_all(&document);
    assert!(model.planes().is_empty(), "nothing has moved yet");
    // The box grows by 8: the plane and the sketch on it follow.
    let Operation::Primitive { primitive, .. } = &mut document.steps[0].operation else {
        panic!("the box");
    };
    *primitive = Primitive::Box {
        size: [20.0, 20.0, 18.0],
    };
    model.rebuild_all(&document);
    let planes = model.planes();
    assert!(
        (planes[&StepId(2)].origin[2] - 23.0).abs() < 1e-6,
        "{planes:?}"
    );
    assert!(
        (planes[&StepId(3)].origin[2] - 23.0).abs() < 1e-6,
        "{planes:?}"
    );
}
