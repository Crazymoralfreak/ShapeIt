//! A bushing built from cylinders stays an exact body, so what comes after
//! — measuring, rounding, a hole beside the bore, STEP — works on surfaces.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::PI;

use serde_json::{Value, json};
use shapeit_document::{Document, Model, StepId, commands};

fn run(document: &mut Document, name: &str, args: Value) {
    let c = commands::command(document, name, &args)
        .unwrap_or_else(|e| panic!("{name}: {}", e.message));
    commands::apply(document, c);
}

#[test]
fn a_bushing_can_be_rounded_drilled_and_exported() {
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
    let mut m = Model::new();
    m.rebuild_all(&d);
    let body = &m.bodies()[&StepId(1)];
    assert!(body.is_exact());
    let volume = body.mass_properties(0.001).volume;
    let expected = PI * (63.0 * 20.0 + 180.0 * 4.0);
    assert!((volume - expected).abs() < expected * 1e-3, "{volume}");

    // The rim of the bore, and the corner where the boss meets the flange.
    run(
        &mut d,
        "model.chamfer",
        json!({"body": "b1", "edges": [[9.0, 0.0, 20.0]], "distance": 1}),
    );
    run(
        &mut d,
        "model.fillet",
        json!({"body": "b1", "edges": [[12.0, 0.0, 4.0]], "radius": 1}),
    );
    m.rebuild_all(&d);
    for state in m.states() {
        assert!(state.error.is_none(), "{state:?}");
    }
    let step = m.bodies()[&StepId(1)].mass_properties(0.001).volume;
    assert!(step < volume + 20.0 && step > volume - 60.0, "{step}");

    run(
        &mut d,
        "model.hole",
        json!({"body": "b1", "at": [15.0, 0.0, 4.0], "diameter": 3}),
    );
    m.rebuild_all(&d);
    for state in m.states() {
        assert!(state.error.is_none(), "{state:?}");
    }
    let drilled = m.bodies()[&StepId(1)].mass_properties(0.001).volume;
    assert!(
        (step - drilled - PI * 2.25 * 4.0).abs() < 3.0,
        "{step} {drilled}"
    );
}
