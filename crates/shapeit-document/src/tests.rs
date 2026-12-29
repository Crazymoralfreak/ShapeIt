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
fn an_amended_change_is_still_one_undo_step() {
    let mut editor = Editor::new(Document::new());
    let id = editor.change("box", |d| {
        d.push(Operation::Primitive {
            primitive: Primitive::Box { size: [1.0; 3] },
            at: [0.0; 3],
        })
    });
    editor.amend(|d| {
        d.replace(
            id,
            Operation::Primitive {
                primitive: Primitive::Box { size: [2.0; 3] },
                at: [0.0; 3],
            },
        )
    });
    assert_eq!(editor.document().steps.len(), 1);
    assert_eq!(editor.undo().as_deref(), Some("box"));
    assert!(editor.document().steps.is_empty());
    let redone = editor.redo();
    assert_eq!(redone.as_deref(), Some("box"));
    assert_eq!(
        editor.document().steps[0].operation,
        Operation::Primitive {
            primitive: Primitive::Box { size: [2.0; 3] },
            at: [0.0; 3]
        }
    );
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

mod features {
    #![allow(clippy::panic)]
    use std::f64::consts::PI;

    use serde_json::{Value, json};

    use super::volume;
    use crate::commands::{apply, command, effect};
    use crate::{Document, Model, Operation, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> (StepId, Value) {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let details = c.details.clone();
        (apply(d, c), details)
    }

    fn rebuilt(d: &Document) -> Model {
        let mut model = Model::new();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        model
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() / b.abs() < 0.005
    }

    /// A 40 × 20 plate outline with a circle of radius 5 inside.
    fn plate(d: &mut Document) {
        run(d, "sketch.new", json!({}));
        run(
            d,
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [40, 20]}),
        );
        run(
            d,
            "sketch.circle",
            json!({"sketch": "s1", "center": [20, 10], "radius": 5}),
        );
    }

    #[test]
    fn a_circle_inside_a_plate_is_a_hole_in_it() {
        let mut d = Document::new();
        plate(&mut d);
        // A second circle inside the first stands as an island in the hole.
        run(
            &mut d,
            "sketch.circle",
            json!({"sketch": "s1", "center": [20, 10], "radius": 2}),
        );
        let (step, details) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s1", "distance": 10}),
        );
        assert_eq!(details["combine"], "new");
        let model = rebuilt(&d);
        let expected = (800.0 - 25.0 * PI) * 10.0 + 4.0 * PI * 10.0;
        assert!(
            near(volume(&model, step), expected),
            "{}",
            volume(&model, step)
        );
    }

    #[test]
    fn a_sketch_kept_from_before_sweeps_every_region() {
        let mut d = Document::new();
        plate(&mut d);
        let (step, _) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s1", "distance": 10}),
        );
        let Operation::Sketch { sketch } = &mut d.steps[0].operation else {
            panic!("the first step is the sketch");
        };
        sketch.even_odd = false;
        let model = rebuilt(&d);
        assert!(
            model.bodies()[&step].is_exact(),
            "the island is merged, not joined"
        );
        assert_eq!(effect(&d.steps[1].operation, step).0, vec![step]);
        assert!(
            near(volume(&model, step), 8000.0),
            "{}",
            volume(&model, step)
        );
    }

    #[test]
    fn one_region_extrudes_with_its_hole() {
        let mut d = Document::new();
        plate(&mut d);
        let (ring, _) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s1", "distance": "5", "regions": [[2, 2]]}),
        );
        let (pin, _) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s1", "distance": 8, "regions": [20, 10], "direction": "symmetric"}),
        );
        let model = rebuilt(&d);
        assert!(near(volume(&model, ring), (800.0 - 25.0 * PI) * 5.0));
        assert!(near(volume(&model, pin), 25.0 * PI * 8.0));
        let (min, max) = model.bodies()[&pin].bounding_box();
        assert!((min[2] + 4.0).abs() < 0.2 && (max[2] - 4.0).abs() < 0.2);
    }

    #[test]
    fn on_a_face_out_joins_and_in_cuts() {
        let mut d = Document::new();
        let (block, _) = run(&mut d, "model.box", json!({"size": [20, 20, 10]}));
        run(
            &mut d,
            "sketch.new",
            json!({"origin": [0, 0, 10], "normal": [0, 0, 1], "face": "b1.f1"}),
        );
        run(
            &mut d,
            "sketch.circle",
            json!({"sketch": "s2", "center": [10, 10], "radius": 3}),
        );
        let (step, details) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s2", "distance": 5}),
        );
        assert_eq!(details["combine"], "join");
        assert_eq!(details["target"], "b1");
        assert_eq!(effect(&d.steps[2].operation, step).1, vec![block]);
        let boss = 4000.0 + 9.0 * PI * 5.0;
        let model = rebuilt(&d);
        assert_eq!(model.bodies().len(), 1);
        assert!(
            near(volume(&model, block), boss),
            "{}",
            volume(&model, block)
        );
        assert!(model.bodies()[&block].is_exact(), "joined exactly");
        // A pocket in the same face, beside the boss.
        run(
            &mut d,
            "sketch.new",
            json!({"origin": [0, 0, 10], "normal": [0, 0, 1], "face": "b1.f1"}),
        );
        run(
            &mut d,
            "sketch.circle",
            json!({"sketch": "s4", "center": [4, 4], "radius": 2}),
        );
        let (_, details) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s4", "distance": -4}),
        );
        assert_eq!(details["combine"], "cut");
        let model = rebuilt(&d);
        let pocket = 4.0 * PI * 4.0;
        assert!(
            near(volume(&model, block), boss - pocket),
            "{}",
            volume(&model, block)
        );
        // The kernel cannot yet cut a body that is itself a boolean's
        // result (docs/kernel-probe.md); the meshes do, to the volume.
        // Asked for a new body, it stays apart.
        let (apart, details) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s2", "distance": 2, "combine": "new"}),
        );
        assert_eq!(details["combine"], "new");
        assert_eq!(rebuilt(&d).bodies().len(), 2);
        assert_eq!(effect(&d.steps[5].operation, apart).0, vec![apart]);
    }

    #[test]
    fn through_all_cuts_the_whole_block() {
        let mut d = Document::new();
        let (block, _) = run(&mut d, "model.box", json!({"size": [20, 20, 10]}));
        run(
            &mut d,
            "sketch.new",
            json!({"origin": [0, 0, 10], "normal": [0, 0, 1], "face": "b1.f1"}),
        );
        run(
            &mut d,
            "sketch.circle",
            json!({"sketch": "s2", "center": [10, 10], "radius": 3}),
        );
        let (_, details) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s2", "direction": "through_all"}),
        );
        assert_eq!(details["combine"], "cut");
        let model = rebuilt(&d);
        let hole = 9.0 * PI * 10.0;
        assert!(
            near(volume(&model, block), 4000.0 - hole),
            "{}",
            volume(&model, block)
        );
        // Away from the block there is nothing to go through.
        let mut d2 = Document::new();
        run(&mut d2, "model.box", json!({"size": [20, 20, 10]}));
        run(&mut d2, "sketch.new", json!({"origin": [0, 0, 50]}));
        run(
            &mut d2,
            "sketch.circle",
            json!({"sketch": "s2", "center": [10, 10], "radius": 3}),
        );
        run(
            &mut d2,
            "model.extrude",
            json!({"sketch": "s2", "direction": "through_all_forward", "combine": "new"}),
        );
        let mut model = crate::Model::new();
        model.rebuild_all(&d2);
        assert_eq!(model.errors().len(), 1);
    }

    #[test]
    fn a_profile_revolves_about_a_sketch_line() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({"plane": "xz"}));
        let (_, line) = run(
            &mut d,
            "sketch.line",
            json!({"sketch": "s1", "from": [0, -10], "to": [0, 30]}),
        );
        let axis = line["added"]["curves"][0].as_str().unwrap().to_owned();
        run(
            &mut d,
            "sketch.construction",
            json!({"sketch": "s1", "curves": [axis.clone()]}),
        );
        run(
            &mut d,
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [4, 0], "opposite": [6, 20]}),
        );
        let (tube, _) = run(
            &mut d,
            "model.revolve",
            json!({"sketch": "s1", "axis": axis}),
        );
        let model = rebuilt(&d);
        assert!(near(volume(&model, tube), PI * (36.0 - 16.0) * 20.0));
        let err =
            command(&d, "model.revolve", &json!({"sketch": "s1", "axis": "c99"})).unwrap_err();
        assert_eq!(err.code, "unknown_item");
    }

    #[test]
    fn the_body_follows_its_sketch_and_says_when_a_region_is_gone() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({}));
        let (_, r) = run(
            &mut d,
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [10, 10]}),
        );
        let bottom = r["added"]["curves"][0].as_str().unwrap().to_owned();
        let (step, _) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s1", "distance": 2, "regions": [[1, 1]]}),
        );
        assert!(near(volume(&rebuilt(&d), step), 200.0));
        run(
            &mut d,
            "sketch.dimension",
            json!({"sketch": "s1", "measure": {"kind": "length", "line": bottom}, "value": 30}),
        );
        let model = rebuilt(&d);
        assert!(
            near(volume(&model, step), 600.0),
            "{}",
            volume(&model, step)
        );
        // The region at (1; 1) moves away when the outline is moved.
        run(
            &mut d,
            "sketch.drag",
            json!({"sketch": "s1", "point": r["added"]["points"][0], "to": [50, 50]}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        let errors = model.errors();
        if let Some((id, e)) = errors.first() {
            assert_eq!(*id, step);
            assert!(e.detail.contains("no closed region"), "{}", e.detail);
        }
    }

    #[test]
    fn bad_sweeps_are_refused_with_a_reason() {
        let mut d = Document::new();
        plate(&mut d);
        let code = |d: &Document, args: Value| command(d, "model.extrude", &args).unwrap_err().code;
        assert_eq!(code(&d, json!({"sketch": "s1"})), "missing_argument");
        assert_eq!(
            code(&d, json!({"sketch": "s9", "distance": 1})),
            "unknown_sketch"
        );
        assert_eq!(
            code(
                &d,
                json!({"sketch": "s1", "distance": 1, "regions": [[100, 100]]})
            ),
            "no_region"
        );
        assert_eq!(
            code(&d, json!({"sketch": "s1", "distance": 1, "combine": "cut"})),
            "bad_argument"
        );
        assert_eq!(
            code(
                &d,
                json!({"sketch": "s1", "distance": 1, "direction": "up"})
            ),
            "bad_argument"
        );
        // A zero distance is taken as a step and fails when built, kept apart.
        let (step, _) = run(
            &mut d,
            "model.extrude",
            json!({"sketch": "s1", "distance": 0}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert_eq!(model.errors()[0].0, step);
        assert!(model.bodies().is_empty());
    }
}

mod fillets {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};

    use super::volume;
    use crate::commands::{apply, command};
    use crate::{Document, Model, Operation, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    fn refuse(d: &Document, name: &str, args: Value) -> String {
        command(d, name, &args).unwrap_err().code.to_string()
    }

    #[test]
    fn a_loop_of_lines_serves_as_a_path() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({}));
        for (from, to) in [
            ([0, 0], [40, 0]),
            ([40, 0], [40, 40]),
            ([40, 40], [0, 40]),
            ([0, 40], [0, 0]),
        ] {
            run(
                &mut d,
                "sketch.line",
                json!({"sketch": "s1", "from": from, "to": to}),
            );
        }
        let line = crate::features::path_of(&d.steps[0].operation).unwrap();
        assert_eq!(line.first(), line.last());
        assert_eq!(line.len(), 5);
    }

    #[test]
    fn an_edge_is_rounded_and_follows_the_box() {
        let mut d = Document::new();
        let b = run(&mut d, "model.box", json!({"size": [20, 20, 10]}));
        run(
            &mut d,
            "model.fillet",
            json!({"body": "b1", "edges": [[10, 0, 10]], "radius": "2"}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        let removed = 4000.0 - volume(&model, b);
        assert!(
            (removed - (4.0 - std::f64::consts::PI) * 20.0).abs() < 1.0,
            "{removed}"
        );
        // A longer box: the edge, found again by its point, is longer too.
        if let Operation::Primitive { primitive, .. } = &mut d.steps[0].operation {
            *primitive = shapeit_core::Primitive::Box {
                size: [40.0, 20.0, 10.0],
            };
        }
        model.rebuild_all(&d);
        let removed = 8000.0 - volume(&model, b);
        assert!(
            (removed - (4.0 - std::f64::consts::PI) * 40.0).abs() < 1.5,
            "{removed}"
        );
    }

    #[test]
    fn a_chamfer_is_a_step_of_its_own() {
        let mut d = Document::new();
        let b = run(&mut d, "model.box", json!({"size": [20, 20, 10]}));
        run(
            &mut d,
            "model.chamfer",
            json!({"body": "b1", "edges": [10, 0, 10], "distance": 2}),
        );
        assert!(matches!(
            d.steps[1].operation,
            Operation::Fillet { chamfer: true, .. }
        ));
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert!((4000.0 - volume(&model, b) - 40.0).abs() < 1.0);
    }

    #[test]
    fn an_edge_gone_is_a_step_error_and_bad_input_is_refused() {
        let mut d = Document::new();
        run(&mut d, "model.box", json!({"size": [20, 20, 10]}));
        assert_eq!(
            refuse(
                &d,
                "model.fillet",
                json!({"body": "b9", "edges": [[0, 0, 0]], "radius": 1})
            ),
            "unknown_body"
        );
        assert_eq!(
            refuse(
                &d,
                "model.fillet",
                json!({"body": "b1", "edges": [], "radius": 1})
            ),
            "bad_argument"
        );
        assert_eq!(
            refuse(
                &d,
                "model.fillet",
                json!({"body": "b1", "edges": [[0, 0, 0]], "radius": 0})
            ),
            "bad_argument"
        );
        assert_eq!(
            refuse(
                &d,
                "model.chamfer",
                json!({"body": "b1", "edges": [[0, 0, 0]]})
            ),
            "missing_argument"
        );
        // Far from every edge: the step is kept but fails, with a reason.
        run(
            &mut d,
            "model.fillet",
            json!({"body": "b1", "edges": [[10, 10, 50]], "radius": 1}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert_eq!(model.errors().len(), 1);
    }
}

mod body_features {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};

    use super::volume;
    use crate::commands::{apply, command, effect};
    use crate::{Document, Model, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    fn rebuilt(d: &Document) -> Model {
        let mut model = Model::new();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        model
    }

    fn near(a: f64, b: f64, within: f64) -> bool {
        (a - b).abs() <= within * b.abs()
    }

    #[test]
    fn a_box_is_hollowed_open_at_the_top() {
        let mut d = Document::new();
        let b = run(&mut d, "model.box", json!({"size": [20, 20, 10]}));
        run(
            &mut d,
            "model.shell",
            json!({"body": "b1", "thickness": "2", "open": [10, 10, 10]}),
        );
        let model = rebuilt(&d);
        assert!(near(volume(&model, b), 4000.0 - 16.0 * 16.0 * 8.0, 0.005));
        assert_eq!(crate::commands::label(&d.steps[1].operation), "shell");
    }

    #[test]
    fn a_mirror_joins_or_makes_a_new_body() {
        let mut d = Document::new();
        let b = run(
            &mut d,
            "model.box",
            json!({"size": [10, 10, 10], "at": [5, 0, 0]}),
        );
        let joined = command(
            &d,
            "model.mirror",
            &json!({"body": "b1", "normal": [1, 0, 0]}),
        )
        .unwrap();
        assert_eq!(effect(&joined.operation, StepId(9)).1, vec![b]);
        let mut two = d.clone();
        apply(&mut d, joined);
        assert!(near(volume(&rebuilt(&d), b), 2000.0, 0.005));
        let s = run(
            &mut two,
            "model.mirror",
            json!({"body": "b1", "normal": [1, 0, 0], "separate": true}),
        );
        let model = rebuilt(&two);
        assert_eq!(model.bodies().len(), 2);
        assert!(near(volume(&model, s), 1000.0, 0.005));
        assert!(model.bodies()[&s].bounding_box().1[0] < -4.0);
    }

    #[test]
    fn copies_are_laid_out_in_a_row_and_round_an_axis() {
        let mut d = Document::new();
        let b = run(&mut d, "model.cylinder", json!({"radius": 2, "height": 5}));
        run(
            &mut d,
            "model.pattern_linear",
            json!({"body": "b1", "direction": [1, 0, 0], "count": 4, "spacing": 10}),
        );
        let one = std::f64::consts::PI * 4.0 * 5.0;
        let model = rebuilt(&d);
        assert!(near(volume(&model, b), 4.0 * one, 0.01));
        let (lo, hi) = model.bodies()[&b].bounding_box();
        assert!(hi[0] - lo[0] > 33.0, "{lo:?} {hi:?}");

        let mut d = Document::new();
        let b = run(
            &mut d,
            "model.box",
            json!({"size": [2, 2, 2], "at": [10, -1, 0]}),
        );
        run(
            &mut d,
            "model.pattern_circular",
            json!({"body": "b1", "axis": [0, 0, 1], "count": 6}),
        );
        assert!(near(volume(&rebuilt(&d), b), 48.0, 0.01));
    }

    #[test]
    fn bad_layouts_are_refused() {
        let mut d = Document::new();
        run(&mut d, "model.box", json!({"size": [2, 2, 2]}));
        let code = |name: &str, args: Value| command(&d, name, &args).unwrap_err().code;
        assert_eq!(
            code(
                "model.pattern_linear",
                json!({"body": "b1", "direction": [1, 0, 0], "count": 1, "spacing": 3})
            ),
            "bad_argument"
        );
        assert_eq!(
            code(
                "model.pattern_linear",
                json!({"body": "b1", "direction": [0, 0, 0], "count": 3, "spacing": 3})
            ),
            "bad_argument"
        );
        assert_eq!(
            code("model.mirror", json!({"body": "b1"})),
            "missing_argument"
        );
        assert_eq!(
            code("model.shell", json!({"body": "b1", "thickness": -1})),
            "bad_argument"
        );
    }
}

mod sweeps_and_lofts {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};

    use crate::Document;
    use crate::commands::{apply, command};
    use crate::{Model, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    fn volume(d: &Document, body: StepId) -> f64 {
        let mut model = Model::new();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        model.bodies()[&body].mass_properties(0.01).volume
    }

    fn square(d: &mut Document, plane: Value, half: f64) {
        run(d, "sketch.new", plane);
        let s = format!("s{}", d.steps.last().map(|s| s.id.0).unwrap_or(0));
        run(
            d,
            "sketch.rectangle",
            json!({"sketch": s, "corner": [-half, -half], "opposite": [half, half]}),
        );
    }

    #[test]
    fn a_square_is_swept_along_an_l_and_lofted_between_sketches() {
        let mut d = Document::new();
        square(&mut d, json!({}), 5.0);
        // The path on the XZ plane: up 40, then along X 40.
        run(&mut d, "sketch.new", json!({"plane": "xz"}));
        let path = format!("s{}", d.steps[1].id.0);
        run(
            &mut d,
            "sketch.polyline",
            json!({"sketch": path, "points": [[0, 0], [0, 40], [40, 40]]}),
        );
        let profile = format!("s{}", d.steps[0].id.0);
        let swept = run(
            &mut d,
            "model.sweep",
            json!({"sketch": profile, "path": path}),
        );
        let v = volume(&d, swept);
        assert!((v - 8_000.0).abs() < 5.0, "{v}");

        let mut d = Document::new();
        square(&mut d, json!({}), 10.0);
        square(&mut d, json!({"origin": [0, 0, 30]}), 5.0);
        let (a, b) = (d.steps[0].id.0, d.steps[1].id.0);
        let lofted = run(
            &mut d,
            "model.loft",
            json!({"sketch": format!("s{a}"), "sections": [format!("s{b}")]}),
        );
        // A frustum of a square pyramid: h/3 (A + B + sqrt(AB)).
        let expected = 30.0 / 3.0 * (400.0 + 100.0 + 200.0);
        let v = volume(&d, lofted);
        assert!((v - expected).abs() < 5.0, "{v}");
    }
}

mod split_scale_copy {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};

    use crate::commands::{apply, command};
    use crate::{Document, Model, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    fn volumes(d: &Document) -> Vec<(StepId, f64)> {
        let mut model = Model::new();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        model
            .bodies()
            .iter()
            .map(|(id, b)| (*id, b.mass_properties(0.01).volume))
            .collect()
    }

    #[test]
    fn a_box_is_split_copied_and_scaled_in_steps() {
        let mut d = Document::new();
        let b = run(&mut d, "model.box", json!({"size": [20, 20, 20]}));
        let cut = run(
            &mut d,
            "model.split",
            json!({"body": format!("b{}", b.0), "origin": [0, 0, 15]}),
        );
        let v = volumes(&d);
        let of = |id: StepId, v: &[(StepId, f64)]| v.iter().find(|x| x.0 == id).map(|x| x.1);
        assert!((of(b, &v).unwrap_or(0.0) - 2000.0).abs() < 1.0, "{v:?}");
        assert!((of(cut, &v).unwrap_or(0.0) - 6000.0).abs() < 1.0, "{v:?}");
        let copy = run(
            &mut d,
            "model.copy",
            json!({"body": format!("b{}", cut.0), "offset": [50, 0, 0]}),
        );
        run(
            &mut d,
            "model.scale",
            json!({"bodies": [format!("b{}", copy.0)], "factor": 0.5, "about": [50, 0, 0]}),
        );
        let v = volumes(&d);
        assert_eq!(v.len(), 3);
        assert!((of(copy, &v).unwrap_or(0.0) - 750.0).abs() < 1.0, "{v:?}");
        assert!(
            command(
                &d,
                "model.split",
                &json!({"body": "b1", "origin": [0, 0, 99]})
            )
            .is_ok()
        );
    }
}

mod datums {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};

    use crate::commands::{apply, command};
    use crate::{Document, Operation, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name} {args}: {e:?}"));
        apply(d, c)
    }

    fn plane(d: &Document, id: StepId) -> shapeit_sketch::SketchPlane {
        match &d.step(id).map(|s| &s.operation) {
            Some(Operation::Plane { plane }) => plane.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn axis(d: &Document, id: StepId) -> ([f64; 3], [f64; 3]) {
        match &d.step(id).map(|s| &s.operation) {
            Some(Operation::Axis { origin, direction }) => (*origin, *direction),
            other => panic!("{other:?}"),
        }
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn seven_ways_to_a_plane() {
        let mut d = Document::new();
        let up = run(&mut d, "model.plane", json!({"base": "xy", "distance": 15}));
        let p = plane(&d, up);
        assert!(near(p.origin, [0.0, 0.0, 15.0]) && near(p.normal(), [0.0, 0.0, 1.0]));
        let id = |s: StepId| format!("d{}", s.0);
        // From a construction plane, further up.
        let higher = run(
            &mut d,
            "model.plane",
            json!({"base": id(up), "distance": 5}),
        );
        assert!((plane(&d, higher).origin[2] - 20.0).abs() < 1e-9);
        let three = run(
            &mut d,
            "model.plane",
            json!({"how": "three_points", "points": [[0, 0, 0], [10, 0, 0], [0, 0, 10]]}),
        );
        assert!(near(plane(&d, three).normal(), [0.0, -1.0, 0.0]));
        let pn = run(
            &mut d,
            "model.plane",
            json!({"how": "point_normal", "origin": [1, 2, 3], "normal": [2, 0, 0]}),
        );
        assert!(near(plane(&d, pn).normal(), [1.0, 0.0, 0.0]));
        // XY turned 90° round the X axis stands upright.
        let tilted = run(
            &mut d,
            "model.plane",
            json!({"how": "angle", "points": [[0, 0, 0], [1, 0, 0]], "degrees": 90}),
        );
        let n = plane(&d, tilted).normal();
        assert!(n[2].abs() < 1e-9 && n[1].abs() > 0.999, "{n:?}");
        let mid = run(
            &mut d,
            "model.plane",
            json!({"how": "midplane", "base": "xy", "other": id(higher)}),
        );
        assert!((plane(&d, mid).origin[2] - 10.0).abs() < 1e-9);
        assert!(
            command(
                &d,
                "model.plane",
                &json!({"how": "midplane", "base": "xy", "other": "xz"})
            )
            .is_err()
        );
        let across = run(
            &mut d,
            "model.plane",
            json!({"how": "normal_to_line", "points": [[0, 0, 0], [0, 10, 0]], "origin": [0, 4, 0]}),
        );
        let p = plane(&d, across);
        assert!(near(p.normal(), [0.0, 1.0, 0.0]) && near(p.origin, [0.0, 4.0, 0.0]));
        let lp = run(
            &mut d,
            "model.plane",
            json!({"how": "line_point", "points": [[0, 0, 0], [10, 0, 0]], "origin": [0, 0, 7]}),
        );
        assert!(plane(&d, lp).normal()[1].abs() > 0.999);
        // A sketch lies on a construction plane.
        let s = run(&mut d, "sketch.new", json!({"plane": id(up)}));
        match &d.step(s).map(|s| &s.operation) {
            Some(Operation::Sketch { sketch }) => {
                assert!((sketch.plane.origin[2] - 15.0).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
        assert!(command(&d, "sketch.new", &json!({"plane": "d99"})).is_err());
        // The model rebuilds with no body and no error.
        let mut model = crate::Model::new();
        model.rebuild_all(&d);
        assert!(model.errors().is_empty() && model.bodies().is_empty());
    }

    #[test]
    fn five_ways_to_an_axis() {
        let mut d = Document::new();
        let a = run(
            &mut d,
            "model.axis",
            json!({"how": "two_points", "points": [[0, 0, 0], [0, 0, 5]]}),
        );
        assert!(near(axis(&d, a).1, [0.0, 0.0, 1.0]));
        let b = run(
            &mut d,
            "model.axis",
            json!({"how": "point_direction", "origin": [1, 1, 1], "direction": [3, 0, 0]}),
        );
        assert!(near(axis(&d, b).1, [1.0, 0.0, 0.0]));
        let c = run(
            &mut d,
            "model.axis",
            json!({"how": "planes", "base": "xy", "other": "xz"}),
        );
        let (o, dir) = axis(&d, c);
        assert!(dir[0].abs() > 0.999 && o[1].abs() < 1e-9 && o[2].abs() < 1e-9);
        let n = run(
            &mut d,
            "model.axis",
            json!({"how": "normal", "base": "xy", "origin": [3, 4, 9]}),
        );
        assert!(near(axis(&d, n).0, [3.0, 4.0, 0.0]));
        let w = run(&mut d, "model.axis", json!({"how": "world", "axis": "y"}));
        assert!(near(axis(&d, w).1, [0.0, 1.0, 0.0]));
        // A plane at an angle round an axis step.
        let t = run(
            &mut d,
            "model.plane",
            json!({"how": "angle", "line": format!("d{}", b.0), "degrees": 45}),
        );
        let normal = plane(&d, t).normal();
        assert!(
            (normal[2] - 45f64.to_radians().cos()).abs() < 1e-9,
            "{normal:?}"
        );
        assert!(
            command(
                &d,
                "model.axis",
                &json!({"how": "planes", "base": "xy", "other": "xy"})
            )
            .is_err()
        );
    }
}

mod face_steps {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};

    use crate::commands::{apply, command};
    use crate::{Document, Model, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    fn volume(d: &Document) -> f64 {
        let mut model = Model::new();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        model
            .bodies()
            .values()
            .map(|b| b.mass_properties(0.01).volume)
            .sum()
    }

    #[test]
    fn offset_delete_and_draft_are_steps() {
        let mut d = Document::new();
        let b = run(&mut d, "model.box", json!({"size": [40, 40, 10]}));
        let id = format!("b{}", b.0);
        run(
            &mut d,
            "model.hole",
            json!({"body": id, "at": [20, 20, 10], "diameter": 10}),
        );
        let holed = volume(&d);
        // Hole 2 mm narrower in radius, then filled.
        let narrow = run(
            &mut d,
            "model.offset_faces",
            json!({"body": id, "faces": [[25, 20, 5]], "distance": 2}),
        );
        assert!(volume(&d) > holed + 100.0);
        d.replace(
            narrow,
            command(
                &d,
                "model.delete_faces",
                &json!({"body": id, "faces": [[25, 20, 5]]}),
            )
            .unwrap()
            .operation,
        );
        assert!((volume(&d) - 16_000.0).abs() < 3.0, "{}", volume(&d));
        // A side drafted 5°.
        run(
            &mut d,
            "model.draft",
            json!({"body": id, "faces": [[40, 20, 5]], "degrees": 5}),
        );
        let wedge = 0.5 * 10.0 * 10.0 * 5f64.to_radians().tan() * 40.0;
        assert!(
            (volume(&d) - (16_000.0 - wedge)).abs() < 3.0,
            "{}",
            volume(&d)
        );
        // Wrong input is refused before a step is made.
        for (name, args) in [
            (
                "model.draft",
                json!({"body": id, "faces": [[40, 20, 5]], "degrees": 60}),
            ),
            (
                "model.draft",
                json!({"body": id, "faces": [], "degrees": 5}),
            ),
            (
                "model.offset_faces",
                json!({"body": id, "faces": [[0, 0, 10]], "distance": 0}),
            ),
            (
                "model.delete_faces",
                json!({"body": "b99", "faces": [[0, 0, 10]]}),
            ),
        ] {
            assert!(command(&d, name, &args).is_err(), "{name} {args}");
        }
    }
}

mod variables {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use crate::commands::{apply, command};
    use crate::{Document, Model};

    fn volume(document: &Document) -> f64 {
        let mut model = Model::new();
        model.rebuild_all(document);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        model
            .bodies()
            .values()
            .map(|b| b.mass_properties(0.01).volume)
            .sum()
    }

    #[test]
    fn a_step_follows_its_variables() {
        let mut d = Document::new();
        d.set_variable("w", "20", None).unwrap();
        d.set_variable("h", "w / 2", Some("half the width"))
            .unwrap();
        let c = command(&d, "model.box", &json!({"size": ["w", "w", "h"]})).unwrap();
        assert!(c.source.is_some());
        apply(&mut d, c);
        assert!((volume(&d) - 4000.0).abs() < 1e-6);
        d.set_variable("w", "10", None).unwrap();
        assert!((volume(&d) - 500.0).abs() < 1e-6);
        // Saved and read back, the step still follows.
        let text = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&text).unwrap();
        assert_eq!(back.variables.len(), 2);
        assert!(back.steps[0].source.is_some());
        // Plain numbers keep no command.
        let c = command(&d, "model.box", &json!({"size": [1, "2,5", 3]})).unwrap();
        assert!(c.source.is_none());
    }

    #[test]
    fn names_are_checked_renamed_and_deleted() {
        let mut d = Document::new();
        for bad in ["1x", "sin", "b2", "a-b", ""] {
            assert!(d.set_variable(bad, "1", None).is_err(), "{bad}");
        }
        assert!(d.set_variable("t", "nope + 1", None).is_err());
        d.set_variable("t", "3", None).unwrap();
        d.set_variable("r", "t * 2", None).unwrap();
        let c = command(&d, "model.cylinder", &json!({"radius": "r", "height": "t"})).unwrap();
        let id = apply(&mut d, c);
        d.rename_variable("t", "thick").unwrap();
        assert_eq!(d.variables[1].expression, "thick * 2");
        assert_eq!(d.uses_of("thick"), vec![id]);
        assert!(d.steps[0].binding_error.is_none());
        // Deleting a variable a step uses leaves the step with an error.
        d.delete_variable("r").unwrap();
        assert!(d.steps[0].binding_error.is_some());
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert_eq!(model.errors().len(), 1);
        // A wrong expression in a command is refused with why.
        let e = command(&d, "model.box", &json!({"size": ["x", 1, 1]})).unwrap_err();
        assert_eq!(e.code, "bad_expression");
    }
}

mod variable_commands {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use crate::Document;
    use crate::proposal::{Author, Proposal};

    #[test]
    fn a_proposal_sets_a_variable_uses_it_and_takes_it_back() {
        let mut p = Proposal::new(Document::new(), Author::Chat);
        p.run("var.set", &json!({"name": "wall", "expression": "2"}))
            .unwrap();
        p.run("model.box", &json!({"size": ["10*wall", 10, "wall"]}))
            .unwrap();
        p.run("var.set", &json!({"name": "wall", "expression": "3"}))
            .unwrap();
        let crate::Operation::Primitive { primitive, .. } = &p.document.steps[0].operation else {
            unreachable!()
        };
        assert!(format!("{primitive:?}").contains("30.0"), "{primitive:?}");
        assert!(p.undo());
        assert_eq!(p.document.variables[0].expression, "2");
        let e = p
            .run("var.rename", &json!({"name": "nope", "to": "x"}))
            .unwrap_err();
        assert_eq!(e.code, "bad_variable");
        assert_eq!(
            crate::commands::command(&p.document, "var.delete", &json!({"name": "wall"}))
                .unwrap_err()
                .code,
            "not_a_step"
        );
    }
}

mod timeline {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use crate::commands::{apply, command};
    use crate::{Document, Model};

    fn add(d: &mut Document, name: &str, args: serde_json::Value) -> crate::StepId {
        let c = command(d, name, &args).unwrap();
        apply(d, c)
    }

    #[test]
    fn rolling_back_keeps_later_steps_unbuilt_and_new_steps_go_at_the_marker() {
        let mut d = Document::new();
        let a = add(&mut d, "model.box", json!({"size": [10, 10, 10]}));
        let b = add(
            &mut d,
            "model.sphere",
            json!({"radius": 3, "at": [30, 0, 0]}),
        );
        d.roll_back_to(Some(a));
        let mut m = Model::new();
        m.rebuild_all(&d);
        assert_eq!(m.bodies().len(), 1);
        assert_eq!(m.states().len(), 1);
        // A new step goes after the marker, and the marker follows it.
        let c = add(
            &mut d,
            "model.cylinder",
            json!({"radius": 2, "height": 4, "at": [-20, 0, 0]}),
        );
        assert_eq!(
            d.steps.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![a, c, b]
        );
        assert_eq!(d.rollback, Some(c));
        m.rebuild_all(&d);
        assert_eq!(m.bodies().len(), 2);
        // Back to the end: everything built; saved and read back the same.
        d.roll_back_to(None);
        m.rebuild_all(&d);
        assert_eq!(m.bodies().len(), 3);
        d.roll_back_to(Some(b));
        assert_eq!(d.rollback, None, "the last step is the end");
        // Suppress and delete.
        assert!(d.set_suppressed(c, true));
        m.rebuild_all(&d);
        assert_eq!(m.bodies().len(), 2);
        d.roll_back_to(Some(c));
        assert!(d.delete_step(c));
        assert_eq!(d.rollback, Some(a));
        let text = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&text).unwrap();
        assert_eq!(back.rollback, Some(a));
    }
}

mod perf {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeSet;
    use std::time::Duration;

    use serde_json::json;

    use crate::commands::{apply, command};
    use crate::perf::{Hint, report};
    use crate::{Document, Model};

    #[test]
    fn the_slowest_step_comes_first_with_its_hints() {
        let mut d = Document::new();
        d.set_variable("n", "20", None).unwrap();
        let c = command(&d, "model.box", &json!({"size": [4, 4, 4]})).unwrap();
        let b = apply(&mut d, c);
        let c = command(
            &d,
            "model.pattern_linear",
            &json!({"body": "b1", "count": "n", "spacing": 6, "direction": [1, 0, 0]}),
        )
        .unwrap();
        let p = apply(&mut d, c);
        let mut m = Model::new();
        m.rebuild_all(&d);
        let mut states = m.states();
        // Times are measured; set them to known values for the check.
        states[0].time = Duration::from_millis(5);
        states[1].time = Duration::from_millis(95);
        let rows = report(&d, &states, &BTreeSet::from([b]));
        assert_eq!(rows[0].step, p);
        assert!((rows[0].share - 0.95).abs() < 1e-9);
        assert!(rows[0].hints.contains(&Hint::ManyCopies));
        assert!(rows[0].hints.contains(&Hint::OnMesh));
        assert!(rows[0].hints.contains(&Hint::FollowsVariables));
        assert_eq!(rows[1].number, 1);
    }
}

mod requirements {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use serde_json::json;

    use crate::commands::{apply, command};
    use crate::requirements::{Rule, Status, change, check};
    use crate::{Document, Model};

    fn build(d: &Document) -> crate::Bodies {
        let mut m = Model::new();
        m.rebuild_all(d);
        m.bodies()
    }

    #[test]
    fn requirements_pass_and_fail_and_follow_variables() {
        let mut d = Document::new();
        d.set_variable("bed", "50", None).unwrap();
        let c = command(&d, "model.box", &json!({"size": [40, 20, 10]})).unwrap();
        apply(&mut d, c);
        let fits = d
            .add_requirement(
                Rule::FitsBed {
                    x: "bed".into(),
                    y: "30".into(),
                    z: "bed".into(),
                },
                "printer",
            )
            .unwrap();
        let volume = change(
            &mut d,
            "req.add",
            &json!({"rule": {"kind": "volume_max", "limit": 5}}),
        )
        .unwrap();
        let tall = d
            .add_requirement(
                Rule::SizeMax {
                    body: None,
                    axis: crate::requirements::Axis::Z,
                    limit: "12".into(),
                },
                "",
            )
            .unwrap();
        let outcome = check(&d, &build(&d));
        let get = |id| outcome.iter().find(|(i, _)| *i == id).unwrap().1.clone();
        assert!(get(fits).passed());
        // 8 cm³ is more than 5.
        assert!(matches!(get(volume), Status::Fail { actual, .. } if (actual - 8.0).abs() < 1e-6));
        assert!(get(tall).passed());
        // A smaller bed: the box no longer fits either way round.
        d.set_variable("bed", "35", None).unwrap();
        let outcome = check(&d, &build(&d));
        assert!(!outcome.iter().find(|(i, _)| *i == fits).unwrap().1.passed());
        // Saved and read back.
        let text = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&text).unwrap();
        assert_eq!(back.requirements, d.requirements);
        // A limit without a value is refused; deleting works by id.
        assert!(
            change(
                &mut d,
                "req.add",
                &json!({"rule": {"kind": "bodies_max", "limit": "nope"}})
            )
            .is_err()
        );
        change(&mut d, "req.delete", &json!({"id": volume})).unwrap();
        assert_eq!(d.requirements.len(), 2);
    }

    #[test]
    fn overlapping_bodies_collide_and_apart_ones_do_not() {
        let mut d = Document::new();
        for at in [[0, 0, 0], [5, 0, 0]] {
            let c = command(&d, "model.box", &json!({"size": [10, 10, 10], "at": at})).unwrap();
            apply(&mut d, c);
        }
        let c = command(
            &d,
            "model.box",
            &json!({"size": [4, 4, 4], "at": [100, 0, 0]}),
        )
        .unwrap();
        apply(&mut d, c);
        let id = d.add_requirement(Rule::NoCollision, "").unwrap();
        let outcome = check(&d, &build(&d));
        match &outcome[0].1 {
            Status::Collides(pairs) => assert_eq!(pairs.len(), 1),
            other => panic!("{other:?} for {id}"),
        }
    }
}

mod versions_and_autosave {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use crate::autosave::{Autosave, orphans};
    use crate::commands::{apply, command};
    use crate::{Document, file};

    fn add_box(d: &mut Document, size: f64) {
        let c = command(d, "model.box", &json!({"size": [size, size, size]})).unwrap();
        apply(d, c);
    }

    #[test]
    fn going_back_to_a_version_keeps_the_current_state_as_a_version() {
        let mut d = Document::new();
        add_box(&mut d, 10.0);
        let first = d.save_version("one box");
        add_box(&mut d, 5.0);
        d.restore_version(first, "before going back").unwrap();
        assert_eq!(d.steps.len(), 1);
        assert_eq!(d.versions.len(), 2);
        let kept = d.versions[1].id;
        assert_eq!(d.version_document(kept).unwrap().steps.len(), 2);
        // A new step gets an id not used in any version.
        add_box(&mut d, 3.0);
        assert_eq!(d.steps[1].id.0, 3);
        // Through a file and back.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.shapeit");
        file::save(&d, &path).unwrap();
        let back = file::load(&path).unwrap();
        assert_eq!(back.versions, d.versions);
        d.delete_version(first).unwrap();
        assert!(d.delete_version(first).is_err());
    }

    #[test]
    fn a_copy_left_by_a_dead_run_is_found_and_a_live_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = Document::new();
        add_box(&mut d, 10.0);
        let live = Autosave::start(dir.path()).unwrap();
        live.write(&d, None, "Untitled").unwrap();
        assert!(orphans(dir.path()).is_empty(), "held by this run");
        // A crashed run: its copy stays and nobody holds it.
        let crashed = Autosave::start(dir.path()).unwrap();
        crashed
            .write(
                &d,
                Some(std::path::Path::new("C:/parts/bracket.shapeit")),
                "bracket",
            )
            .unwrap();
        crashed.abandon();
        let found = orphans(dir.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].meta.title, "bracket");
        assert_eq!(found[0].load().unwrap().steps.len(), 1);
        found[0].discard();
        assert!(orphans(dir.path()).is_empty());
        // A clean end removes the copy.
        let p = live.path().to_owned();
        drop(live);
        assert!(!p.exists());
    }
}

mod variants {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use crate::commands::{apply, command};
    use crate::{Document, StepId};

    fn add(d: &mut Document, size: f64) -> StepId {
        let c = command(d, "model.box", &json!({"size": [size, size, size]})).unwrap();
        apply(d, c)
    }

    fn sizes(steps: &[crate::model::Step]) -> Vec<String> {
        steps
            .iter()
            .map(|s| serde_json::to_string(&s.operation).unwrap())
            .collect()
    }

    #[test]
    fn variants_share_their_start_and_differ_after() {
        let mut d = Document::new();
        let base = add(&mut d, 10.0);
        add(&mut d, 5.0);
        let b =
            crate::variants::change(&mut d, "variant.create", &json!({"from": base.0})).unwrap();
        let b = u32::try_from(b).unwrap();
        assert_eq!(d.variants.len(), 2);
        assert_eq!(d.variants[0].name, "A");
        assert_eq!(d.variants[1].name, "B");
        // B shares the first box and has its own copy of the second.
        assert_eq!(d.steps.len(), 2);
        assert_ne!(d.steps[1].id.0, 2);
        let own = command(&d, "model.box", &json!({"size": [7, 7, 7]})).unwrap();
        d.steps[1].operation = own.operation;
        // A change to the shared box made in B reaches A.
        let edited = command(&d, "model.box", &json!({"size": [12, 12, 12]})).unwrap();
        d.steps[0].operation = edited.operation;
        let in_b = sizes(&d.steps);
        d.switch_variant(1).unwrap();
        assert_eq!(d.steps.len(), 2);
        assert_eq!(sizes(&d.steps)[0], in_b[0], "the shared step was changed");
        assert_ne!(sizes(&d.steps)[1], in_b[1], "A keeps its own second step");
        // And back: B kept its own step.
        d.switch_variant(b).unwrap();
        assert_eq!(sizes(&d.steps), in_b);
        // A variant from the first step copies the second as a step of
        // its own: a new id, pointing at its own copies.
        d.switch_variant(1).unwrap();
        let sub = command(
            &d,
            "model.subtract",
            &json!({"target": "b1", "tools": ["b2"]}),
        )
        .unwrap();
        apply(&mut d, sub);
        let c = d.create_variant(Some(d.steps[0].id), "", true).unwrap();
        assert_eq!(d.variants.last().unwrap().name, "В");
        let ids: Vec<u64> = d.steps.iter().map(|s| s.id.0).collect();
        assert_eq!(ids[0], 1);
        assert!(ids[1] > 4 && ids[2] > 4, "{ids:?}");
        let op = serde_json::to_string(&d.steps[2].operation).unwrap();
        assert!(op.contains(&ids[1].to_string()), "{op}");
        d.delete_step(d.steps[1].id);
        assert_eq!(
            d.variant_document(1).unwrap().steps.len(),
            3,
            "A keeps its own"
        );
        d.switch_variant(c).unwrap();
        d.delete_variant(c).ok();
        d.switch_variant(b).unwrap();
        d.delete_variant(c).unwrap();
        // A step copied from B to A arrives with a new id.
        let copied = d.copy_step_to_variant(d.steps[1].id, 1).unwrap();
        let a = d.variant_document(1).unwrap();
        assert_eq!(a.steps.len(), 4);
        assert_eq!(a.steps[3].id, copied);
        // The one in use cannot be deleted; another can, and the last one
        // left is the plain history again.
        assert!(d.delete_variant(b).is_err());
        d.delete_variant(1).unwrap();
        assert!(d.variants.is_empty());
        assert_eq!(d.variant, 0);
        assert_eq!(d.steps.len(), 2);
    }

    #[test]
    fn a_proposal_can_be_a_variant_of_its_own() {
        let mut d = Document::new();
        add(&mut d, 10.0);
        let mut p = crate::proposal::Proposal::new(d.clone(), crate::proposal::Author::Chat);
        p.run("variant.create", &json!({"name": "lighter"}))
            .unwrap();
        p.run("model.sphere", &json!({"radius": 3})).unwrap();
        assert_eq!(p.document.variants.len(), 2);
        assert_eq!(p.document.active_variant().unwrap().name, "lighter");
        // The main variant is as it was.
        assert_eq!(p.document.variant_document(1).unwrap().steps.len(), 1);
    }
}

mod design_table {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use crate::Document;
    use crate::commands::{apply, command};
    use crate::design_table::{DesignTable, TableError};

    fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
            .collect()
    }

    #[test]
    fn a_row_sets_the_variables_and_the_model_follows() {
        let mut d = Document::new();
        d.set_variable("size", "10", None).unwrap();
        let c = command(&d, "model.box", &json!({"size": ["size", "size", "size"]})).unwrap();
        apply(&mut d, c);
        d.table = Some(
            DesignTable::from_grid(&grid(&[
                &["Исполнение", "size", "wall"],
                &["Малый", "5,5", "2"],
                &["Большой", "20", ""],
            ]))
            .unwrap(),
        );
        let t = d.table.as_ref().unwrap();
        assert_eq!(t.rows[0].values, ["5.5", "2"]);
        d.apply_table_row(0).unwrap();
        assert_eq!(
            d.variables
                .iter()
                .find(|v| v.name == "size")
                .unwrap()
                .expression,
            "5.5"
        );
        assert!(d.variables.iter().any(|v| v.name == "wall"), "added");
        let op = serde_json::to_string(&d.steps[0].operation).unwrap();
        assert!(op.contains("5.5"), "{op}");
        // By name through the command; an empty cell leaves wall alone.
        crate::variables::change(&mut d, "var.configuration", &json!({"row": "Большой"})).unwrap();
        assert_eq!(d.table.as_ref().unwrap().active, Some(1));
        assert_eq!(
            d.variables
                .iter()
                .find(|v| v.name == "wall")
                .unwrap()
                .expression,
            "2"
        );
        // Out and back with decimal commas.
        let out = d.table.as_ref().unwrap().to_grid("Исполнение", true);
        assert_eq!(out[1], ["Малый", "5,5", "2"]);
        assert_eq!(
            DesignTable::from_grid(&out).unwrap().rows,
            d.table.as_ref().unwrap().rows
        );
        // A new row holds the values now.
        d.add_table_row("Средний");
        assert_eq!(d.table.as_ref().unwrap().rows[2].values, ["20", "2"]);
    }

    #[test]
    fn bad_tables_are_refused_with_the_reason() {
        assert_eq!(
            DesignTable::from_grid(&grid(&[&["name"]])),
            Err(TableError::NoColumns)
        );
        assert!(matches!(
            DesignTable::from_grid(&grid(&[&["name", "2x"], &["a", "1"]])),
            Err(TableError::BadColumn(..))
        ));
        assert_eq!(
            DesignTable::from_grid(&grid(&[&["name", "a", "a"], &["x", "1", "2"]])),
            Err(TableError::Twice("a".into()))
        );
        assert_eq!(
            DesignTable::from_grid(&grid(&[&["name", "a"]])),
            Err(TableError::NoRows)
        );
        // A value that is no expression leaves every variable as it was.
        let mut d = Document::new();
        d.set_variable("a", "1", None).unwrap();
        d.table =
            Some(DesignTable::from_grid(&grid(&[&["n", "a", "b"], &["x", "2", "1+"]])).unwrap());
        assert!(d.apply_table_row(0).is_err());
        assert_eq!(d.variables.len(), 1);
        assert_eq!(d.variables[0].expression, "1");
    }
}

mod sheet_steps {
    #![allow(clippy::panic, clippy::unwrap_used)]
    use serde_json::{Value, json};

    use crate::commands::{apply, command};
    use crate::{Document, Model, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    #[test]
    fn a_tray_is_built_unfolded_and_saved() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({"plane": "xy"}));
        run(
            &mut d,
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [80, 50]}),
        );
        let body = run(
            &mut d,
            "sheet.base",
            json!({"sketch": "s1", "thickness": 1.5, "material": "aluminium"}),
        );
        for at in [
            [40.0, 0.0, 0.0],
            [80.0, 25.0, 0.0],
            [40.0, 50.0, 0.0],
            [0.0, 25.0, 0.0],
        ] {
            run(
                &mut d,
                "sheet.flange",
                json!({"body": format!("b{}", body.0), "at": at, "length": 20, "inset": 2}),
            );
        }
        run(
            &mut d,
            "sketch.new",
            json!({"plane": "xy", "origin": [0, 0, 1.5]}),
        );
        let hole = d.steps.last().unwrap().id;
        run(
            &mut d,
            "sketch.circle",
            json!({"sketch": format!("s{}", hole.0), "center": [40, 25], "radius": 6}),
        );
        run(
            &mut d,
            "sheet.cut",
            json!({"body": format!("b{}", body.0), "sketch": format!("s{}", hole.0)}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        assert_eq!(model.bodies().len(), 1);
        let (sheet, flat, _) = crate::sheet::flat_of(&d, body).unwrap();
        assert_eq!(flat.table.len(), 4);
        assert_eq!(flat.cuts.len(), 1);
        assert!((sheet.gauge.k_factor - 0.43).abs() < 1e-9);
        // The file keeps the steps and reads back the same.
        let text = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&text).unwrap();
        assert_eq!(back.steps, d.steps);
        // A fifth flange on a used edge fails as a step, not the model.
        run(
            &mut d,
            "sheet.flange",
            json!({"body": format!("b{}", body.0), "at": [40, 0, 0], "length": 10}),
        );
        model.rebuild_all(&d);
        assert_eq!(model.errors().len(), 1);
        assert_eq!(model.bodies().len(), 1);
    }

    #[test]
    fn sheet_commands_check_what_they_get() {
        let mut d = Document::new();
        run(&mut d, "sketch.new", json!({"plane": "xy"}));
        run(
            &mut d,
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [80, 50]}),
        );
        assert!(command(&d, "sheet.base", &json!({"sketch": "s1", "thickness": 0})).is_err());
        let box_ = run(&mut d, "model.box", json!({"size": [10, 10, 10]}));
        assert!(
            command(
                &d,
                "sheet.flange",
                &json!({"body": format!("b{}", box_.0), "at": [0, 0, 0], "length": 10})
            )
            .is_err()
        );
    }
}

