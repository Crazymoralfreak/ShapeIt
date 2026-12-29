//! Any bytes as a STEP file for the kernel's reader: a table or an error,
//! and every solid and shell in it turned into topology or refused, never a
//! crash. (Importing STEP into a document comes in phase 7; the reader is
//! fuzzed from phase 1, plan §6.) Seeds: `tests/corpus/step/`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use monstertruck_io::step::load::Table;

fuzz_target!(|data: &[u8]| {
    let Ok(table) = Table::from_step_bytes(data) else {
        return;
    };
    for brep in table.manifold_solid_brep.values() {
        if let Ok(solid) = table.to_compressed_solid(brep) {
            let _ = monstertruck_topology::Solid::extract(solid);
        }
    }
    for shell in table.shell.values() {
        if let Ok(shell) = table.to_compressed_shell(shell) {
            let _ = monstertruck_topology::Shell::extract(shell);
        }
    }
});
