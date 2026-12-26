//! Any `document.json`: what reads rebuilds without a crash or a hang the
//! isolation had to catch. Small documents only, so each run is quick.
#![no_main]

use std::io::{Cursor, Write};
use std::time::Duration;

use libfuzzer_sys::fuzz_target;
use shapeit_core::{Cancel, ErrorKind};
use shapeit_document::{Model, file};

const MAX_STEPS: usize = 12;

fuzz_target!(|json: &[u8]| {
    let mut buffer = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buffer);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).expect("zip");
    zip.write_all(br#"{"format":"shapeit","schema":1}"#).expect("zip");
    zip.start_file("document.json", options).expect("zip");
    zip.write_all(json).expect("zip");
    zip.finish().expect("zip");
    let Ok(document) = file::from_reader(Cursor::new(buffer.into_inner())) else {
        return;
    };
    if document.steps.len() > MAX_STEPS {
        return;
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
