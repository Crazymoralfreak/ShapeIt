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
    use crate::commands::{effect, operation, parse_id, specs};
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
            specs().all(|s| !s.summary.is_empty() && s.args.iter().all(|a| !a.name.is_empty()))
        );
    }
}

mod sketches {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use serde_json::{Value, json};

    use crate::commands::{apply, command};
    use crate::proposal::{Author, Proposal};
    use crate::{Document, Editor, Operation};

    fn run(d: &mut Document, name: &str, args: Value) -> Value {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let details = c.details.clone();
        apply(d, c);
        details
    }

    fn sketch(d: &Document) -> shapeit_sketch::Sketch {
        match &d.steps[0].operation {
            Operation::Sketch { sketch } => sketch.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_profile_is_drawn_held_and_sized_in_one_step() {
        let mut d = Document::new();
        run(
            &mut d,
            "sketch.new",
            json!({"plane": "xz", "origin": [0, 0, 5]}),
        );
        let r = run(
            &mut d,
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [40, 20]}),
        );
        assert_eq!(r["status"], "under");
        assert_eq!(r["added"]["curves"].as_array().unwrap().len(), 4);
        assert_eq!(r["regions"].as_array().unwrap().len(), 1);
        let first = r["added"]["points"][0].as_str().unwrap().to_owned();
        let lines: Vec<String> = r["added"]["curves"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect();
        run(
            &mut d,
            "sketch.constrain",
            json!({"sketch": "s1", "constraint": {"kind": "fix", "point": first, "at": [0, 0]}}),
        );
        run(
            &mut d,
            "sketch.dimension",
            json!({"sketch": "s1", "measure": {"kind": "length", "line": lines[0]}, "value": "80/2"}),
        );
        let r = run(
            &mut d,
            "sketch.dimension",
            json!({"sketch": "s1", "measure": {"kind": "length", "line": lines[1]}, "value": 25}),
        );
        assert_eq!(r["status"], "defined", "{r}");
        assert_eq!(r["degrees_of_freedom"], 0);
        let dim = r["added"]["dimensions"][0].as_str().unwrap().to_owned();
        let r = run(
            &mut d,
            "sketch.set",
            json!({"sketch": "s1", "dimension": dim, "value": "12,5"}),
        );
        assert!(
            (r["regions"][0]["area"].as_f64().unwrap() - 40.0 * 12.5).abs() < 1e-6,
            "{r}"
        );
        // One step in the history, on the plane asked for.
        assert_eq!(d.steps.len(), 1);
        let s = sketch(&d);
        assert_eq!(s.plane.origin, [0.0, 0.0, 5.0]);
        assert_eq!(s.dimensions[0].expression.as_deref(), Some("80/2"));
        // A file keeps it.
        let text = serde_json::to_string(&d).unwrap();
        assert!(text.contains("\"op\":\"sketch\""), "{text}");
        assert_eq!(serde_json::from_str::<Document>(&text).unwrap(), d);
    }

    #[test]
    fn contradictions_and_mistakes_are_refused_and_change_nothing() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({}));
        let r = run(
            &mut d,
            "sketch.line",
            json!({"sketch": "s1", "from": [0, 0], "to": [10, 0.1]}),
        );
        let line = r["added"]["curves"][0].as_str().unwrap().to_owned();
        let before = d.clone();
        let e = command(
            &d,
            "sketch.constrain",
            &json!({"sketch": "s1", "constraint": {"kind": "vertical", "line": line}}),
        )
        .unwrap_err();
        assert_eq!(e.code, "conflict", "{e:?}");
        assert!(e.message.contains('k'), "{e:?}");
        for (name, args, code) in [
            (
                "sketch.line",
                json!({"sketch": "s9", "from": [0, 0], "to": [1, 1]}),
                "unknown_sketch",
            ),
            (
                "sketch.line",
                json!({"sketch": "s1", "from": [0, 0]}),
                "missing_argument",
            ),
            (
                "sketch.circle",
                json!({"sketch": "s1", "center": [0, 0], "radius": -1}),
                "bad_value",
            ),
            (
                "sketch.constrain",
                json!({"sketch": "s1", "constraint": {"kind": "tangent", "a": "c1"}}),
                "bad_argument",
            ),
            (
                "sketch.delete",
                json!({"sketch": "s1", "items": ["c99"]}),
                "unknown_item",
            ),
            ("sketch.new", json!({"plane": "top"}), "bad_argument"),
            (
                "sketch.line",
                json!({"sketch": "s1", "from": [0, 0], "to": [1, 1], "color": 1}),
                "bad_argument",
            ),
        ] {
            assert_eq!(
                command(&d, name, &args).unwrap_err().code,
                code,
                "{name} {args}"
            );
        }
        assert_eq!(d, before);
    }

    #[test]
    fn lines_can_share_points_and_curves_be_edited() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({"plane": "xy"}));
        let r = run(
            &mut d,
            "sketch.polyline",
            json!({"sketch": "s1", "points": [[0, 0], [20, 0], [20, 20], [0, 20]], "closed": true}),
        );
        assert_eq!(r["regions"].as_array().unwrap().len(), 1, "{r}");
        let corner = r["added"]["points"][1].as_str().unwrap().to_owned();
        let r = run(
            &mut d,
            "sketch.fillet",
            json!({"sketch": "s1", "point": corner, "radius": 4}),
        );
        assert_eq!(r["added"]["curves"].as_array().unwrap().len(), 1, "{r}");
        let r = run(
            &mut d,
            "sketch.line",
            json!({"sketch": "s1", "from": "p1", "to": [10, 30]}),
        );
        let shared = sketch(&d)
            .curve(r["added"]["curves"][0].as_str().unwrap().parse().unwrap())
            .unwrap()
            .geometry
            .points()[0];
        assert_eq!(shared.to_string(), "p1");
        let r = run(
            &mut d,
            "sketch.circle",
            json!({"sketch": "s1", "center": [10, 10], "radius": 3}),
        );
        let circle = r["added"]["curves"][0].clone();
        run(
            &mut d,
            "sketch.construction",
            json!({"sketch": "s1", "curves": [circle.clone()]}),
        );
        run(
            &mut d,
            "sketch.delete",
            json!({"sketch": "s1", "items": [circle]}),
        );
        assert_eq!(d.steps.len(), 1);
    }

    #[test]
    fn a_sketch_in_space_takes_three_coordinates() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({"plane": "space"}));
        let r = run(
            &mut d,
            "sketch.polyline",
            json!({"sketch": "s1", "points": [[0, 0, 0], [10, 0, 0], [10, 0, 10]]}),
        );
        assert_eq!(r["curves"], 2);
        run(
            &mut d,
            "sketch.constrain",
            json!({"sketch": "s1", "constraint": {"kind": "along_axis", "line": "c4", "axis": "z"}}),
        );
        let e = command(
            &d,
            "sketch.circle",
            &json!({"sketch": "s1", "center": [0, 0], "radius": 2}),
        )
        .unwrap_err();
        assert_eq!(e.code, "unsuitable");
    }

    #[test]
    fn a_proposal_edits_its_own_sketch_and_replays() {
        let mut p = Proposal::new(Document::new(), Author::Chat);
        let s = p.run("sketch.new", &json!({})).unwrap();
        let again = p
            .run(
                "sketch.circle",
                &json!({"sketch": format!("s{}", s.0), "center": [0, 0], "radius": 5}),
            )
            .unwrap();
        assert_eq!(s, again);
        assert_eq!(p.document.steps.len(), 1);
        assert_eq!(p.summary(), "sketch");
        // The document gained a box meanwhile: the sketch is renumbered.
        let mut current = Document::new();
        current.push(
            crate::commands::operation(&current, "model.box", &json!({"size": [1, 1, 1]})).unwrap(),
        );
        let replayed = p.replay(&current).unwrap();
        assert_eq!(replayed.document.steps.len(), 2);
        assert!(
            matches!(&replayed.document.steps[1].operation, Operation::Sketch { sketch } if sketch.curves.len() == 1)
        );
        let mut editor = Editor::new(current);
        replayed.accept(&mut editor, "chat").unwrap();
        assert!(p.undo());
        assert!(
            matches!(&p.document.steps[0].operation, Operation::Sketch { sketch } if sketch.curves.is_empty())
        );
    }
}
