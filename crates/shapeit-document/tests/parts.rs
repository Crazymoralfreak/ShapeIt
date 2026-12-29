//! Plan phase 6: standard parts as steps of the document.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::requirements::{Rule, Status, check};
use shapeit_document::{Document, Model, Operation};

#[test]
fn a_part_is_one_step_that_builds_a_body() {
    let mut d = Document::new();
    let c = command(&d, "part.bolt_socket", &json!({"size": "M6", "length": 20})).unwrap();
    let id = apply(&mut d, c);
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let bodies = model.bodies();
    let body = bodies.get(&id).unwrap();
    let (lo, hi) = body.bounding_box();
    // Head 6 mm plus 20 mm of shank; the box of an exact body is a little generous.
    assert!((hi[2] - lo[2] - 26.0).abs() < 0.4, "{lo:?} {hi:?}");
    assert!(matches!(
        d.step(id).map(|s| &s.operation),
        Some(Operation::Part { part, .. }) if part == "bolt_socket"
    ));
}

#[test]
fn a_size_may_be_a_variable_and_follows_it() {
    let mut d = Document::new();
    d.set_variable("len", "16", None).unwrap();
    let c = command(
        &d,
        "part.shaft",
        &json!({"diameter": 10, "length": "len*2"}),
    )
    .unwrap();
    let id = apply(&mut d, c);
    let mut model = Model::new();
    model.rebuild_all(&d);
    let size = |m: &Model| {
        let (lo, hi) = m.bodies().get(&id).unwrap().bounding_box();
        hi[2] - lo[2]
    };
    assert!((size(&model) - 32.0).abs() < 1.0);
    d.set_variable("len", "25", None).unwrap();
    model.rebuild_all(&d);
    assert!((size(&model) - 50.0).abs() < 1.0);
}

#[test]
fn a_safety_factor_can_be_a_requirement() {
    let mut d = Document::new();
    let args = json!({"size": "M6", "length": 20, "class": "8.8", "axial": 2000, "shear": 0});
    let c = command(&d, "part.bolt_hex", &args).unwrap();
    let id = apply(&mut d, c);
    let rule = Rule::Calculation {
        step: id,
        result: "tension_safety".into(),
        limit: "1".into(),
    };
    d.add_requirement(rule, "").unwrap();
    let mut model = Model::new();
    model.rebuild_all(&d);
    let status = check(&d, &model.bodies());
    assert!(status[0].1.passed(), "{:?}", status[0].1);
    // Twenty times the load breaks it.
    let c = command(
        &d,
        "part.bolt_hex",
        &json!({"size": "M6", "length": 20, "axial": 40000}),
    )
    .unwrap();
    d.replace_from(id, c.operation, c.source);
    model.rebuild_all(&d);
    let status = check(&d, &model.bodies());
    assert!(
        matches!(status[0].1, Status::Fail { .. }),
        "{:?}",
        status[0].1
    );
}

#[test]
fn a_part_that_this_version_does_not_know_is_an_error_not_a_crash() {
    let mut d = Document::new();
    d.push(Operation::Part {
        part: "flux_capacitor".into(),
        params: Default::default(),
        at: [0.0; 3],
    });
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert_eq!(model.errors().len(), 1);
}

#[test]
fn every_part_command_is_listed_with_its_arguments() {
    let specs = shapeit_document::commands::specs();
    let parts: Vec<_> = specs.filter(|s| s.name.starts_with("part.")).collect();
    assert_eq!(parts.len(), shapeit_library::GENERATORS.len());
    let bolt = parts.iter().find(|s| s.name == "part.bolt_socket").unwrap();
    assert!(bolt.args.iter().any(|a| a.name == "size"));
    assert!(bolt.args.iter().any(|a| a.name == "at"));
}

#[test]
fn a_frame_follows_the_lines_of_a_sketch_in_space_and_gives_a_cut_list() {
    let mut d = Document::new();
    let c = command(&d, "sketch.new", &json!({"plane": "space"})).unwrap();
    let sketch = apply(&mut d, c);
    let c = command(
        &d,
        "sketch.polyline",
        &json!({"sketch": sketch.0, "points": [[0,0,0],[600,0,0],[600,400,0],[0,400,0]], "closed": true}),
    )
    .unwrap();
    apply(&mut d, c);
    let c = command(
        &d,
        "model.frame",
        &json!({"sketch": format!("s{}", sketch.0), "section": "tube_sq_40x2"}),
    )
    .unwrap();
    let frame = apply(&mut d, c);
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let (lo, hi) = model.bodies().get(&frame).unwrap().bounding_box();
    assert!((hi[0] - lo[0] - 640.0).abs() < 1.0, "{lo:?} {hi:?}");
    let cuts = shapeit_document::parts::cut_list(&d, frame).unwrap();
    assert_eq!(cuts.len(), 4);
    assert!(cuts.iter().all(|m| m.cuts == [45.0, 45.0]));
    let lengths: Vec<f64> = cuts.iter().map(|m| m.length.round()).collect();
    assert_eq!(lengths, vec![640.0, 440.0, 640.0, 440.0]);
    // Not a sketch in space, or a section that is not in the list.
    assert!(command(&d, "model.frame", &json!({"sketch": frame.0})).is_err());
    assert!(
        command(
            &d,
            "model.frame",
            &json!({"sketch": sketch.0, "section": "girder"})
        )
        .is_err()
    );
}