#[test]
fn print_requirements_count_parts_only() {
    use crate::requirements::{Status, check};

    let mut document = Document::default();
    for at in [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]] {
        document.push(Operation::Primitive {
            primitive: shapeit_core::Primitive::Box {
                size: [20.0, 20.0, 20.0],
            },
            at,
        });
    }
    let second = document.steps[1].id;
    document.looks.entry(second).or_default().extruder = 2;
    for rule in [
        r#"{"kind":"print_cost_max","limit":"100","price":"20"}"#,
        r#"{"kind":"print_time_max","limit":"0.1"}"#,
        r#"{"kind":"colours_max","limit":"1"}"#,
    ] {
        let rule: serde_json::Value = serde_json::from_str(rule).unwrap();
        document
            .add_requirement(serde_json::from_value(rule).unwrap(), "")
            .unwrap();
    }
    let mut model = crate::Model::new();
    model.rebuild_all(&document);
    let bodies = model.bodies();
    let passed: Vec<bool> = check(&document, &bodies)
        .iter()
        .map(|(_, s)| s.passed())
        .collect();
    assert_eq!(passed, [true, false, false]);
    // As a modifier the second body is not printed: one colour is left.
    document.looks.entry(second).or_default().print = crate::PrintRole::Modifier;
    let status = check(&document, &bodies);
    assert!(matches!(status[2].1, Status::Pass { .. }), "{status:?}");
}

