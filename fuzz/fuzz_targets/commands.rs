//! Any batch of commands, in the form of `tests/corpus/commands/`: each is
//! refused or makes a step, and the rebuild never crashes or hangs past
//! what the isolation catches. Short batches only, so each run is quick.
#![no_main]

use std::time::Duration;

use libfuzzer_sys::fuzz_target;
use serde_json::Value;
use shapeit_core::{Cancel, ErrorKind};
use shapeit_document::commands::{apply, command};
use shapeit_document::{Document, Model};

const MAX_STEPS: usize = 12;

fuzz_target!(|json: &[u8]| {
    let Ok(batch) = serde_json::from_slice::<Value>(json) else {
        return;
    };
    let Some(steps) = batch.get("steps").and_then(Value::as_array) else {
        return;
    };
    let mut document = Document::new();
    for step in steps.iter().take(MAX_STEPS) {
        let Some(name) = step.get("command").and_then(Value::as_str) else {
            continue;
        };
        let args = step.get("args").cloned().unwrap_or(Value::Null);
        if let Ok(c) = command(&document, name, &args) {
            apply(&mut document, c);
        }
    }
    let mut model = Model::new();
    model.rebuild(&document, Duration::from_secs(30), &Cancel::new());
    for (id, error) in model.errors() {
        assert!(
            !matches!(error.kind, ErrorKind::Crashed | ErrorKind::TimedOut),
            "step {id:?}: {:?} {}",
            error.kind,
            error.detail
        );
    }
});
