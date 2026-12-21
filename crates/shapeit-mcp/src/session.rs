//! A `.shapeit` file opened by MCP without a window: its history, the model
//! rebuilt from it, and the answers the tools give about it. There is no one
//! to confirm a change here, so `run`, `undo` and `redo` write the file at
//! once (atomically, with a `.bak` of what it replaces).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use shapeit_core::{Body, Cancel, MassProperties, Mesh, isolate};
use shapeit_document::commands::{self, body_id};
use shapeit_document::{Document, Editor, FileError, Lock, Model, Operation, StepId, file};

/// Chord tolerance of the meshes faces are measured on, in mm.
const TOLERANCE: f64 = 0.05;
/// Chord tolerance for volume and area: finer, as a number is read.
const MASS_TOLERANCE: f64 = 0.01;

/// Two face normals closer than this (1 − cos) make a flat face.
const FLAT: f64 = 1e-6;

/// An edge of a body: its polyline from the mesh.
pub struct EdgeInfo {
    pub index: usize,
    pub length: f64,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub middle: [f64; 3],
    /// The direction of a straight edge.
    pub line: Option<[f64; 3]>,
    pub closed: bool,
}

/// How far apart two vertices of one body may be and count as one, in mm.
const SAME_VERTEX: f64 = 1e-6;

pub struct Session {
    pub path: PathBuf,
    editor: Editor,
    model: Model,
    _lock: Option<Lock>,
    pub read_only: bool,
    /// Meshes of the bodies, made when an answer needs them.
    meshes: BTreeMap<StepId, (Mesh, MassProperties)>,
}

