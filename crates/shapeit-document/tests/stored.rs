#![allow(clippy::unwrap_used, clippy::panic)]
//! A file keeps what was built, and only as much of it as is worth it.

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::regen::Model;
use shapeit_document::{Document, file};

fn with(document: &mut Document, name: &str, args: serde_json::Value) {
    let c = command(document, name, &args).unwrap();
    apply(document, c);
}

/// A plate with a row of `holes` holes: one step each.
fn plate(holes: u32) -> Document {
    let mut document = Document::default();
    with(&mut document, "model.box", json!({ "size": [400, 30, 10] }));
    for i in 0..holes {
        let x = 10 + i * 12;
        with(
            &mut document,
            "model.hole",
            json!({ "body": "b1", "at": [x, 15, 10], "diameter": 6 }),
        );
    }
    document
}

fn volume(model: &Model) -> f64 {
    let bodies = model.bodies();
    let body = bodies.values().next().unwrap();
    body.mass_properties(0.01).volume
}

#[test]
fn a_stored_model_is_taken_up_without_building() {
    let document = plate(6);
    let mut model = Model::new();
    model.set_keep(3);
    model.rebuild_all(&document);
    let stored = model.snapshot(&document).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plate.shapeit");
    file::save_with(&document, Some(&stored), &path).unwrap();
    assert_eq!(file::load(&path).unwrap(), document);
    let read = file::load_cache(&path).unwrap();

    let mut opened = Model::new();
    opened.set_keep(3);
    assert_eq!(opened.restore(&document, &read), document.steps.len());
    opened.rebuild_all(&document);
    assert!((volume(&opened) - volume(&model)).abs() < 1e-6);
    assert_eq!(opened.states().len(), document.steps.len());

    // One of the last steps taken away: built from the second point.
    let mut shorter = document.clone();
    shorter.steps.pop();
    let mut fresh = Model::new();
    fresh.rebuild_all(&shorter);
    opened.rebuild_all(&shorter);
    assert!((volume(&opened) - volume(&fresh)).abs() < 1e-6);
    // An old one too, from the start.
    let mut early = document.clone();
    early.steps.remove(1);
    fresh.rebuild_all(&early);
    opened.rebuild_all(&early);
    assert!((volume(&opened) - volume(&fresh)).abs() < 1e-6);
}

#[test]
fn what_no_longer_matches_is_left_aside() {
    let document = plate(5);
    let mut model = Model::new();
    model.set_keep(2);
    model.rebuild_all(&document);
    let stored = model.snapshot(&document).unwrap();

    // Changed after the second point: that one still serves.
    let mut last = document.clone();
    last.steps.pop();
    assert_eq!(Model::new().restore(&last, &stored), 4);
    // Changed at the start, or damaged: nothing is taken.
    let mut first = document.clone();
    first.steps.remove(1);
    assert_eq!(Model::new().restore(&first, &stored), 0);
    for cut in [0, 3, 40, stored.len() - 1] {
        assert_eq!(Model::new().restore(&document, &stored[..cut]), 0);
    }
}

#[test]
fn the_stored_model_does_not_grow_with_the_history() {
    let size = |holes| {
        let document = plate(holes);
        let mut model = Model::new();
        model.set_keep(4);
        model.rebuild_all(&document);
        (
            model.snapshot(&document).unwrap().len(),
            model
                .bodies()
                .values()
                .next()
                .unwrap()
                .to_bytes()
                .unwrap()
                .len(),
        )
    };
    let (stored, body) = size(24);
    // The end and one point before it, however long the history.
    assert!(stored < 3 * body + 4096, "{stored} against {body}");
}

#[test]
fn a_model_opened_from_its_file_is_stored_again_after_more_steps() {
    let mut document = plate(30);
    let mut model = Model::new();
    model.set_keep(5);
    model.rebuild_all(&document);
    let bytes = model.snapshot(&document).unwrap();

    let mut opened = Model::new();
    opened.set_keep(5);
    assert_eq!(opened.restore(&document, &bytes), document.steps.len());
    opened.rebuild_all(&document);
    for i in 0..2 {
        with(
            &mut document,
            "model.move",
            json!({ "bodies": ["b1"], "offset": [i + 1, 0, 0] }),
        );
        opened.rebuild_all(&document);
    }
    let bytes = opened
        .snapshot(&document)
        .expect("the end state is stored whatever else is held");
    let mut again = Model::new();
    again.set_keep(5);
    assert_eq!(again.restore(&document, &bytes), document.steps.len());
    again.rebuild_all(&document);
    assert!((volume(&again) - volume(&opened)).abs() < 1e-6);
}
