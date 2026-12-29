#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_document::commands::{apply, command};
use shapeit_document::{Document, Model};

fn run(document: &mut Document, name: &str, args: Value) {
    let made = command(document, name, &args).unwrap();
    apply(document, made);
}

fn volume(document: &Document) -> (usize, f64) {
    let mut model = Model::new();
    model.rebuild_all(document);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let bodies = model.bodies();
    let total = bodies
        .values()
        .map(|b| b.mass_properties(0.01).volume)
        .sum();
    (bodies.len(), total)
}

#[test]
fn text_is_drawn_as_outlines_and_an_o_keeps_its_hole() {
    let mut document = Document::new();
    run(&mut document, "sketch.new", json!({}));
    run(
        &mut document,
        "sketch.text",
        json!({"sketch": "s1", "at": [0, 0], "text": "О", "height": 20}),
    );
    run(
        &mut document,
        "model.extrude",
        json!({"sketch": "s1", "distance": 2}),
    );
    let (bodies, solid) = volume(&document);
    assert_eq!(bodies, 1);
    // A ring some 20 high: far less than a filled oval (about 600 mm³).
    assert!(solid > 80.0 && solid < 350.0, "{solid}");
}

#[test]
fn a_word_in_cyrillic_and_latin_extrudes() {
    let mut document = Document::new();
    run(&mut document, "sketch.new", json!({}));
    run(
        &mut document,
        "sketch.text",
        json!({"sketch": "s1", "at": [0, 0], "text": "Ось A8", "height": 10}),
    );
    run(
        &mut document,
        "model.extrude",
        json!({"sketch": "s1", "distance": 1}),
    );
    let (_, solid) = volume(&document);
    assert!(solid > 20.0, "{solid}");
}
