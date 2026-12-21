//! `shapeit info`, `regen` and `export`: a `.shapeit` file read, rebuilt
//! and written out without a window. The file is never changed and no lock
//! is taken, so these run beside an open ShapeIt.

use std::io::Write;
use std::path::Path;

use serde::Serialize;
use shapeit_core::{Body, Cancel, isolate};
use shapeit_document::commands::{body_id, step_id};
use shapeit_document::{Document, Model, StepId, file};

/// Chord tolerance of exported meshes by default, in mm.
pub const EXPORT_TOLERANCE: f64 = 0.01;

#[derive(Debug, Serialize)]
pub struct Info {
    pub file: String,
    pub units: &'static str,
    /// Set when a newer ShapeIt wrote the file: what it says wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_by_newer: Option<String>,
    pub steps: usize,
    pub bodies: Vec<BodyInfo>,
    pub failed_steps: Vec<Failure>,
}

#[derive(Debug, Serialize)]
pub struct BodyInfo {
    pub id: String,
    pub name: String,
    /// "solid" or "mesh solid".
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub hidden: bool,
    pub faces: usize,
    pub volume: f64,
    pub area: f64,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

#[derive(Debug, Serialize)]
pub struct Failure {
    pub step: String,
    pub kind: String,
    /// The kernel's own words, English.
    pub reason: String,
    /// Translation keys of what happened and what to try.
    #[serde(skip)]
    pub message_key: &'static str,
    #[serde(skip)]
    pub hint_key: &'static str,
}

/// Why a file could not be read, in one sentence.
pub type Refusal = String;

fn read(path: &Path) -> Result<(Document, Option<file::Newer>), Refusal> {
    match file::load(path) {
        Ok(document) => Ok((document, None)),
        Err(file::FileError::NewerSchema(_)) => file::load_newer(path)
            .map(|(d, newer)| (d, Some(newer)))
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn rebuilt(document: &Document) -> Model {
    let mut model = Model::new();
    model.rebuild(document, isolate::DEFAULT_LIMIT, &Cancel::new());
    model
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Reads and rebuilds `path`: its bodies with their volumes and the steps
/// that failed, with reasons.
pub fn info(path: &Path) -> Result<Info, Refusal> {
    let (document, newer) = read(path)?;
    let model = rebuilt(&document);
    let mut bodies = Vec::new();
    for (id, body) in model.bodies() {
        let mass = isolate::run(isolate::DEFAULT_LIMIT, &Cancel::new(), {
            let body = body.clone();
            move || Ok(body.mass_properties(EXPORT_TOLERANCE))
        })
        .map_err(|e| format!("{}: {}", body_id(id), e.detail))?;
        bodies.push(BodyInfo {
            id: body_id(id),
            name: document.body_name(id),
            kind: if body.is_exact() {
                "solid"
            } else {
                "mesh solid"
            },
            hidden: document.looks.get(&id).is_some_and(|l| l.hidden),
            faces: body.face_count(),
            volume: round(mass.volume),
            area: round(mass.area),
            min: mass.min.map(round),
            max: mass.max.map(round),
        });
    }
    let failed_steps = model
        .errors()
        .into_iter()
        .map(|(id, e)| Failure {
            step: step_id(id),
            kind: format!("{:?}", e.kind),
            message_key: e.kind.message_key(),
            hint_key: e.kind.hint_key(),
            reason: e.detail,
        })
        .collect();
    Ok(Info {
        file: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        units: "mm",
        written_by_newer: newer.map(|n| {
            if n.application.is_empty() {
                format!("schema {}", n.schema)
            } else {
                n.application
            }
        }),
        steps: document.steps.len(),
        bodies,
        failed_steps,
    })
}

/// Writes the shown bodies of `path` to `out` as binary STL; returns the
/// number of triangles. Hidden bodies are left out, like on screen.
pub fn export_stl(path: &Path, out: &Path, tolerance: f64) -> Result<usize, Refusal> {
    let (document, _) = read(path)?;
    let model = rebuilt(&document);
    let shown: Vec<(StepId, Body)> = model
        .bodies()
        .into_iter()
        .filter(|(id, _)| !document.looks.get(id).is_some_and(|l| l.hidden))
        .collect();
    if shown.is_empty() {
        return Err(format!("{} has no shown bodies to export", path.display()));
    }
    let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    for (id, body) in shown {
        let mesh = isolate::run(isolate::DEFAULT_LIMIT, &Cancel::new(), move || {
            Ok(body.mesh(tolerance))
        })
        .map_err(|e| format!("{}: {}", body_id(id), e.detail))?;
        for t in mesh.indices.as_chunks::<3>().0 {
            triangles.push([
                mesh.positions[t[0] as usize],
                mesh.positions[t[1] as usize],
                mesh.positions[t[2] as usize],
            ]);
        }
    }
    let mut bytes = Vec::with_capacity(84 + triangles.len() * 50);
    let mut header = [0u8; 80];
    let title = b"ShapeIt binary STL, millimetres";
    header[..title.len()].copy_from_slice(title);
    bytes.extend_from_slice(&header);
    let count =
        u32::try_from(triangles.len()).map_err(|_| "too many triangles for STL".to_owned())?;
    bytes.extend_from_slice(&count.to_le_bytes());
    for [a, b, c] in &triangles {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let n = if length > 0.0 {
            n.map(|x| x / length)
        } else {
            [0.0; 3]
        };
        for vector in [n, *a, *b, *c] {
            for x in vector {
                bytes.extend_from_slice(&x.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    // Written beside the target and renamed over it, so a failure never
    // leaves half a file.
    let partial = out.with_extension("stl.partial");
    let written = std::fs::File::create(&partial)
        .and_then(|mut f| f.write_all(&bytes).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&partial, out));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("{}: {e}", out.display()));
    }
    Ok(triangles.len())
}
