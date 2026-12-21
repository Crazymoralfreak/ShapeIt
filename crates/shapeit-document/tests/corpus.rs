//! `.shapeit` files good and bad, from `tests/corpus/shapeit/`: each opens
//! or is refused with the right reason, and thousands of damaged copies of
//! them never crash the reader or the rebuild. The same files seed the
//! fuzz target in `fuzz/`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use shapeit_core::{Boolean, Cancel, ErrorKind, Primitive};
use shapeit_document::file::{self, FileError};
use shapeit_document::{Document, Model, Operation, Reference, StepId};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/shapeit")
}

/// What opening each file must give.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Expect {
    Opens,
    NotShapeit,
    Corrupt,
    Newer,
}

fn outcome(result: &Result<Document, FileError>) -> Expect {
    match result {
        Ok(_) => Expect::Opens,
        Err(FileError::NotShapeit(_)) => Expect::NotShapeit,
        Err(FileError::Corrupt(_)) => Expect::Corrupt,
        Err(FileError::NewerSchema(_)) => Expect::Newer,
        Err(e) => panic!("unexpected {e:?}"),
    }
}

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut buffer);
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    buffer.into_inner()
}

const MANIFEST: &[u8] = br#"{"format":"shapeit","schema":1,"application":"corpus"}"#;

fn plate() -> Document {
    let mut d = Document::new();
    let plate = d.push(Operation::Primitive {
        primitive: Primitive::Box {
            size: [60.0, 40.0, 8.0],
        },
        at: [0.0, 0.0, 0.0],
    });
    let hole = d.push(Operation::Primitive {
        primitive: Primitive::Cylinder {
            radius: 5.0,
            height: 20.0,
        },
        at: [30.0, 20.0, -5.0],
    });
    d.push(Operation::Boolean {
        operation: Boolean::Difference,
        target: plate,
        tools: vec![hole],
        keep_tools: false,
    });
    let ring = d.push(Operation::Primitive {
        primitive: Primitive::Torus {
            major: 10.0,
            minor: 2.0,
        },
        at: [0.0, 0.0, 30.0],
    });
    d.push(Operation::Move {
        bodies: vec![ring],
        offset: [5.0, 0.0, 0.0],
    });
    d.push(Operation::Rotate {
        bodies: vec![ring],
        about: [5.0, 0.0, 30.0],
        axis: [1.0, 0.0, 0.0],
        degrees: 90.0,
    });
    let gone = d.push(Operation::Primitive {
        primitive: Primitive::Sphere { radius: 3.0 },
        at: [100.0, 0.0, 0.0],
    });
    d.push(Operation::Delete { bodies: vec![gone] });
    let look = d.looks.entry(plate).or_default();
    look.name = "Плита".into();
    look.folder = "Детали".into();
    d.selections.insert(
        "крепёж".into(),
        vec![
            Reference::Body { body: plate },
            Reference::Face {
                body: plate,
                face: 0,
            },
        ],
    );
    d
}