/// A shaft and its twelve cam lobes, cut from a real model. The kernel
/// cannot unite them in every order; the step must not depend on the order
/// they were picked in.
#[test]
fn a_union_does_not_depend_on_the_order_picked() {
    let path = std::path::Path::new("tests/fixtures/camshaft.shapeit");
    let mut doc = crate::file::load(path).unwrap();
    let shaft = crate::StepId(186);
    // The last lobe first, as a range selected with the mouse gave them.
    let tools = [204, 188, 189, 191, 192, 194, 195, 197, 198, 200, 201, 203]
        .map(crate::StepId)
        .to_vec();
    doc.push(crate::Operation::Boolean {
        operation: shapeit_core::Boolean::Union,
        target: shaft,
        tools,
        keep_tools: false,
    });
    let mut model = crate::regen::Model::new();
    model.rebuild_all(&doc);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    assert_eq!(model.bodies().len(), 1);
}

mod built_only_when_touched {
    #![allow(clippy::panic)]
    use serde_json::{Value, json};
    use shapeit_core::Primitive;

    use crate::commands::{apply, command};
    use crate::{Document, Model, Operation, StepId};

    fn run(d: &mut Document, name: &str, args: Value) -> StepId {
        let c = command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        apply(d, c)
    }

    fn cube(d: &mut Document, size: f64, x: f64) -> StepId {
        d.push(Operation::Primitive {
            primitive: Primitive::Box { size: [size; 3] },
            at: [x, 0.0, 0.0],
        })
    }

