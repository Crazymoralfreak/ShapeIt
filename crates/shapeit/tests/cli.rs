//! `shapeit info`, `regen` and `export` from the outside: the built program
//! on files of the corpus and the examples.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use shapeit_testkit::PortableDir;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn shapeit(args: &[&std::ffi::OsStr]) -> Output {
    // A portable copy set to English, so nothing of the person running the
    // tests is read or written.
    let dir = PortableDir::new().unwrap();
    let exe = dir.install(env!("CARGO_BIN_EXE_shapeit").as_ref()).unwrap();
    let paths = shapeit_settings::Paths::portable_in(dir.path());
    std::fs::create_dir_all(&paths.config).unwrap();
    std::fs::write(paths.settings_file(), "language = \"en\"\n").unwrap();
    shapeit_testkit::retry_busy(|| Command::new(&exe).args(args).output()).unwrap()
}

#[test]
fn info_lists_bodies_and_leaves_the_file_alone() {
    let file = repo().join("assets/examples/bracket.shapeit");
    let before = std::fs::read(&file).unwrap();
    let out = shapeit(&["info".as_ref(), "--json".as_ref(), file.as_os_str()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(info["units"], "mm");
    let bodies = info["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1);
    let volume = bodies[0]["volume"].as_f64().unwrap();
    assert!((volume - 16279.374).abs() / 16279.374 < 0.005, "{volume}");
    assert_eq!(info["failed_steps"], serde_json::json!([]));
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn regen_names_failed_steps_and_exits_with_one() {
    let file = repo().join("tests/corpus/shapeit/ok-failing-steps.shapeit");
    let out = shapeit(&["regen".as_ref(), "--json".as_ref(), file.as_os_str()]);
    assert_eq!(out.status.code(), Some(1));
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let failed: Vec<&str> = info["failed_steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["step"].as_str().unwrap())
        .collect();
    assert_eq!(failed, ["s1", "s2", "s3"]);
    assert_eq!(info["failed_steps"][1]["kind"], "MissingBody");

    let good = repo().join("assets/examples/die.shapeit");
    let out = shapeit(&["regen".as_ref(), good.as_os_str()]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Every step built"));

    let broken = repo().join("tests/corpus/shapeit/bad-broken-json.shapeit");
    let out = shapeit(&["regen".as_ref(), broken.as_os_str()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Could not read it"));
}

#[test]
fn export_writes_a_binary_stl_of_the_shown_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("Кубик с точками.stl");
    let file = repo().join("assets/examples/die.shapeit");
    let out = shapeit(&["export".as_ref(), file.as_os_str(), out_file.as_os_str()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = std::fs::read(&out_file).unwrap();
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert!(count > 100);
    assert_eq!(bytes.len(), 84 + count * 50);
    // Volume from the triangles, as a slicer would see it.
    let mut volume = 0.0f64;
    for t in 0..count {
        let at = 84 + t * 50 + 12;
        let v = |k: usize| -> [f64; 3] {
            let p = at + k * 12;
            [0, 4, 8]
                .map(|o| f32::from_le_bytes(bytes[p + o..p + o + 4].try_into().unwrap()) as f64)
        };
        let (a, b, c) = (v(0), v(1), v(2));
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;
    }
    assert!((volume - 4044.575).abs() / 4044.575 < 0.01, "{volume}");
    // No half-written file beside it.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

    let refused = shapeit(&[
        "export".as_ref(),
        file.as_os_str(),
        dir.path().join("a.xyz").as_os_str(),
    ]);
    assert_eq!(refused.status.code(), Some(2));
}

#[test]
fn export_by_extension_and_diff() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("block.shapeit");
    let mut document = shapeit_document::Document::new();
    document.push(shapeit_document::Operation::Primitive {
        primitive: shapeit_core::Primitive::Box {
            size: [30.0, 20.0, 10.0],
        },
        at: [0.0; 3],
    });
    shapeit_document::file::save(&document, &file).unwrap();
    for ext in ["step", "3mf", "obj", "glb", "ply"] {
        let out_file = dir.path().join(format!("die.{ext}"));
        let out = shapeit(&["export".as_ref(), file.as_os_str(), out_file.as_os_str()]);
        assert!(
            out.status.success(),
            "{ext}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(std::fs::metadata(&out_file).unwrap().len() > 100, "{ext}");
    }
    // The same file has no differences; the STEP of it neither.
    let same = shapeit(&["diff".as_ref(), file.as_os_str(), file.as_os_str()]);
    assert_eq!(
        same.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&same.stderr)
    );
    let step = dir.path().join("die.step");
    let json = shapeit(&[
        "diff".as_ref(),
        file.as_os_str(),
        step.as_os_str(),
        "--json".as_ref(),
    ]);
    let rows: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(rows.as_array().map(Vec::len), Some(1), "{rows}");
    assert_eq!(rows[0]["change"], "same", "{rows}");
    // A mesh of it differs only in how faces are split: still the same.
    let mesh = dir.path().join("die.3mf");
    let out = shapeit(&["diff".as_ref(), file.as_os_str(), mesh.as_os_str()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}
