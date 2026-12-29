//! Wrong input to commands, from `tests/corpus/commands/` (plan phase 4):
//! each file is a batch of commands, each with what it must give: `ok` (a
//! step that builds), `refused` (no step, an error with a code) or `fails`
//! (a step whose rebuild reports an error). Nothing may crash or hang. The
//! same files seed the `commands` fuzz target.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;

use serde_json::Value;
use shapeit_core::ErrorKind;
use shapeit_document::commands::{apply, command};
use shapeit_document::{Document, Model};

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/commands")
}

#[test]
fn every_fixture_gives_what_it_says() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(corpus())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 6, "{files:?}");
    let mut wrong = Vec::new();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let fixture: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut document = Document::new();
        let mut model = Model::new();
        for (n, step) in fixture["steps"].as_array().unwrap().iter().enumerate() {
            let which = step["command"].as_str().unwrap();
            let expect = step["expect"].as_str().unwrap();
            let at = format!("{name} #{n} {which} {}", step["args"]);
            let got = match command(&document, which, &step["args"]) {
                Err(e) => {
                    assert!(!e.code.is_empty() && !e.message.is_empty(), "{at}");
                    "refused"
                }
                Ok(c) => {
                    let id = apply(&mut document, c);
                    model.rebuild_all(&document);
                    let errors = model.errors();
                    for (_, e) in &errors {
                        assert!(
                            !matches!(e.kind, ErrorKind::Crashed | ErrorKind::TimedOut),
                            "{at}: {e:?}"
                        );
                    }
                    if errors.iter().any(|(s, _)| *s == id) {
                        "fails"
                    } else {
                        "ok"
                    }
                }
            };
            if got != expect {
                wrong.push(format!("{at}: {got}, not {expect}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