    fn shift(d: &mut Document, body: StepId, by: f64) -> StepId {
        d.push(Operation::Move {
            bodies: vec![body],
            offset: [by, 0.0, 0.0],
        })
    }

    /// Where each body lies and how big it is.
    fn shape(model: &Model) -> Vec<(StepId, i64, i64)> {
        model
            .bodies()
            .iter()
            .map(|(id, b)| {
                let mass = b.mass_properties(0.01);
                (*id, mass.volume.round() as i64, mass.min[0].round() as i64)
            })
            .collect()
    }

    fn afresh(d: &Document) -> Vec<(StepId, i64, i64)> {
        let mut model = Model::new();
        model.rebuild_all(d);
        shape(&model)
    }

    /// The model brought up to `d`, and how many steps that ran.
    fn cost(model: &mut Model, d: &Document) -> usize {
        let before = model.runs();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        assert_eq!(shape(model), afresh(d), "as built from the start");
        model.runs() - before
    }

    #[test]
    fn a_change_to_one_body_leaves_the_others_alone() {
        let mut d = Document::new();
        let first = cube(&mut d, 10.0, 0.0);
        let second = cube(&mut d, 5.0, 100.0);
        for _ in 0..30 {
            shift(&mut d, first, 1.0);
        }
        let last = shift(&mut d, second, 1.0);
        let mut model = Model::new();
        assert_eq!(cost(&mut model, &d), 33);

        // The second body is made anew: it and its one move, though thirty
        // steps of the first lie between them.
        let before = d.clone();
        d.replace(
            second,
            Operation::Primitive {
                primitive: Primitive::Box { size: [6.0; 3] },
                at: [100.0, 0.0, 0.0],
            },
        );
        assert_eq!(cost(&mut model, &d), 2);
        // Going back and forth again is free.
        assert_eq!(cost(&mut model, &before), 0, "undo");
        assert_eq!(cost(&mut model, &d), 0, "redo");

        // A step put in the middle, taken out again, one removed.
        let mut inserted = d.clone();
        let extra = shift(&mut inserted, second, 2.0);
        assert_eq!(cost(&mut model, &inserted), 1);
        inserted.steps.retain(|s| s.id != extra && s.id != last);
        // The bare cube was last a result far back and has been let go:
        // its one step is run for it, and nothing of the other body.
        assert_eq!(cost(&mut model, &inserted), 1);
    }