/// What a face is, from its mesh.
pub struct FaceInfo {
    pub index: usize,
    pub flat: bool,
    pub area: f64,
    pub centre: [f64; 3],
    /// The normal of a flat face; the mean normal of a curved one.
    pub normal: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Session {
    /// Opens `path`; `create` makes an empty document there if there is no
    /// file. A file another ShapeIt is writing opens read-only.
    pub fn open(path: &Path, create: bool) -> Result<Self, FileError> {
        let document = if !path.exists() && create {
            let document = Document::new();
            file::save(&document, path)?;
            document
        } else {
            file::load(path)?
        };
        let (lock, read_only) = match Lock::take(path) {
            Ok(lock) => (Some(lock), false),
            Err(FileError::Locked) => (None, true),
            Err(e) => return Err(e),
        };
        let mut session = Self {
            path: path.to_owned(),
            editor: Editor::new(document),
            model: Model::new(),
            _lock: lock,
            read_only,
            meshes: BTreeMap::new(),
        };
        session.rebuild();
        Ok(session)
    }

    pub fn document(&self) -> &Document {
        self.editor.document()
    }

    fn rebuild(&mut self) {
        self.model.rebuild(
            self.editor.document(),
            isolate::DEFAULT_LIMIT,
            &Cancel::new(),
        );
        self.meshes.clear();
    }

    pub fn bodies(&self) -> BTreeMap<StepId, Body> {
        self.model.bodies()
    }

    pub fn errors(&self) -> Vec<(StepId, shapeit_core::CoreError)> {
        self.model.errors()
    }

    /// The mesh and mass properties of `body`, isolated like any kernel call.
    pub fn mesh(&mut self, body: StepId) -> Option<&(Mesh, MassProperties)> {
        if !self.meshes.contains_key(&body) {
            let b = self.model.bodies().get(&body)?.clone();
            let made = isolate::run(isolate::DEFAULT_LIMIT, &Cancel::new(), move || {
                Ok((b.mesh(TOLERANCE), b.mass_properties(MASS_TOLERANCE)))
            })
            .ok()?;
            self.meshes.insert(body, made);
        }
        self.meshes.get(&body)
    }

    pub fn is_exact(&self, body: StepId) -> bool {
        self.model.bodies().get(&body).is_some_and(Body::is_exact)
    }

    /// The faces of `body` from its mesh.
    pub fn faces(&mut self, body: StepId) -> Vec<FaceInfo> {
        let Some((mesh, _)) = self.mesh(body) else {
            return Vec::new();
        };
        mesh.faces
            .iter()
            .enumerate()
            .map(|(index, &(start, end))| face_info(mesh, index, start, end))
            .collect()
    }

    /// The edges of `body` from its mesh.
    pub fn edges(&mut self, body: StepId) -> Vec<EdgeInfo> {
        let Some((mesh, _)) = self.mesh(body) else {
            return Vec::new();
        };
        mesh.edges
            .iter()
            .enumerate()
            .filter(|(_, line)| line.len() >= 2)
            .map(|(index, line)| edge_info(index, line))
            .collect()
    }

    /// The vertices of `body`: the ends of its open edges, each once.
    pub fn vertices(&mut self, body: StepId) -> Vec<[f64; 3]> {
        let mut out: Vec<[f64; 3]> = Vec::new();
        for edge in self.edges(body) {
            if edge.closed {
                continue;
            }
            for p in [edge.start, edge.end] {
                if !out
                    .iter()
                    .any(|q| dot(sub(p, *q), sub(p, *q)) < SAME_VERTEX * SAME_VERTEX)
                {
                    out.push(p);
                }
            }
        }
        out
    }

    /// Runs command `name`: one step, written to the file. A step that
    /// fails is taken back and the reason returned.
    pub fn run(
        &mut self,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<RunResult, (String, String)> {
        if self.read_only {
            return Err(read_only());
        }
        let operation = commands::operation(self.document(), name, args)
            .map_err(|e| (e.code.to_owned(), e.message))?;
        let bodies = self.model.bodies();
        let used: Vec<StepId> = match &operation {
            Operation::Boolean { target, tools, .. } => std::iter::once(*target)
                .chain(tools.iter().copied())
                .collect(),
            Operation::Move { bodies, .. }
            | Operation::Rotate { bodies, .. }
            | Operation::Delete { bodies } => bodies.clone(),
            Operation::Primitive { .. } => Vec::new(),
        };
        if let Some(gone) = used.iter().find(|id| !bodies.contains_key(id)) {
            return Err((
                "unknown_body".into(),
                format!("there is no body {} now; `list` names them", body_id(*gone)),
            ));
        }
        let label = commands::label(&operation);
        let kept = operation.clone();
        let step = self.editor.change(&label, |d| d.push(operation));
        let (created, changed, deleted) = commands::effect(&kept, step);
        self.rebuild();
        if let Some((_, error)) = self.errors().into_iter().find(|(id, _)| *id == step) {
            self.editor.undo();
            self.rebuild();
            return Err((
                format!(
                    "step_failed_{}",
                    error
                        .kind
                        .message_key()
                        .trim_start_matches("core-error-")
                        .replace('-', "_")
                ),
                format!("{}; nothing was changed", error.detail),
            ));
        }
        self.save()?;
        Ok(RunResult {
            step,
            created,
            changed,
            deleted,
        })
    }

    /// Takes back the last step (`redo` false) or puts it back.
    pub fn undo(&mut self, redo: bool) -> Result<Option<String>, (String, String)> {
        if self.read_only {
            return Err(read_only());
        }
        let label = if redo {
            self.editor.redo()
        } else {
            self.editor.undo()
        };
        if label.is_some() {
            self.rebuild();
            self.save()?;
        }
        Ok(label)
    }

    fn save(&mut self) -> Result<(), (String, String)> {
        file::save(self.editor.document(), &self.path)
            .map_err(|e| ("file_error".to_owned(), format!("{e:?}")))?;
        self.editor.mark_saved();
        Ok(())
    }
}

pub struct RunResult {
    pub step: StepId,
    pub created: Vec<StepId>,
    pub changed: Vec<StepId>,
    pub deleted: Vec<StepId>,
}

fn read_only() -> (String, String) {
    (
        "read_only".into(),
        "another ShapeIt is writing this file; it is open read-only".into(),
    )
}

fn face_info(mesh: &Mesh, index: usize, start: u32, end: u32) -> FaceInfo {
    let mut area = 0.0;
    let mut centre = [0.0; 3];
    let mut normal = [0.0; 3];
    let mut first: Option<[f64; 3]> = None;
    let mut flat = true;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for t in start..end {
        let corner = |k: usize| {
            let i = mesh.indices[t as usize * 3 + k] as usize;
            mesh.positions[i].map(f64::from)
        };
        let (a, b, c) = (corner(0), corner(1), corner(2));
        for p in [a, b, c] {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        let n = cross(sub(b, a), sub(c, a));
        let doubled = dot(n, n).sqrt();
        if doubled <= 0.0 {
            continue;
        }
        let unit = n.map(|v| v / doubled);
        match first {
            None => first = Some(unit),
            Some(f) => flat &= 1.0 - dot(f, unit) < FLAT,
        }
        area += doubled / 2.0;
        for i in 0..3 {
            centre[i] += (a[i] + b[i] + c[i]) / 3.0 * doubled / 2.0;
            normal[i] += n[i];
        }
    }
    if area > 0.0 {
        centre = centre.map(|v| v / area);
    }
    let length = dot(normal, normal).sqrt();
    if length > 0.0 {
        normal = normal.map(|v| v / length);
    }
    FaceInfo {
        index,
        flat,
        area,
        centre,
        normal,
        min,
        max,
    }
}

fn edge_info(index: usize, line: &[[f32; 3]]) -> EdgeInfo {
    let points: Vec<[f64; 3]> = line.iter().map(|p| p.map(f64::from)).collect();
    let lengths: Vec<f64> = points
        .windows(2)
        .map(|w| dot(sub(w[1], w[0]), sub(w[1], w[0])).sqrt())
        .collect();
    let length: f64 = lengths.iter().sum();
    let (start, end) = (points[0], points[points.len() - 1]);
    // The point halfway along.
    let mut middle = start;
    let mut walked = 0.0;
    for (w, l) in points.windows(2).zip(&lengths) {
        if walked + l >= length / 2.0 && *l > 0.0 {
            let t = (length / 2.0 - walked) / l;
            middle = [0, 1, 2].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t);
            break;
        }
        walked += l;
    }
    let chord = sub(end, start);
    let span = dot(chord, chord).sqrt();
    let closed = span <= SAME_VERTEX.max(length * 1e-9);
    // Straight when every point lies on the chord.
    let line = (!closed && span > 0.0)
        .then(|| chord.map(|v| v / span))
        .filter(|d| {
            points.iter().all(|p| {
                let r = sub(*p, start);
                let along = dot(r, *d);
                let off = sub(r, d.map(|v| v * along));
                dot(off, off).sqrt() <= 1e-6 * span.max(1.0)
            })
        });
    EdgeInfo {
        index,
        length,
        start,
        end,
        middle,
        line,
        closed,
    }
}

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