/// The corpus: file name, contents, and what opening it gives.
fn files() -> Vec<(&'static str, Vec<u8>, Expect)> {
    let document = |json: &str| {
        archive(&[
            ("manifest.json", MANIFEST),
            ("document.json", json.as_bytes()),
        ])
    };
    let step = |id: u64| {
        format!(
            r#"{{"id":{id},"operation":{{"op":"primitive","primitive":{{"kind":"sphere","radius":1}},"at":[0,0,0]}}}}"#
        )
    };
    vec![
        (
            "ok-empty.shapeit",
            file::to_bytes(&Document::new()).unwrap(),
            Expect::Opens,
        ),
        (
            "ok-plate.shapeit",
            file::to_bytes(&plate()).unwrap(),
            Expect::Opens,
        ),
        (
            "ok-failing-steps.shapeit",
            document(
                r#"{"steps":[
                {"id":1,"operation":{"op":"primitive","primitive":{"kind":"box","size":[0,1,1]},"at":[0,0,0]}},
                {"id":2,"operation":{"op":"boolean","operation":"union","target":7,"tools":[1]}},
                {"id":3,"operation":{"op":"move","bodies":[1],"offset":[1e30,0,0]}}],
                "next_id":4}"#,
            ),
            Expect::Opens,
        ),
        ("bad-empty.shapeit", Vec::new(), Expect::NotShapeit),
        (
            "bad-not-zip.shapeit",
            b"solid cube\nendsolid cube\n".to_vec(),
            Expect::NotShapeit,
        ),
        (
            "bad-no-manifest.shapeit",
            archive(&[("document.json", b"{}")]),
            Expect::NotShapeit,
        ),
        (
            "bad-other-format.shapeit",
            archive(&[
                ("manifest.json", br#"{"format":"pixelit","schema":1}"#),
                ("document.json", b"{}"),
            ]),
            Expect::NotShapeit,
        ),
        (
            "bad-newer-schema.shapeit",
            archive(&[
                ("manifest.json", br#"{"format":"shapeit","schema":99}"#),
                ("document.json", b"{}"),
            ]),
            Expect::Newer,
        ),
        (
            "bad-schema-zero.shapeit",
            archive(&[
                ("manifest.json", br#"{"format":"shapeit","schema":0}"#),
                ("document.json", br#"{"steps":[],"next_id":1}"#),
            ]),
            Expect::Corrupt,
        ),
        (
            "newer-readable.shapeit",
            archive(&[
                ("manifest.json", br#"{"format":"shapeit","schema":7,"application":"ShapeIt 3.1.0"}"#),
                (
                    "document.json",
                    br#"{"steps":[{"id":1,"operation":{"op":"primitive","primitive":{"kind":"box","size":[10,10,10]},"at":[0,0,0]},"colour":"red"}],"next_id":2,"sketches":[]}"#,
                ),
            ]),
            Expect::Newer,
        ),
        (
            "bad-no-document.shapeit",
            archive(&[("manifest.json", MANIFEST)]),
            Expect::Corrupt,
        ),
        (
            "bad-broken-json.shapeit",
            document(r#"{"steps":[{"id":1,"#),
            Expect::Corrupt,
        ),
        (
            "bad-unknown-operation.shapeit",
            document(r#"{"steps":[{"id":1,"operation":{"op":"explode"}}],"next_id":2}"#),
            Expect::Corrupt,
        ),
        (
            "bad-duplicate-ids.shapeit",
            document(&format!(
                r#"{{"steps":[{},{}],"next_id":3}}"#,
                step(1),
                step(1)
            )),
            Expect::Corrupt,
        ),
        (
            "bad-huge-id.shapeit",
            document(&format!(r#"{{"steps":[{}],"next_id":1}}"#, step(u64::MAX))),
            Expect::Corrupt,
        ),
        (
            "bad-id-zero.shapeit",
            document(&format!(r#"{{"steps":[{}],"next_id":1}}"#, step(0))),
            Expect::Corrupt,
        ),
    ]
}

/// Writes the corpus. Run after changing `files()`:
/// `cargo test -p shapeit-document --test corpus -- --ignored`.
#[test]
#[ignore = "writes tests/corpus/shapeit"]
fn write_corpus() {
    let dir = corpus();
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes, _) in files() {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
}

#[test]
fn every_corpus_file_opens_or_gives_its_reason() {
    let dir = corpus();
    for (name, _, expect) in files() {
        let bytes = std::fs::read(dir.join(name))
            .unwrap_or_else(|e| panic!("{name}: {e}; run the ignored write_corpus test"));
        let result = file::from_reader(Cursor::new(bytes));
        assert_eq!(outcome(&result), expect, "{name}: {result:?}");
        if let Ok(document) = result {
            // What opens saves and opens again the same.
            let again = file::from_reader(Cursor::new(file::to_bytes(&document).unwrap())).unwrap();
            assert_eq!(again, document, "{name}");
        }
    }
    // The plate opens to exactly what was written.
    let read = file::from_reader(Cursor::new(
        std::fs::read(dir.join("ok-plate.shapeit")).unwrap(),
    ))
    .unwrap();
    assert_eq!(read.steps, plate().steps);
    // Its next id is past the largest, so new steps get new ids.
    let mut read = read;
    let next = read.push(Operation::Delete { bodies: vec![] });
    assert!(read.steps.iter().filter(|s| s.id == next).count() == 1);
}

#[test]
fn a_newer_file_reads_for_viewing_only() {
    let bytes = std::fs::read(corpus().join("newer-readable.shapeit")).unwrap();
    let (document, newer) = file::read_newer(Cursor::new(bytes)).unwrap();
    assert_eq!(newer.schema, 7);
    assert_eq!(newer.application, "ShapeIt 3.1.0");
    assert_eq!(document.steps.len(), 1);
    // One it cannot make sense of stays refused.
    let bytes = std::fs::read(corpus().join("bad-newer-schema.shapeit")).unwrap();
    assert!(matches!(
        file::read_newer(Cursor::new(bytes)),
        Err(FileError::Corrupt(_))
    ));
    // A file of this schema is not "newer".
    let bytes = std::fs::read(corpus().join("ok-plate.shapeit")).unwrap();
    assert!(file::read_newer(Cursor::new(bytes)).is_err());
}

#[test]
fn failing_steps_in_a_file_rebuild_with_reasons() {
    let bytes = std::fs::read(corpus().join("ok-failing-steps.shapeit")).unwrap();
    let document = file::from_reader(Cursor::new(bytes)).unwrap();
    let mut model = Model::new();
    model.rebuild(&document, Duration::from_secs(10), &Cancel::new());
    let failed: Vec<StepId> = model.errors().into_iter().map(|(id, _)| id).collect();
    assert_eq!(failed, vec![StepId(1), StepId(2), StepId(3)]);
}

/// A small fixed generator, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Damages `bytes` a few times: flips, overwrites with edge values,
/// cuts, repeats a piece.
fn damage(rng: &mut Rng, bytes: &mut Vec<u8>, interesting: &[&[u8]]) {
    for _ in 0..1 + rng.below(4) {
        if bytes.is_empty() {
            bytes.push(b'0');
        }
        let at = rng.below(bytes.len());
        match rng.below(6) {
            0 => bytes[at] ^= 1 << rng.below(8),
            1 => bytes[at] = [0, 0xFF, b'-', b'9', b'"', b'e', b'['][rng.below(7)],
            2 => bytes.truncate(at),
            3 => {
                let piece = interesting[rng.below(interesting.len())];
                bytes.splice(at..at, piece.iter().copied());
            }
            4 => {
                let end = (at + 1 + rng.below(16)).min(bytes.len());
                let copy = bytes[at..end].to_vec();
                bytes.splice(at..at, copy);
            }
            _ => {
                let end = (at + 1 + rng.below(16)).min(bytes.len());
                bytes.drain(at..end);
            }
        }
    }
}

/// Replaces one value of the JSON with an edge value of another kind or
/// size, keeping it JSON: the damage a reader of valid JSON must survive.
fn damage_value(rng: &mut Rng, value: &mut serde_json::Value) {
    use serde_json::{Value, json};
    fn count(value: &Value) -> usize {
        1 + match value {
            Value::Array(items) => items.iter().map(count).sum(),
            Value::Object(map) => map.values().map(count).sum(),
            _ => 0,
        }
    }
    /// The `n`-th node in depth-first order.
    fn nth(value: &mut Value, n: usize) -> Option<&mut Value> {
        if n == 0 {
            return Some(value);
        }
        let mut n = n - 1;
        let children: Vec<&mut Value> = match value {
            Value::Array(items) => items.iter_mut().collect(),
            Value::Object(map) => map.values_mut().collect(),
            _ => return None,
        };
        for child in children {
            let size = count(child);
            if n < size {
                return nth(child, n);
            }
            n -= size;
        }
        None
    }
    let numbers = [
        0.0,
        -1.0,
        1e-9,
        0.5,
        2.0,
        3.0,
        7.0,
        1e9,
        1e300,
        -1e300,
        9_007_199_254_740_992.0,
    ];
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(count(value));
        let Some(node) = nth(value, at) else {
            continue;
        };
        // Mostly the same kind of value, so the document still reads and
        // the rebuild gets to see it; now and then any kind.
        let new = match &*node {
            _ if rng.below(8) == 0 => json!(null),
            Value::Number(_) => json!(numbers[rng.below(numbers.len())]),
            Value::Bool(b) => json!(!*b),
            Value::String(_) => json!(["", "кольцо", "union", "box"][rng.below(4)]),
            Value::Array(items) if !items.is_empty() => {
                let mut items = items.clone();
                match rng.below(3) {
                    0 => {
                        items.pop();
                    }
                    1 => items.push(items[0].clone()),
                    _ => items.reverse(),
                }
                Value::Array(items)
            }
            other => other.clone(),
        };
        *node = new;
    }
}

fn document_json(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut file = zip.by_name("document.json").ok()?;
    let mut out = Vec::new();
    file.read_to_end(&mut out).ok()?;
    Some(out)
}

/// Damaged archives and damaged `document.json` inside good archives: the
/// reader answers with an error or a document, never a crash; a document
/// it accepts saves and reads back the same and rebuilds without a crash.
#[test]
fn damaged_files_never_crash() {
    const ARCHIVES: usize = 3000;
    const DOCUMENTS: usize = 1500;
    const REBUILDS: usize = 60;
    let interesting: &[&[u8]] = &[
        b"-1",
        b"0",
        b"1e308",
        b"-1e308",
        b"18446744073709551615",
        b"9007199254740992",
        b"null",
        b"[]",
        b"{}",
        b"\"\xD0\xB4\"",
        b",",
        b"1e-30",
        b"\"suppressed\":true,",
    ];
    let mut rng = Rng(0x5EED_5AFE);
    let seeds: Vec<Vec<u8>> = files().into_iter().map(|(_, bytes, _)| bytes).collect();
    let mut accepted = 0;
    for _ in 0..ARCHIVES {
        let mut bytes = seeds[rng.below(seeds.len())].clone();
        damage(&mut rng, &mut bytes, interesting);
        if let Ok(document) = file::from_reader(Cursor::new(bytes)) {
            accepted += 1;
            let again = file::from_reader(Cursor::new(file::to_bytes(&document).unwrap())).unwrap();
            assert_eq!(again, document);
        }
    }
    let jsons: Vec<Vec<u8>> = seeds.iter().filter_map(|s| document_json(s)).collect();
    let mut rebuilt = 0;
    for _ in 0..DOCUMENTS {
        let mut json = jsons[rng.below(jsons.len())].clone();
        if rng.below(4) == 0 {
            damage(&mut rng, &mut json, interesting);
        } else if let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&json) {
            damage_value(&mut rng, &mut value);
            json = serde_json::to_vec(&value).unwrap();
        }
        let bytes = archive(&[("manifest.json", MANIFEST), ("document.json", &json)]);
        let Ok(document) = file::from_reader(Cursor::new(bytes)) else {
            continue;
        };
        accepted += 1;
        let again = file::from_reader(Cursor::new(file::to_bytes(&document).unwrap())).unwrap();
        assert_eq!(again, document);
        if rebuilt < REBUILDS {
            rebuilt += 1;
            let mut model = Model::new();
            model.rebuild(&document, Duration::from_secs(20), &Cancel::new());
            let _ = model.bodies();
            // A refusal is fine; a caught crash or a hang is a bug to fix.
            for (id, error) in model.errors() {
                assert!(
                    !matches!(error.kind, ErrorKind::Crashed | ErrorKind::TimedOut),
                    "step {id:?} {:?}: {}\n{}",
                    error.kind,
                    error.detail,
                    serde_json::to_string(&document.steps).unwrap()
                );
            }
        }
    }
    // Enough damaged documents were accepted for the rebuild to be tried.
    assert!(
        rebuilt >= 50,
        "only {rebuilt} damaged documents opened ({accepted} in all)"
    );
}