    #[test]
    fn a_linked_copy_follows_its_original_and_no_other_does() {
        let mut d = Document::new();
        let original = cube(&mut d, 10.0, 0.0);
        let other = cube(&mut d, 4.0, 200.0);
        let copy = run(
            &mut d,
            "model.copy",
            json!({"body": format!("b{}", original.0), "offset": [50, 0, 0], "linked": true}),
        );
        shift(&mut d, copy, 5.0);
        let grown = shift(&mut d, other, 1.0);
        let mut model = Model::new();
        cost(&mut model, &d);
        assert_eq!(model.links().get(&copy), Some(&original));

        let mut moved = d.clone();
        moved.replace(
            grown,
            Operation::Move {
                bodies: vec![other],
                offset: [2.0, 0.0, 0.0],
            },
        );
        assert_eq!(
            cost(&mut model, &moved),
            1,
            "the copy is none of its concern"
        );

        d.replace(
            original,
            Operation::Primitive {
                primitive: Primitive::Box { size: [12.0; 3] },
                at: [0.0; 3],
            },
        );
        // The original, the copy of it and the move of the copy, which
        // changes where the copy stands and so reads it.
        assert_eq!(cost(&mut model, &d), 3);
        assert_eq!(model.links().get(&copy), Some(&original));
    }

