#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_document::{Document, Operation};
use shapeit_sketch::{PlaneSource, Sketch};

fn run(document: &mut Document, name: &str, args: Value) -> Value {
    let command = shapeit_document::commands::command(document, name, &args).unwrap();
    let details = command.details.clone();
    shapeit_document::commands::apply(document, command);
    details
}

fn sketch(document: &Document) -> &Sketch {
    let Operation::Sketch { sketch } = &document.steps[0].operation else {
        panic!("a sketch");
    };
    sketch
}

/// Width and height of all the points together.
fn size(document: &Document) -> (f64, f64) {
    let points = &sketch(document).points;
    let span = |i: usize| {
        let all = points.iter().map(|p| p.at[i]);
        all.clone().fold(f64::NEG_INFINITY, f64::max) - all.fold(f64::INFINITY, f64::min)
    };
    (span(0), span(1))
}

#[test]
fn a_rectangle_is_turned_scaled_and_laid_on_another_plane() {
    let mut document = Document::default();
    run(&mut document, "sketch.new", json!({}));
    let made = run(
        &mut document,
        "sketch.rectangle",
        json!({"sketch": "s1", "corner": [0, 0], "opposite": [20, 10]}),
    );
    let curves = made["added"]["curves"].clone();
    run(
        &mut document,
        "sketch.transform",
        json!({"sketch": "s1", "curves": curves, "degrees": 90, "factor": 2}),
    );
    let (w, h) = size(&document);
    assert!(
        (w - 20.0).abs() < 1e-6 && (h - 40.0).abs() < 1e-6,
        "{w} {h}"
    );
    // Turned by a slant, it keeps its sides square to one another.
    run(
        &mut document,
        "sketch.transform",
        json!({"sketch": "s1", "curves": curves, "degrees": 30, "move": [5, 0]}),
    );
    let (w, h) = size(&document);
    assert!(w > 20.0 && h < 45.0, "{w} {h}");
    run(
        &mut document,
        "sketch.plane",
        json!({"sketch": "s1", "plane": "yz"}),
    );
    assert_eq!(sketch(&document).plane.source, PlaneSource::Yz);
}

#[test]
fn an_extrusion_follows_its_circle_when_it_is_moved() {
    let mut document = Document::default();
    run(&mut document, "sketch.new", json!({}));
    let made = run(
        &mut document,
        "sketch.circle",
        json!({"sketch": "s1", "center": [0, 0], "radius": 5}),
    );
    run(
        &mut document,
        "model.extrude",
        json!({"sketch": "s1", "regions": [[0, 0]], "distance": 10}),
    );
    // Far enough that the point it was chosen by is left outside.
    run(
        &mut document,
        "sketch.transform",
        json!({"sketch": "s1", "curves": made["added"]["curves"], "move": [30, 0]}),
    );
    let Operation::Extrude { regions, .. } = &document.steps[1].operation else {
        panic!("an extrusion");
    };
    let [at] = regions.as_slice() else {
        panic!("one region: {regions:?}");
    };
    assert!((at[0] - 30.0).abs() < 5.0 && at[1].abs() < 5.0, "{at:?}");
}
