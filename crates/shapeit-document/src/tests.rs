#![allow(clippy::unwrap_used)]

use std::time::Duration;

use shapeit_core::{Boolean, Cancel, ErrorKind, Primitive};

use super::*;

/// A block with a hole: two primitives and a difference.
fn drilled_block() -> (Document, StepId) {
    let mut document = Document::new();
    let block = document.push(Operation::Primitive {
        primitive: Primitive::Box {
            size: [20.0, 20.0, 10.0],
        },
        at: [0.0; 3],
    });
    let pin = document.push(Operation::Primitive {
        primitive: Primitive::Cylinder {
            radius: 4.0,
            height: 20.0,
        },
        at: [10.0, 10.0, -5.0],
    });
    document.push(Operation::Boolean {
        operation: Boolean::Difference,
        target: block,
        tools: vec![pin],
        keep_tools: false,
    });
    (document, block)
}

fn volume(model: &Model, body: StepId) -> f64 {
    model.bodies()[&body].mass_properties(0.01).volume
}

#[test]
fn the_model_is_rebuilt_from_the_steps() {
    let (document, block) = drilled_block();
    let mut model = Model::new();
    model.rebuild_all(&document);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let bodies = model.bodies();
    assert_eq!(bodies.keys().copied().collect::<Vec<_>>(), vec![block]);
    let exact = 4000.0 - std::f64::consts::PI * 16.0 * 10.0;
    assert!((volume(&model, block) - exact).abs() / exact < 0.01);
}

#[test]
fn a_failing_step_keeps_the_model_before_it() {
    let (mut document, block) = drilled_block();
    // A boolean with a body that does not exist.
    document.push(Operation::Boolean {
        operation: Boolean::Union,
        target: block,
        tools: vec![StepId(99)],
        keep_tools: false,
    });
    // A later step still runs.
    let ball = document.push(Operation::Primitive {
        primitive: Primitive::Sphere { radius: 3.0 },
        at: [50.0, 0.0, 0.0],
    });
    let mut model = Model::new();
    model.rebuild_all(&document);
    let errors = model.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].1.kind, ErrorKind::MissingBody);
    assert!(model.bodies().contains_key(&block));
    assert!(model.bodies().contains_key(&ball));
}

#[test]
fn only_changed_steps_are_rebuilt() {
    let (mut document, block) = drilled_block();
    let mut model = Model::new();
    model.rebuild_all(&document);
    // Moving the block afterwards reuses the cached difference: a rebuild
    // with no time at all still finishes the new step, which needs no
    // kernel call.
    document.push(Operation::Move {
        bodies: vec![block],
        offset: [100.0, 0.0, 0.0],
    });
    model.rebuild(&document, Duration::ZERO, &Cancel::new());
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let mass = model.bodies()[&block].mass_properties(0.01);
    assert!((mass.min[0] - 100.0).abs() < 1e-6);
}

#[test]
fn undo_and_redo_have_no_limit() {
    let mut editor = Editor::new(Document::new());
    for i in 0..500 {
        editor.change("Box", |d| {
            d.push(Operation::Primitive {
                primitive: Primitive::Box { size: [1.0; 3] },
                at: [f64::from(i), 0.0, 0.0],
            })
        });
    }
    assert_eq!(editor.document().steps.len(), 500);
    while editor.undo().is_some() {}
    assert!(editor.document().steps.is_empty());
    assert_eq!(editor.redo_label(), Some("Box"));
    while editor.redo().is_some() {}
    assert_eq!(editor.document().steps.len(), 500);
    // A change that changes nothing is not a step.
    editor.change("Nothing", |_| ());
    assert_eq!(editor.undo_label(), Some("Box"));
}

#[test]
fn a_file_round_trips_and_keeps_a_backup() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Кронштейн.shapeit");
    let (mut document, block) = drilled_block();
    document.look_mut(block).name = "Кронштейн".into();
    document.selections.insert(
        "Отверстие".into(),
        vec![Reference::Face {
            body: block,
            face: 6,
        }],
    );

    file::save(&document, &path).unwrap();
    assert!(!file::backup_path(&path).exists());
    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded, document);

    // Saving over it keeps the old file as .bak.
    let mut changed = loaded;
    changed.push(Operation::Delete {
        bodies: vec![block],
    });
    file::save(&changed, &path).unwrap();
    assert_eq!(file::load(&file::backup_path(&path)).unwrap(), document);
    assert_eq!(file::load(&path).unwrap(), changed);
    // No temporary files are left.
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);

    // New steps get new ids after loading.
    let mut reloaded = file::load(&path).unwrap();
    let id = reloaded.push(Operation::Delete { bodies: vec![] });
    assert!(reloaded.steps.iter().filter(|s| s.id == id).count() == 1);
}