    #[test]
    fn a_part_has_its_own_history() {
        let mut d = Document::new();
        let block = cube(&mut d, 10.0, 0.0);
        let other = cube(&mut d, 4.0, 200.0);
        let boss = cube(&mut d, 2.0, 10.0);
        let raised = shift(&mut d, boss, -1.0);
        let moved = shift(&mut d, other, 1.0);
        let union = run(
            &mut d,
            "model.union",
            json!({"target": format!("b{}", block.0), "tools": [format!("b{}", boss.0)]}),
        );
        let copy = run(
            &mut d,
            "model.copy",
            json!({"body": format!("b{}", block.0), "offset": [50, 0, 0], "linked": true}),
        );
        let later = shift(&mut d, block, 0.5);
        let of = |body| {
            crate::history_of(&d, &[body])
                .into_iter()
                .collect::<Vec<_>>()
        };
        // What was joined into the block is part of its history.
        assert_eq!(of(block), [block, boss, raised, union, later]);
        assert_eq!(of(other), [other, moved]);
        // The linked copy: how its original was made, and follows.
        assert_eq!(of(copy), [block, boss, raised, union, copy, later]);
    }

    #[test]
    fn a_body_from_the_file_is_changed_without_building_the_rest() {
        let mut d = Document::new();
        let first = cube(&mut d, 10.0, 0.0);
        let second = cube(&mut d, 5.0, 100.0);
        for _ in 0..50 {
            shift(&mut d, first, 1.0);
        }
        shift(&mut d, second, 1.0);
        for _ in 0..30 {
            shift(&mut d, first, 1.0);
        }
        let mut built = Model::new();
        built.rebuild_all(&d);
        let bytes = built.snapshot(&d).unwrap_or_else(|| panic!("a cache"));

        let mut opened = Model::new();
        assert_eq!(opened.restore(&d, &bytes), d.steps.len());
        assert_eq!(cost(&mut opened, &d), 0, "as it was saved");
        d.replace(
            second,
            Operation::Primitive {
                primitive: Primitive::Box { size: [6.0; 3] },
                at: [100.0, 0.0, 0.0],
            },
        );
        assert_eq!(cost(&mut opened, &d), 2);
        // Far back in the first body: built again from the start of that
        // body, and the second is not touched.
        let early = d.steps[5].id;
        d.replace(
            early,
            Operation::Move {
                bodies: vec![first],
                offset: [3.0, 0.0, 0.0],
            },
        );
        let ran = cost(&mut opened, &d);
        assert!((76..=81).contains(&ran), "{ran}");
    }
}

