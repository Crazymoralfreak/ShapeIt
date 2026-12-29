//! Gives the crate a print of the code that makes shapes, so that what a
//! file keeps built is built anew once that code has changed.

use std::path::{Path, PathBuf};

/// Every `.rs` file below `dir` that is part of a build, not of its tests.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            if !matches!(&*name, "tests" | "examples" | "benches" | "target") {
                sources(&path, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" {
            out.push(path);
        }
    }
}

fn main() {
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let mut files = Vec::new();
    for part in ["../shapeit-core/src", "../../kernel", "src/features.rs"] {
        let path = here.join(part);
        println!("cargo:rerun-if-changed={}", path.display());
        if path.is_dir() {
            sources(&path, &mut files);
        } else {
            files.push(path);
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    // The same on every system: by name, and whatever the line ends are.
    files.sort_by_key(|f| f.to_string_lossy().replace('\\', "/"));
    let mut print: u64 = 0xcbf2_9ce4_8422_2325;
    for file in files {
        for byte in std::fs::read(&file).unwrap_or_default() {
            if byte != b'\r' {
                print = (print ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
            }
        }
    }
    println!("cargo:rustc-env=SHAPEIT_SHAPES={print:016x}");
}
