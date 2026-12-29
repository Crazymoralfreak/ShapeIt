//! Plan Д-4: blanks of the user.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use shapeit_document::blanks::{self, BlankInfo, BlankParam, ParamKind};
use shapeit_document::commands::{apply, command};
use shapeit_document::{Document, Model, Operation};

fn plate() -> Document {
    let mut d = Document::new();
    d.set_variable("width", "30", None).unwrap();
    d.set_variable("depth", "20", None).unwrap();
    let c = command(&d, "model.box", &json!({"size": ["width", "depth", 5]})).unwrap();
    apply(&mut d, c);
    let c = command(
        &d,
        "model.cylinder",
        &json!({"radius": 4, "height": 10, "at": [100, 0, 0]}),
    )
    .unwrap();
    let pin = apply(&mut d, c);
    d.look_mut(pin).hidden = true;
    d
}

fn info() -> BlankInfo {
    BlankInfo {
        name: "Plate".into(),
        description: "A plate".into(),
        params: vec![
            BlankParam {
                variable: "width".into(),
                kind: ParamKind::Length,
                min: Some(10.0),
                max: Some(200.0),
            },
            BlankParam {
                variable: "depth".into(),
                kind: ParamKind::Length,
                min: None,
                max: None,
            },
        ],
    }
}

fn volume(d: &Document, step: shapeit_document::StepId) -> f64 {
    let mut model = Model::new();
    model.rebuild_all(d);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    model
        .bodies()
        .get(&step)
        .unwrap()
        .mass_properties(0.01)
        .volume
}

#[test]
fn a_saved_blank_goes_into_another_document_and_its_parameter_changes_the_volume() {
    let dir = tempfile::tempdir().unwrap();
    blanks::set_folder(Some(dir.path().to_owned()));
    // Refused: no name, a variable that is not there, a value off its range.
    let source = plate();
    let mut bad = info();
    bad.name = " ".into();
    assert!(blanks::save_in(dir.path(), &source, bad).is_err());
    let mut bad = info();
    bad.params[1].variable = "height".into();
    assert!(blanks::save_in(dir.path(), &source, bad).is_err());
    let mut bad = info();
    bad.params[0].min = Some(50.0);
    assert!(blanks::save_in(dir.path(), &source, bad).is_err());

    let path = blanks::save_in(dir.path(), &source, info()).unwrap();
    assert!(path.ends_with("Plate.shapeit"));
    assert_eq!(blanks::list().len(), 1);

    // The chat calls it by name, case ignored, with one parameter set.
    let mut d = Document::new();
    let c = command(
        &d,
        "model.blank",
        &json!({"name": "plate", "params": {"width": 40}}),
    )
    .unwrap();
    let step = apply(&mut d, c);
    // 40 × 20 × 5; the hidden pin is not part of it.
    assert!((volume(&d, step) - 4000.0).abs() < 1.0);
    // The parameter from a variable of this document follows it.
    d.set_variable("w", "60", None).unwrap();
    let c = command(
        &d,
        "model.blank",
        &json!({"name": "Plate", "params": {"width": "w"}, "at": [0, 50, 0]}),
    )
    .unwrap();
    let second = apply(&mut d, c);
    assert!((volume(&d, second) - 6000.0).abs() < 1.0);
    d.set_variable("w", "80", None).unwrap();
    assert!((volume(&d, second) - 8000.0).abs() < 1.0);
    // The card changes a parameter in place.
    let op = d.step(step).unwrap().operation.clone();
    let mut params: std::collections::BTreeMap<String, f64> = blanks::params_of(&op)
        .into_iter()
        .map(|(p, v)| (p.variable, v))
        .collect();
    params.insert("depth".into(), 30.0);
    let changed = blanks::with_params(&op, params.clone()).unwrap();
    d.replace_from(step, changed, None);
    assert!((volume(&d, step) - 6000.0).abs() < 1.0);
    params.insert("width".into(), 5.0);
    assert!(blanks::with_params(&op, params).is_err());

    // The document keeps its own copy: deleting the file does not break it,
    // and it goes through a save and a load.
    std::fs::remove_file(&path).unwrap();
    let saved = dir.path().join("uses.shapeit");
    shapeit_document::file::save(&d, &saved).unwrap();
    let back = shapeit_document::file::load(&saved).unwrap();
    assert!(
        matches!(&back.step(step).unwrap().operation, Operation::Blank { name, .. } if name == "Plate")
    );
    assert!((volume(&back, step) - 6000.0).abs() < 1.0);

    // Unknown blanks and parameters are errors, not crashes.
    assert!(command(&d, "model.blank", &json!({"name": "Plate"})).is_err());
    blanks::save_in(dir.path(), &source, info()).unwrap();
    assert!(
        command(
            &d,
            "model.blank",
            &json!({"name": "Plate", "params": {"height": 3}})
        )
        .is_err()
    );
    assert!(
        command(
            &d,
            "model.blank",
            &json!({"name": "Plate", "params": {"width": 1}})
        )
        .is_err()
    );
}
