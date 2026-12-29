//! Plan Д-15: Rhai scripts as steps and as commands.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::scripts::{self, ErrorKind, HEX_SHELF, Limits};
use shapeit_document::{Document, Model, Operation};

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

/// The ring between two regular hexagons, times the depth.
fn shelf_volume(side: f64, depth: f64, wall: f64) -> f64 {
    let inner = side - wall / (std::f64::consts::PI / 6.0).cos();
    3.0 * 3f64.sqrt() / 2.0 * (side * side - inner * inner) * depth
}

fn quick() -> Limits {
    Limits {
        operations: 200_000,
        time: Duration::from_secs(5),
    }
}

fn error_of(code: &str) -> scripts::ScriptError {
    scripts::run(code, &BTreeMap::new(), Document::new(), quick(), None).unwrap_err()
}

#[test]
fn the_hexagonal_shelf_is_a_step_that_rebuilds_from_its_parameter() {
    let mut d = Document::new();
    let c = command(
        &d,
        "model.script",
        &json!({"code": HEX_SHELF, "name": "Hex shelf"}),
    )
    .unwrap();
    let step = apply(&mut d, c);
    let Operation::Script {
        params, declared, ..
    } = &d.step(step).unwrap().operation
    else {
        panic!("not a script step");
    };
    assert_eq!(params["side"], 120.0);
    assert_eq!(declared.len(), 3);
    assert_eq!(declared[0].min, Some(40.0));
    let expected = shelf_volume(120.0, 150.0, 12.0);
    assert!((volume(&d, step) - expected).abs() / expected < 0.01);

    // The card sets the side; the shelf follows.
    let op = d.step(step).unwrap().operation.clone();
    let mut set = params.clone();
    set.insert("side".into(), 200.0);
    let next = scripts::with_params(&op, set.clone()).unwrap();
    d.replace_from(step, next, None);
    let expected = shelf_volume(200.0, 150.0, 12.0);
    assert!((volume(&d, step) - expected).abs() / expected < 0.01);
    // Out of its range: refused before the step changes.
    set.insert("side".into(), 10.0);
    assert!(scripts::with_params(&op, set).is_err());

    // A variable of the document drives a parameter through the command.
    d.set_variable("cell", "90", None).unwrap();
    let c = command(
        &d,
        "model.script",
        &json!({"code": HEX_SHELF, "params": {"side": "cell"}}),
    )
    .unwrap();
    let second = apply(&mut d, c);
    let expected = shelf_volume(90.0, 150.0, 12.0);
    assert!((volume(&d, second) - expected).abs() / expected < 0.01);
    d.set_variable("cell", "150", None).unwrap();
    let expected = shelf_volume(150.0, 150.0, 12.0);
    assert!((volume(&d, second) - expected).abs() / expected < 0.01);

    // The step survives a save and a load.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shelf.shapeit");
    shapeit_document::file::save(&d, &path).unwrap();
    let back = shapeit_document::file::load(&path).unwrap();
    assert!((volume(&back, second) - expected).abs() / expected < 0.01);
}

#[test]
fn an_endless_loop_stops_at_the_limit_and_the_stop_button_works() {
    let started = Instant::now();
    let e = error_of("let n = 0;\nloop { n += 1; }");
    assert_eq!(e.kind, ErrorKind::TooLong);
    assert!(started.elapsed() < Duration::from_secs(5));
    // The time limit, with no limit on operations.
    let started = Instant::now();
    let e = scripts::run(
        "loop {}",
        &BTreeMap::new(),
        Document::new(),
        Limits {
            operations: 0,
            time: Duration::from_millis(300),
        },
        None,
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::TooLong);
    assert!(started.elapsed() < Duration::from_secs(3));
    // The stop flag.
    let stop = Arc::new(AtomicBool::new(true));
    let e = scripts::run(
        "loop {}",
        &BTreeMap::new(),
        Document::new(),
        Limits {
            operations: 0,
            time: Duration::from_secs(60),
        },
        Some(stop),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Stopped);
    // As a step it fails and says why, the rest of the model is built.
    let mut d = Document::new();
    let c = command(&d, "model.box", &json!({"size": [10, 10, 10]})).unwrap();
    let boxed = apply(&mut d, c);
    let endless = d.push(Operation::Script {
        name: "endless".into(),
        code: "loop {}".into(),
        params: BTreeMap::new(),
        declared: Vec::new(),
        api: scripts::API,
    });
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert!(model.bodies().contains_key(&boxed));
    assert!(
        model
            .errors()
            .iter()
            .any(|(s, e)| *s == endless && e.detail.contains("loops"))
    );
}