#[test]
fn a_fixed_body_takes_the_sketches_of_its_history_with_it() {
    use crate::commands::{apply, command};
    let mut d = Document::new();
    let run = |d: &mut Document, name: &str, args: serde_json::Value| {
        let c = command(d, name, &args).unwrap();
        apply(d, c)
    };
    let profile = |d: &mut Document, at: f64, size: f64| {
        let sketch = run(d, "sketch.new", serde_json::json!({}));
        let id = format!("s{}", sketch.0);
        run(
            d,
            "sketch.rectangle",
            serde_json::json!({"sketch": id, "corner": [at, 0], "opposite": [at + size, size]}),
        );
        (id, sketch)
    };
    let (first, _) = profile(&mut d, 0.0, 10.0);
    let block = run(
        &mut d,
        "model.extrude",
        serde_json::json!({"sketch": first, "distance": 10}),
    );
    let (second, _) = profile(&mut d, 2.0, 4.0);
    let boss = run(
        &mut d,
        "model.extrude",
        serde_json::json!({"sketch": second, "distance": 14, "combine": "new"}),
    );
    // Drawn and not built from: it stays.
    let (_, spare) = profile(&mut d, 30.0, 2.0);
    run(
        &mut d,
        "model.union",
        serde_json::json!({"target": format!("b{}", block.0), "tools": [format!("b{}", boss.0)]}),
    );
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let out = crate::fix::fix(&d, block, &model.bodies()[&block]).unwrap();
    let left: Vec<StepId> = out.steps.iter().map(|s| s.id).collect();
    // The fixed body stands where its last step did.
    assert_eq!(left, [spare, block]);
}

#[test]
fn overlapping_shapes_of_one_sketch_are_swept_as_one() {
    use serde_json::json;
    let mut doc = crate::model::Document::new();
    let run = |doc: &mut crate::model::Document, name: &str, args: serde_json::Value| {
        let c = crate::commands::command(doc, name, &args).unwrap();
        crate::commands::apply(doc, c);
    };
    run(&mut doc, "sketch.new", json!({"plane": "yz"}));
    let s = format!("s{}", doc.steps[0].id.0);
    for (name, args) in [
        (
            "sketch.circle",
            json!({"sketch": s, "center": [0, 0], "radius": 36}),
        ),
        (
            "sketch.circle",
            json!({"sketch": s, "center": [0, 0], "radius": 28}),
        ),
        (
            "sketch.rectangle",
            json!({"sketch": s, "corner": [28.5, -16], "opposite": [46, 16]}),
        ),
        (
            "sketch.rectangle",
            json!({"sketch": s, "corner": [-46, -16], "opposite": [-28.5, 16]}),
        ),
        (
            "model.extrude",
            json!({"sketch": s, "distance": 29.6, "combine": "new"}),
        ),
    ] {
        run(&mut doc, name, args);
    }
    let mut model = crate::regen::Model::new();
    model.rebuild_all(&doc);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let bodies = model.bodies();
    assert_eq!(bodies.len(), 1);
    let body = bodies.values().next().unwrap();
    assert!(body.is_exact());
    // The ring and the two ears standing out of it.
    let volume = body.mass_properties(0.02).volume;
    assert!((68_000.0..70_000.0).contains(&volume), "{volume}");
}

