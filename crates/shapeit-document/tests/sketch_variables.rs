#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_document::{Document, Operation};

fn run(document: &mut Document, name: &str, args: Value) -> Value {
    let command = shapeit_document::commands::command(document, name, &args).unwrap();
    let details = command.details.clone();
    shapeit_document::commands::apply(document, command);
    details
}

fn length(document: &Document) -> (f64, f64) {
    let Operation::Sketch { sketch } = &document.steps[0].operation else {
        panic!("a sketch");
    };
    let line = sketch.curves[0].geometry.points();
    let (a, b) = (sketch.at(line[0]), sketch.at(line[1]));
    ((b[0] - a[0]).hypot(b[1] - a[1]), sketch.dimensions[0].value)
}

#[test]
fn a_sketch_dimension_follows_its_variable() {
    let mut document = Document::default();
    document.set_variable("width", "40", None).unwrap();
    run(&mut document, "sketch.new", json!({}));
    let added = run(
        &mut document,
        "sketch.line",
        json!({"sketch": "s1", "from": [0, 0], "to": [10, 0]}),
    );
    let line = added["added"]["curves"][0].clone();
    run(
        &mut document,
        "sketch.dimension",
        json!({"sketch": "s1", "measure": {"kind": "length", "line": line}, "value": "width / 2"}),
    );
    assert!((length(&document).0 - 20.0).abs() < 1e-6);
    assert_eq!(document.uses_of("width").len(), 1);

    document.set_variable("width", "60", None).unwrap();
    assert!((length(&document).0 - 30.0).abs() < 1e-6);
    assert!((length(&document).1 - 30.0).abs() < 1e-9);

    document.rename_variable("width", "span").unwrap();
    document.set_variable("span", "80", None).unwrap();
    assert!((length(&document).0 - 40.0).abs() < 1e-6);

    // Without its variable the line stays as it was and the step says why.
    document.delete_variable("span").unwrap();
    assert!((length(&document).0 - 40.0).abs() < 1e-6);
    assert!(document.steps[0].binding_error.is_some());

    let dimension = json!("d1");
    let wrong = shapeit_document::commands::command(
        &document,
        "sketch.set",
        &json!({"sketch": "s1", "dimension": dimension, "value": "nothing"}),
    );
    assert!(wrong.is_err());
}
