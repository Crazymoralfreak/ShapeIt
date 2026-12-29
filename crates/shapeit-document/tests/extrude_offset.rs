//! An extrusion that begins away from its sketch.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use shapeit_document::commands::{apply, command};
use shapeit_document::{Document, Model};

#[test]
fn an_offset_extrusion_begins_away_from_the_sketch() {
    let mut document = Document::default();
    for (name, args) in [
        ("sketch.new", json!({})),
        (
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [10, 10]}),
        ),
        (
            "model.extrude",
            json!({"sketch": "s1", "distance": 5, "offset": 20}),
        ),
    ] {
        let c = command(&document, name, &args).unwrap();
        apply(&mut document, c);
    }
    let mut model = Model::new();
    model.rebuild_all(&document);
    assert!(model.errors().is_empty(), "{:?}", model.errors());
    let (low, high) = model.bodies().values().next().unwrap().bounding_box();
    assert!(
        (low[2] - 20.0).abs() < 0.2 && (high[2] - 25.0).abs() < 0.2,
        "{low:?} {high:?}"
    );
}