#[test]
fn bad_files_are_refused_with_a_reason() {
    let not_zip = file::from_reader(std::io::Cursor::new(b"hello".to_vec())).unwrap_err();
    assert!(matches!(not_zip, FileError::NotShapeit(_)), "{not_zip}");

    // A newer schema.
    let bytes = file::to_bytes(&Document::new()).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    out.start_file("manifest.json", options).unwrap();
    std::io::Write::write_all(&mut out, br#"{"format":"shapeit","schema":999}"#).unwrap();
    out.raw_copy_file(zip.by_name("document.json").unwrap())
        .unwrap();
    let newer = out.finish().unwrap().into_inner();
    let error = file::from_reader(std::io::Cursor::new(newer)).unwrap_err();
    assert!(matches!(error, FileError::NewerSchema(999)), "{error}");
}

#[test]
fn a_second_writer_is_locked_out() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("part.shapeit");
    let lock = Lock::take(&path).unwrap();
    assert!(matches!(Lock::take(&path), Err(FileError::Locked)));
    drop(lock);
    let again = Lock::take(&path).unwrap();
    drop(again);
    // The lock file goes with the lock.
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

mod commands {
    use serde_json::json;

    use crate::Document;
    use crate::commands::{SPECS, effect, operation, parse_id};
    use crate::model::{Operation, StepId};

    #[test]
    fn ids_read_back() {
        assert_eq!(parse_id("b3"), Some((StepId(3), None)));
        assert_eq!(parse_id("s12"), Some((StepId(12), None)));
        assert_eq!(parse_id("b3.f0"), Some((StepId(3), Some(0))));
        assert_eq!(parse_id("7"), Some((StepId(7), None)));
        assert_eq!(parse_id("b3.x1"), None);
        assert_eq!(parse_id("box"), None);
        use crate::commands::{Part, parse_ref};
        assert_eq!(parse_ref("b3"), Some((StepId(3), Part::Body)));
        assert_eq!(parse_ref("b3.e12"), Some((StepId(3), Part::Edge(12))));
        assert_eq!(parse_ref("b3.v0"), Some((StepId(3), Part::Vertex(0))));
        assert_eq!(parse_ref("b3.f2"), Some((StepId(3), Part::Face(2))));
        assert_eq!(parse_ref("b3.q2"), None);
        assert_eq!(parse_ref("b3."), None);
    }

    #[test]
    fn commands_make_steps_and_refuse_with_a_reason() {
        let mut d = Document::new();
        let op = operation(&d, "model.box", &json!({"size": [10, 20, 30]})).unwrap();
        let a = d.push(op);
        let op = operation(
            &d,
            "model.cylinder",
            &json!({"radius": "2,5", "height": 40, "at": [5, 5, -5]}),
        )
        .unwrap();
        let b = d.push(op);
        let cut = operation(
            &d,
            "model.subtract",
            &json!({"target": "b1", "tools": ["b2"]}),
        )
        .unwrap();
        assert_eq!(effect(&cut, StepId(3)), (vec![], vec![a], vec![b]));
        let turn = operation(&d, "model.rotate", &json!({"bodies": "b1", "degrees": 90})).unwrap();
        assert!(matches!(
            turn,
            Operation::Rotate {
                axis: [0.0, 0.0, 1.0],
                ..
            }
        ));

        let refuse =
            |name: &str, args: serde_json::Value| operation(&d, name, &args).unwrap_err().code;
        assert_eq!(refuse("model.cube", json!({})), "unknown_command");
        assert_eq!(refuse("model.sphere", json!({})), "missing_argument");
        assert_eq!(
            refuse("model.sphere", json!({"radius": -1})),
            "bad_argument"
        );
        assert_eq!(
            refuse("model.sphere", json!({"radius": 1, "colour": "red"})),
            "bad_argument"
        );
        assert_eq!(
            refuse("model.union", json!({"target": "b9", "tools": ["b1"]})),
            "unknown_body"
        );
        assert_eq!(
            refuse("model.union", json!({"target": "b1", "tools": ["b1"]})),
            "bad_argument"
        );
        assert_eq!(
            refuse("model.move", json!({"bodies": [], "offset": [1, 0, 0]})),
            "bad_argument"
        );
        assert_eq!(refuse("model.box", json!({"size": [1, 2]})), "bad_argument");
        // Every command has a summary and named arguments.
        assert!(
            SPECS
                .iter()
                .all(|s| !s.summary.is_empty() && s.args.iter().all(|a| !a.name.is_empty()))
        );
    }
}
