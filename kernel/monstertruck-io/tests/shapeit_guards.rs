//! Added by ShapeIt: files fuzzing found, refused instead of crashing.
#![cfg(feature = "step")]

use monstertruck_io::step::load::Table;

/// Every `regress-*.step` in the ShapeIt corpus loads to an error, without
/// a panic or a stack overflow.
#[test]
fn files_fuzzing_found_are_refused() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/step");
    let Ok(entries) = std::fs::read_dir(dir) else {
        // The kernel built outside the ShapeIt repository.
        return;
    };
    let mut seen = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("regress-") {
            continue;
        }
        let bytes = std::fs::read(entry.path()).unwrap();
        assert!(Table::from_step_bytes(&bytes).is_err(), "{name} loaded");
        seen += 1;
    }
    assert!(seen >= 2, "found {seen} regression files in {dir}");
}
