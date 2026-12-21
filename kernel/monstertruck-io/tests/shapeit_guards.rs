//! Added by ShapeIt: files fuzzing found, refused instead of crashing.
#![cfg(feature = "step")]

use monstertruck_io::step::load::Table;

/// Every `regress-*.step` in the ShapeIt corpus is read or refused without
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
        // A broken file is refused or read without its broken parts; it
        // never panics, here or when its solids and shells become topology,
        // the way the fuzz target goes.
        if let Ok(table) = Table::from_step_bytes(&bytes) {
            for brep in table.manifold_solid_brep.values() {
                let _ = table.to_compressed_solid(brep);
            }
            for shell in table.shell.values() {
                let _ = table.to_compressed_shell(shell);
            }
        }
        seen += 1;
    }
    assert!(seen >= 2, "found {seen} regression files in {dir}");
}
