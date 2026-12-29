#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_document::{Document, Model};
use shapeit_drawing::{View, project};

fn run(document: &mut Document, name: &str, args: Value) {
    let command = shapeit_document::commands::command(document, name, &args).unwrap();
    shapeit_document::commands::apply(document, command);
}

fn top(document: &Document) -> shapeit_drawing::project::Projected {
    let mut model = Model::new();
    model.rebuild_all(document);
    let solids = shapeit_document::drawing::solids(&model.bodies());
    project(&solids, View::Top, None)
}

#[test]
fn a_hole_cut_in_a_box_is_a_circle_of_the_drawing() {
    let mut document = Document::default();
    run(&mut document, "model.box", json!({"size": [40, 30, 10]}));
    run(
        &mut document,
        "model.hole",
        json!({"body": "b1", "at": [10, 10, 10], "diameter": 8}),
    );
    let view = top(&document);
    let [(centre, radius)] = view.circles.as_slice() else {
        panic!("one circle: {:?}", view.circles);
    };
    assert!((radius - 4.0).abs() < 0.05, "{radius}");
    assert!(
        (centre[0] - 10.0).abs() < 0.05 && (centre[1] - 10.0).abs() < 0.05,
        "{centre:?}"
    );
}

#[test]
fn a_rounded_corner_is_an_arc_with_its_radius() {
    let mut document = Document::default();
    run(&mut document, "sketch.new", json!({}));
    for (name, args) in [
        ("sketch.line", json!({"from": [0, 0], "to": [30, 0]})),
        ("sketch.line", json!({"from": [30, 0], "to": [30, 14]})),
        (
            "sketch.arc",
            json!({"start": [30, 14], "through": [28.2426, 18.2426], "end": [24, 20]}),
        ),
        ("sketch.line", json!({"from": [24, 20], "to": [0, 20]})),
        ("sketch.line", json!({"from": [0, 20], "to": [0, 0]})),
    ] {
        let mut args = args;
        args["sketch"] = json!("s1");
        run(&mut document, name, args);
    }
    run(
        &mut document,
        "model.extrude",
        json!({"sketch": "s1", "distance": 5}),
    );
    let view = top(&document);
    assert!(
        view.arcs.iter().any(|a| (a.1 - 6.0).abs() < 0.05),
        "{:?}",
        view.arcs
    );
}