#[test]
fn errors_say_the_line_and_what_to_do() {
    let e = error_of("let a = 1;\nlet b = a +;\n");
    assert_eq!((e.kind, e.line), (ErrorKind::Syntax, Some(2)));
    let e = error_of("let a = 1;\n\nfrobnicate(a);");
    assert_eq!((e.kind, e.line), (ErrorKind::UnknownFunction, Some(3)));
    assert!(e.to_string().contains("line 3") && e.to_string().contains("run, param"));
    let e = error_of("print(nothing);");
    assert_eq!(e.kind, ErrorKind::UnknownVariable);
    let e = error_of("let s = run(\"sketch.new\", #{ plane: \"xy\" });\nrun(\"model.nope\");");
    assert_eq!((e.kind, e.line), (ErrorKind::Command, Some(2)));
    assert!(e.detail.contains("model.nope"));
    let e = error_of("let w = param(\"w\", 5, 10, 20);");
    assert_eq!(e.kind, ErrorKind::Param);
    let e = error_of("fn f(n) { f(n + 1) }\nf(0);");
    assert!(
        matches!(e.kind, ErrorKind::TooDeep | ErrorKind::Other),
        "{e:?}"
    );
    let e = error_of("throw \"no room\";");
    assert!(e.detail.contains("no room"));
    // A script does not put in another script.
    let e = error_of("run(\"model.script\", #{ code: \"1\" });");
    assert_eq!(e.kind, ErrorKind::Command);
}

#[test]
fn a_script_reaches_neither_files_nor_modules_nor_eval() {
    for code in [
        "import \"fs\" as fs;",
        "eval(\"1 + 1\");",
        "open_file(\"C:/Windows/win.ini\");",
        "let x = \"a\"; loop { x += x; }",
        "let a = []; loop { a.push(1); }",
    ] {
        let e = error_of(code);
        assert_ne!(e.kind, ErrorKind::Command, "{code}: {e:?}");
    }
}

#[test]
fn a_step_for_a_newer_api_is_marked_and_does_not_run() {
    let mut d = Document::new();
    d.push(Operation::Script {
        name: "future".into(),
        code: "run(\"model.box\", #{ size: [1, 1, 1] });".into(),
        params: BTreeMap::new(),
        declared: Vec::new(),
        api: scripts::API + 1,
    });
    let mut model = Model::new();
    model.rebuild_all(&d);
    let errors = model.errors();
    assert!(errors[0].1.detail.contains("update ShapeIt"), "{errors:?}");
}

#[test]
fn a_script_run_as_a_command_changes_the_open_document() {
    let mut d = Document::new();
    d.set_variable("w", "25", None).unwrap();
    let code = "let w = variable(\"w\");\nfor i in 0..3 { run(\"model.box\", #{ size: [w, 5, 5], at: [0, i * 10, 0] }); }\nprint(\"three\");";
    let out = scripts::run(code, &BTreeMap::new(), d.clone(), Limits::default(), None).unwrap();
    assert_eq!(out.document.steps.len(), 3);
    assert_eq!(out.output, vec!["three".to_owned()]);
    d = out.document;
    let mut model = Model::new();
    model.rebuild_all(&d);
    assert_eq!(model.bodies().len(), 3);
}

/// A small fuzz of the parser and the engine: random texts made of Rhai's
/// pieces never panic and always end.
#[test]
fn random_scripts_never_panic() {
    let pieces = [
        "let ",
        "x",
        " = ",
        "1",
        "+",
        "(",
        ")",
        "{",
        "}",
        ";",
        "[",
        "]",
        "#{",
        "fn ",
        "loop",
        "while ",
        "if ",
        "else",
        "\"",
        "run(",
        "param(",
        "\"model.box\"",
        ", ",
        "size: ",
        "0..",
        "throw ",
        "\n",
        "x.y",
        "//",
        "/*",
        "*/",
        "`${",
        "1e308",
        "-",
        "*",
        "/",
        "%",
        "**",
        "==",
        "!",
        "return ",
        "print(",
    ];
    let mut seed: u64 = 0x5eed;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    for _ in 0..400 {
        let len = next() % 40;
        let code: String = (0..len).map(|_| pieces[next() % pieces.len()]).collect();
        let _ = scripts::check(&code);
        let _ = scripts::run(&code, &BTreeMap::new(), Document::new(), quick(), None);
    }
}
