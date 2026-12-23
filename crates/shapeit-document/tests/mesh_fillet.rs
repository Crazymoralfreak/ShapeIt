#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_document::{Document, Model, commands};

fn run(document: &mut Document, name: &str, args: Value) {
    let command = commands::command(document, name, &args).unwrap();
    commands::apply(document, command);
}

/// The bushing of the report: two coaxial cylinders joined at their bases
/// (which the kernel makes a mesh of) with a bore through both.
fn bushing() -> Document {
    let mut d = Document::default();
    run(
        &mut d,
        "model.cylinder",
        json!({"radius": 12, "height": 20}),
    );
    run(
        &mut d,
        "model.cylinder",
        json!({"radius": 9, "height": 30, "at": [0, 0, -5]}),
    );
    run(&mut d, "model.cylinder", json!({"radius": 18, "height": 4}));
    run(
        &mut d,
        "model.union",
        json!({"target": "b1", "tools": ["b3"]}),
    );
    run(
        &mut d,
        "model.subtract",
        json!({"target": "b1", "tools": ["b2"]}),
    );
    d
}

fn volume(document: &Document) -> f64 {
    let mut model = Model::new();
    model.rebuild_all(document);
    let failed: Vec<_> = model
        .states()
        .iter()
        .filter(|s| format!("{s:?}").contains("Failed"))
        .map(|s| format!("{s:?}"))
        .collect();
    assert!(failed.is_empty(), "{failed:?}");
    model
        .bodies()
        .iter()
        .next()
        .unwrap()
        .1
        .mass_properties(0.005)
        .volume
}

/// What a bevel of `s` takes off (or adds to) a circle of radius `r`: a
/// right triangle turned round, its middle a third of `s` off the circle.
fn ring(r: f64, s: f64, outward: f64) -> f64 {
    s * s / 2.0 * std::f64::consts::TAU * (r + outward * s / 3.0)
}

fn close(got: f64, expected: f64) {
    assert!(
        (got - expected).abs() < expected.abs() * 0.08 + 0.5,
        "{got} where {expected} was expected"
    );
}

#[test]
fn the_rim_of_a_bore_is_bevelled_and_rounded_on_a_mesh_body() {
    let plain = bushing();
    let before = volume(&plain);
    for (name, size, expected) in [
        ("model.chamfer", 2.0, ring(9.0, 2.0, 1.0)),
        // A quarter circle leaves 1 - pi/4 of the square.
        (
            "model.fillet",
            2.0,
            4.0 * (1.0 - std::f64::consts::FRAC_PI_4) * std::f64::consts::TAU * 9.45,
        ),
    ] {
        let mut d = plain.clone();
        let key = if name == "model.chamfer" {
            "distance"
        } else {
            "radius"
        };
        let mut args = json!({"body": "b1", "edges": [[0.0, -9.0, 20.0]]});
        args[key] = json!(size);
        run(&mut d, name, args);
        close(before - volume(&d), expected);
    }
}

#[test]
fn the_corner_where_the_flange_meets_is_filled_and_its_rim_cut() {
    let plain = bushing();
    let before = volume(&plain);
    let mut d = plain.clone();
    run(
        &mut d,
        "model.chamfer",
        json!({"body": "b1", "edges": [[12.0, 0.0, 4.0]], "distance": 2}),
    );
    close(volume(&d) - before, ring(12.0, 2.0, 1.0));
    let mut d = plain;
    run(
        &mut d,
        "model.chamfer",
        json!({"body": "b1", "edges": [[18.0, 0.0, 4.0]], "distance": 1}),
    );
    close(before - volume(&d), ring(18.0, 1.0, -1.0));
}

#[test]
fn a_size_that_does_not_fit_is_refused_in_words() {
    let mut d = bushing();
    run(
        &mut d,
        "model.chamfer",
        json!({"body": "b1", "edges": [[0.0, -9.0, 20.0]], "distance": 20}),
    );
    let mut model = Model::new();
    model.rebuild_all(&d);
    let states = format!("{:?}", model.states());
    assert!(states.contains("at most"), "{states}");
}