#[test]
#[allow(clippy::panic)]
fn a_piston_with_ring_grooves_stays_exact() {
    use serde_json::{Value, json};
    fn run(d: &mut crate::model::Document, name: &str, args: Value) -> String {
        let c =
            crate::commands::command(d, name, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        crate::commands::apply(d, c);
        format!("b{}", d.steps.last().unwrap().id.0)
    }
    /// Whether the document rebuilds to exact bodies, and their volume.
    fn state(d: &crate::model::Document) -> (bool, f64) {
        let mut m = crate::regen::Model::new();
        m.rebuild_all(d);
        let v = m
            .bodies()
            .values()
            .map(|b| b.mass_properties(0.05).volume)
            .sum();
        (
            m.errors().is_empty() && m.bodies().iter().all(|(_, b)| b.is_exact()),
            v,
        )
    }
    let sk = |d: &mut crate::model::Document, a: Value| run(d, "sketch.new", a).replace('b', "s");
    let level = |z: f64| json!({"origin": [0,0,z], "normal": [0,0,1], "x_axis": [1,0,0]});
    let poly = |d: &mut crate::model::Document, s: &str, p: Value| {
        run(
            d,
            "sketch.polyline",
            json!({"sketch": s, "closed": true, "points": p}),
        );
    };
    let mut d = crate::model::Document::default();
    let s = sk(&mut d, level(-23.0));
    run(
        &mut d,
        "sketch.circle",
        json!({"sketch": s, "center": [0,0], "radius": 42.95}),
    );
    let body = run(
        &mut d,
        "model.extrude",
        json!({"sketch": s, "distance": 58}),
    );
    let cut = |d: &mut crate::model::Document, s: &str, extra: Value| {
        let mut a = json!({"sketch": s, "combine": "cut", "target": body});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        run(d, "model.extrude", a);
    };
    type Op<'a> = Box<dyn Fn(&mut crate::model::Document) + 'a>;
    let under: Op = Box::new(|d| {
        let s = sk(d, json!({"plane": "yz"}));
        poly(d, &s, json!([[-19, -26], [19, -26], [19, -17], [-19, -17]]));
        cut(d, &s, json!({"distance": 100, "direction": "symmetric"}));
    });
    let crescents: Op = Box::new(|d| {
        let s = sk(d, level(-24.0));
        run(
            d,
            "sketch.circle",
            json!({"sketch": s, "center": [0,0], "radius": 37}),
        );
        run(
            d,
            "sketch.line",
            json!({"sketch": s, "from": [-40,17], "to": [40,17]}),
        );
        run(
            d,
            "sketch.line",
            json!({"sketch": s, "from": [-40,-17], "to": [40,-17]}),
        );
        cut(d, &s, json!({"distance": 50, "regions": [[0,28],[0,-28]]}));
    });
    let slot: Op = Box::new(|d| {
        let s = sk(d, level(-24.0));
        poly(d, &s, json!([[-14, -20], [14, -20], [14, 20], [-14, 20]]));
        cut(d, &s, json!({"distance": 46}));
    });
    let bore: Op = Box::new(|d| {
        let s = sk(d, json!({"plane": "yz"}));
        run(
            d,
            "sketch.circle",
            json!({"sketch": s, "center": [0,0], "radius": 11}),
        );
        cut(d, &s, json!({"distance": 200, "direction": "symmetric"}));
    });
    let clips: Op = Box::new(|d| {
        for x in [31.0, -32.2] {
            let s = sk(
                d,
                json!({"origin": [x,0,0], "normal": [1,0,0], "x_axis": [0,1,0]}),
            );
            run(
                d,
                "sketch.circle",
                json!({"sketch": s, "center": [0,0], "radius": 11.75}),
            );
            cut(d, &s, json!({"distance": 1.2}));
        }
    });
    let slip: Op = Box::new(|d| {
        for (a, b) in [(33.0, 50.0), (-50.0, -33.0)] {
            let s = sk(d, level(-25.0));
            poly(d, &s, json!([[a, -45], [b, -45], [b, 45], [a, 45]]));
            cut(d, &s, json!({"distance": 13}));
        }
    });
    let ring = |d: &mut crate::model::Document, r: f64, lo: f64, hi: f64| {
        let s = sk(d, level(lo));
        run(
            d,
            "sketch.circle",
            json!({"sketch": s, "center": [0,0], "radius": r}),
        );
        run(
            d,
            "sketch.circle",
            json!({"sketch": s, "center": [0,0], "radius": 46}),
        );
        cut(
            d,
            &s,
            json!({"distance": hi - lo, "regions": [[0.5 * (r + 46.0), 0]]}),
        );
    };
    let g1: Op = Box::new(|d| ring(d, 39.2, 27.2, 29.0));
    let g2: Op = Box::new(|d| ring(d, 39.2, 21.7, 23.5));
    let g3: Op = Box::new(|d| ring(d, 39.6, 15.0, 18.0));
    let holes: Op = Box::new(|d| {
        let s = sk(d, json!({"plane": "xz"}));
        for x in [-9, 0, 9] {
            run(
                d,
                "sketch.circle",
                json!({"sketch": s, "center": [x,16.5], "radius": 1.25}),
            );
        }
        cut(d, &s, json!({"distance": 100, "direction": "symmetric"}));
    });
    let bowl: Op = Box::new(|d| {
        let s = sk(d, level(31.0));
        run(
            d,
            "sketch.circle",
            json!({"sketch": s, "center": [0,0], "radius": 24}),
        );
        cut(d, &s, json!({"distance": 5}));
    });
    // The order a piston is turned and drilled in. Each cut is checked by
    // what it takes away: a wall of a groove once went missing, and the
    // crown with it.
    for (step, op, taken) in [
        ("under", &under, 19068.0),
        ("slot", &slot, 44016.0),
        ("bore", &bore, 21724.0),
        ("slip", &slip, 4343.0),
        ("clips", &clips, 128.0),
        ("crescents", &crescents, 83476.0),
        ("g1", &g1, 1739.0),
        ("g2", &g2, 1741.0),
        ("g3", &g3, 2606.0),
        ("holes", &holes, 78.0),
        ("bowl", &bowl, 7235.0),
    ] {
        let before = state(&d).1;
        op(&mut d);
        let (exact, after) = state(&d);
        assert!(exact, "{step} left the body a mesh");
        assert!(
            (before - after - taken).abs() < 0.02 * taken + 60.0,
            "{step} took {}, not {taken}",
            before - after
        );
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn parts_that_do_not_wait_for_one_another_are_built_alike() {
    let mut doc = crate::Document::new();
    let run = |doc: &mut crate::Document, name: &str, args: serde_json::Value| {
        let command = crate::commands::command(doc, name, &args).unwrap();
        crate::commands::apply(doc, command)
    };
    // Twelve blocks of their own, each then pierced by a rod of its own.
    let mut blocks = Vec::new();
    for i in 0..12 {
        let at = [f64::from(i) * 20.0, 0.0, 0.0];
        let block = run(
            &mut doc,
            "model.box",
            serde_json::json!({"size": [10, 10, 10], "at": at}),
        );
        blocks.push(block);
    }
    for (i, block) in blocks.iter().enumerate() {
        let rod = run(
            &mut doc,
            "model.cylinder",
            serde_json::json!({"radius": 2, "height": 30, "at": [i as f64 * 20.0 + 5.0, 5, -10]}),
        );
        run(
            &mut doc,
            "model.subtract",
            serde_json::json!({
                "target": format!("b{}", block.0),
                "tools": [format!("b{}", rod.0)]
            }),
        );
    }
    let mut model = crate::regen::Model::new();
    model.rebuild_all(&doc);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    // Each step was run once.
    assert_eq!(model.runs(), doc.steps.len());
    let volumes: Vec<f64> = model
        .bodies()
        .values()
        .map(|b| b.mass_properties(0.01).volume)
        .collect();
    assert_eq!(volumes.len(), 12);
    let pierced = 1000.0 - std::f64::consts::PI * 4.0 * 10.0;
    for v in volumes {
        assert!((v - pierced).abs() < 1.0, "{v} against {pierced}");
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn a_rebuild_cut_short_lets_no_body_go() {
    use shapeit_core::isolate::{Cancel, DEFAULT_LIMIT};
    let mut d = crate::Document::new();
    for i in 0..30 {
        let c = crate::commands::command(
            &d,
            "model.box",
            &serde_json::json!({"size": [2, 2, 2], "at": [i * 3, 0, 0]}),
        )
        .unwrap();
        crate::commands::apply(&mut d, c);
    }
    let mut model = crate::Model::new();
    model.set_keep(4);
    model.rebuild_all(&d);
    let built = model.runs();
    // As typing a number does: rebuild after rebuild, each given up on.
    for at in 1..8 {
        model.stop_at = Some(at);
        model.rebuild(&d, DEFAULT_LIMIT, &Cancel::new());
    }
    model.stop_at = None;
    model.rebuild_all(&d);
    assert_eq!(model.runs(), built);
    assert_eq!(model.bodies().len(), 30);
}

/// Going from one old step to the next builds nothing before them again:
/// the bodies round the last change are still there.
#[test]
fn old_steps_next_to_a_change_are_quick_to_change_too() {
    let mut d = crate::Document::new();
    let body = d.push(Operation::Primitive {
        primitive: shapeit_core::Primitive::Box { size: [2.0; 3] },
        at: [0.0; 3],
    });
    for _ in 0..40 {
        d.push(Operation::Move {
            bodies: vec![body],
            offset: [1.0, 0.0, 0.0],
        });
    }
    let mut model = crate::Model::new();
    model.set_keep(8);
    model.rebuild_all(&d);
    let mut runs = |at: usize, by: f64| {
        let Operation::Move { offset, .. } = &mut d.steps[at].operation else {
            panic!("not a move");
        };
        offset[1] = by;
        let before = model.runs();
        model.rebuild_all(&d);
        model.runs() - before
    };
    assert!(runs(12, 1.0) >= 41 - 12);
    assert_eq!(runs(13, 2.0), 41 - 13);
    assert_eq!(runs(12, 3.0), 41 - 12);
    assert_eq!(runs(16, 4.0), 41 - 16);
}

/// A screw in the thread of its hole is told from parts that are simply in
/// each other's way.
#[test]
fn a_screw_in_its_thread_is_no_mistake() {
    let mut doc = Document::default();
    let mut push = |name: &str, args: serde_json::Value| {
        let command = crate::commands::command(&doc, name, &args).unwrap();
        crate::commands::apply(&mut doc, command);
        doc.steps.last().unwrap().id
    };
    let plate = push("model.box", serde_json::json!({ "size": [40, 40, 12] }));
    let body = format!("b{}", plate.0);
    push(
        "model.hole",
        serde_json::json!({ "body": body, "at": [10, 10, 12], "diameter": 5 }),
    );
    push(
        "model.thread",
        serde_json::json!({
            "body": body, "face": [12.5, 10, 6], "diameter": 6, "pitch": 1, "real": false
        }),
    );
    // Wall to wall with the hole, and one with no thread anywhere near.
    let screw = push(
        "model.cylinder",
        serde_json::json!({ "radius": 3, "height": 20, "at": [10, 10, 0] }),
    );
    let pin = push(
        "model.cylinder",
        serde_json::json!({ "radius": 3, "height": 20, "at": [30, 30, 0] }),
    );
    let mut model = Model::new();
    model.rebuild_all(&doc);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let bodies = model.bodies();
    let ids: Vec<_> = bodies.keys().copied().collect();
    let shapes: Vec<_> = bodies.values().collect();
    let checked = shapeit_core::clash::clashes(&shapes, || true);
    let joints = crate::threads::joints(&doc, &ids, &checked.found);
    assert_eq!(checked.found.len(), 2);
    for (clash, joint) in checked.found.iter().zip(joints) {
        let pair = [ids[clash.a], ids[clash.b]];
        assert_eq!(joint, pair.contains(&screw), "{pair:?}, the pin is {pin:?}");
    }
}
