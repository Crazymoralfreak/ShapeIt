//! Cylinders along one line and beside it, touching face to face, as in a
//! crankshaft, are joined into one body.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use shapeit_document::commands::command;
use shapeit_document::model::{Document, StepId};
use shapeit_document::regen::Model;

fn step(d: &mut Document, name: &str, args: serde_json::Value) -> StepId {
    let operation = command(d, name, &args).unwrap().operation;
    d.push(operation)
}

fn part(d: &mut Document, r: f64, h: f64, at: [f64; 3], count: u32, spacing: f64) -> StepId {
    let c = step(
        d,
        "model.cylinder",
        json!({"radius": r, "height": h, "at": at}),
    );
    step(
        d,
        "model.pattern_linear",
        json!({"body": format!("b{}", c.0), "direction": [0, 0, 1], "count": count, "spacing": spacing}),
    );
    c
}

#[test]
fn a_crankshaft_is_joined() {
    let mut d = Document::default();
    let journals = part(&mut d, 30.0, 36.0, [0.0, 0.0, 2.0], 7, 100.0);
    let mut others = Vec::new();
    for (z, dx, dy, spacing) in [
        (0.0, -30.0, 0.0, 500.0),
        (100.0, 15.0, 26.0, 300.0),
        (200.0, 15.0, -26.0, 100.0),
    ] {
        others.push(part(&mut d, 24.0, 36.0, [dx, dy, 52.0 + z], 2, spacing));
        for base in [38.0, 88.0] {
            others.push(part(
                &mut d,
                44.0,
                14.0,
                [dx / 2.0, dy / 2.0, base + z],
                2,
                spacing,
            ));
        }
    }
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    for (n, other) in others.into_iter().enumerate() {
        step(
            &mut d,
            "model.union",
            json!({"target": format!("b{}", journals.0), "tools": [format!("b{}", other.0)]}),
        );
        model.rebuild_all(&d);
        assert!(model.errors().is_empty(), "part {n}: {:?}", model.errors());
    }
    let body = &model.bodies()[&journals];
    let volume = body.mass_properties(0.1).volume;
    assert!(volume > 1.5e6 && volume < 2.2e6, "{volume}");
}
