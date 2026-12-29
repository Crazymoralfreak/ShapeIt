//! The document MCP works on: a `.shapeit` file opened without a window, or
//! the document of an open window. Its history, the model rebuilt from it,
//! and the answers the tools give about it.
//!
//! Without a window there is no one to confirm a change, so `run`, `undo`
//! and `redo` write the file at once (atomically, with a `.bak` of what it
//! replaces). With a window, changes go into a proposal the person accepts
//! or rejects there, and the tools read the proposal's state.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use shapeit_core::{Body, Cancel, FaceInfo, MassProperties, Mesh, isolate};
use shapeit_document::commands::{self, body_id};
use shapeit_document::proposal::{Author, Proposal};
use shapeit_document::{Document, Editor, FileError, Lock, Model, Operation, StepId, file};

/// What an open window shares with an MCP client.
#[derive(Clone, Debug)]
pub struct WindowState {
    /// The window's document: its file name, or a name for an unsaved one.
    pub name: String,
    pub document: Document,
    /// The open proposal, whoever made it.
    pub proposal: Option<Proposal>,
    /// Ids of what is selected: `b1`, `b1.f3`.
    pub selection: Vec<String>,
    /// The window cannot write its file.
    pub read_only: bool,
    /// The person allowed clients to accept their own proposals.
    pub accept_allowed: bool,
}

/// What a client decided about the proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Accept,
    Reject,
}

/// The link of a session to an open window.
pub struct Window {
    pub state: WindowState,
    /// Who the client is, as its proposals name it.
    pub author: Author,
    /// The proposal changed since the window last took it.
    pub proposal_changed: bool,
    pub outcome: Option<Outcome>,
}

/// Chord tolerance of the meshes faces are measured on, in mm.
const TOLERANCE: f64 = 0.05;
/// Chord tolerance for volume and area: finer, as a number is read.
const MASS_TOLERANCE: f64 = 0.01;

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
    /// Set when the document is a window's.
    pub window: Option<Window>,
    /// Meshes of the bodies, made when an answer needs them.
    meshes: BTreeMap<StepId, (Mesh, MassProperties)>,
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
            window: None,
            meshes: BTreeMap::new(),
        };
        session.rebuild();
        Ok(session)
    }

    /// A session on the document of an open window.
    pub fn for_window(state: WindowState, author: Author) -> Self {
        let mut session = Self {
            path: PathBuf::from(&state.name),
            editor: Editor::new(Document::new()),
            model: Model::new(),
            _lock: None,
            read_only: state.read_only,
            window: None,
            meshes: BTreeMap::new(),
        };
        session.sync(state, author);
        session
    }

    /// Takes the window's state as it is now. The tools read the proposal
    /// if there is one: what the client changed is what it sees.
    pub fn sync(&mut self, state: WindowState, author: Author) {
        let shown = state
            .proposal
            .as_ref()
            .map_or(&state.document, |p| &p.document)
            .clone();
        self.path = PathBuf::from(&state.name);
        self.read_only = state.read_only;
        let (proposal_changed, outcome) = self
            .window
            .take()
            .map_or((false, None), |w| (w.proposal_changed, w.outcome));
        self.window = Some(Window {
            state,
            author,
            proposal_changed,
            outcome,
        });
        if *self.editor.document() != shown {
            self.editor = Editor::new(shown);
            self.rebuild();
        }
    }

    /// The window's selection, if this is a window's document.
    pub fn selection(&self) -> Option<&[String]> {
        self.window.as_ref().map(|w| w.state.selection.as_slice())
    }

    /// A command of a window's client goes into the proposal.
    fn run_in_proposal(
        &mut self,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<RunResult, (String, String)> {
        let args = self.with_face_plane(name, args)?;
        let Some(window) = &mut self.window else {
            return Err(("no_window".into(), "there is no window".into()));
        };
        let base = window.state.document.clone();
        let author = window.author.clone();
        let proposal = window
            .state
            .proposal
            .get_or_insert_with(|| Proposal::new(base, author));
        let step = proposal
            .run(name, &args)
            .map_err(|e| (e.code.to_owned(), e.message))?;
        let operation = proposal.document.step(step).map(|s| s.operation.clone());
        let details = proposal
            .changes
            .last()
            .map_or(serde_json::Value::Null, |c| c.details.clone());
        let shown = proposal.document.clone();
        self.editor = Editor::new(shown);
        self.rebuild();
        if let Some((_, error)) = self.errors().into_iter().find(|(id, _)| *id == step) {
            if let Some(window) = &mut self.window {
                if let Some(proposal) = &mut window.state.proposal {
                    proposal.undo();
                    if proposal.changes.is_empty() {
                        window.state.proposal = None;
                    }
                }
                let back = window
                    .state
                    .proposal
                    .as_ref()
                    .map_or(&window.state.document, |p| &p.document)
                    .clone();
                self.editor = Editor::new(back);
                self.rebuild();
            }
            return Err(step_failed(&error));
        }
        if let Some(window) = &mut self.window {
            window.proposal_changed = true;
        }
        let (created, changed, deleted) = match &operation {
            Some(op) => commands::effect(op, step),
            None => (Vec::new(), Vec::new(), Vec::new()),
        };
        Ok(RunResult {
            step,
            created,
            changed,
            deleted,
            details,
        })
    }

    /// `sketch.new` on a `face`: the face's plane, from the model, is added
    /// as `origin` and `normal` unless they are given.
    fn with_face_plane(
        &mut self,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, (String, String)> {
        let mut args = args.clone();
        let face = args
            .get("face")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let (Some(face), "sketch.new") = (face, name) else {
            return Ok(args);
        };
        if args.get("normal").is_some_and(|n| !n.is_null()) {
            return Ok(args);
        }
        let bad = || {
            (
                "bad_argument".to_owned(),
                format!("`face` must be a flat face such as b1.f2; {face} is not one"),
            )
        };
        let (body, index) = match commands::parse_id(&face) {
            Some((body, Some(index))) => (body, index),
            _ => return Err(bad()),
        };
        let info = self
            .faces(body)
            .into_iter()
            .find(|f| f.index == index)
            .ok_or_else(bad)?;
        if !info.flat {
            return Err(bad());
        }
        if let Some(map) = args.as_object_mut() {
            map.insert("origin".into(), serde_json::json!(info.centre));
            map.insert("normal".into(), serde_json::json!(info.normal));
            map.insert("plane".into(), serde_json::json!("custom"));
        }
        Ok(args)
    }

    /// Takes back the client's last change to the proposal.
    fn undo_in_proposal(&mut self) -> Result<Option<String>, (String, String)> {
        let Some(window) = &mut self.window else {
            return Ok(None);
        };
        let Some(proposal) = &mut window.state.proposal else {
            return Ok(None);
        };
        let label = proposal.changes.last().map(|c| c.command.clone());
        proposal.undo();
        if proposal.changes.is_empty() {
            window.state.proposal = None;
        }
        window.proposal_changed = true;
        let back = window
            .state
            .proposal
            .as_ref()
            .map_or(&window.state.document, |p| &p.document)
            .clone();
        self.editor = Editor::new(back);
        self.rebuild();
        Ok(label)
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
            .map(|(index, _)| mesh.face_info(index))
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

    /// The vertices of `body`: the ends of its open edges, each once
    /// (numbered as in the window, see `Mesh::corners`).
    pub fn vertices(&mut self, body: StepId) -> Vec<[f64; 3]> {
        self.mesh(body).map_or_else(Vec::new, |(mesh, _)| {
            mesh.corners()
                .into_iter()
                .map(|p| p.map(f64::from))
                .collect()
        })
    }

    /// Runs command `name`: one step, written to the file. A step that
    /// fails is taken back and the reason returned.
    pub fn run(
        &mut self,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<RunResult, (String, String)> {
        if self.window.is_some() {
            return self.run_in_proposal(name, args);
        }
        if self.read_only {
            return Err(read_only());
        }
        if shapeit_document::variants::is_variant_command(name) {
            let mut result = Ok(0);
            self.editor.change(name, |d| {
                result = shapeit_document::variants::change(d, name, args);
            });
            let id = match result {
                Ok(id) => id,
                Err(e) => {
                    self.editor.undo();
                    return Err((e.code.to_owned(), e.message));
                }
            };
            self.save()?;
            return Ok(RunResult {
                step: StepId(0),
                created: Vec::new(),
                changed: Vec::new(),
                deleted: Vec::new(),
                details: serde_json::json!({ "variant": id }),
            });
        }
        if shapeit_document::requirements::is_requirement_command(name) {
            let mut result = Ok(0);
            self.editor.change(name, |d| {
                result = shapeit_document::requirements::change(d, name, args);
            });
            let id = match result {
                Ok(id) => id,
                Err(e) => {
                    self.editor.undo();
                    return Err((e.code.to_owned(), e.message));
                }
            };
            self.save()?;
            return Ok(RunResult {
                step: StepId(0),
                created: Vec::new(),
                changed: Vec::new(),
                deleted: Vec::new(),
                details: serde_json::json!({ "requirement": id }),
            });
        }
        if shapeit_document::variables::is_variable_command(name) {
            let mut result = Ok(Vec::new());
            self.editor.change(name, |d| {
                result = shapeit_document::variables::change(d, name, args);
            });
            let changed = match result {
                Ok(changed) => changed,
                Err(e) => {
                    self.editor.undo();
                    return Err((e.code.to_owned(), e.message));
                }
            };
            self.rebuild();
            self.save()?;
            return Ok(RunResult {
                step: changed.first().copied().unwrap_or(StepId(0)),
                created: Vec::new(),
                changed,
                deleted: Vec::new(),
                details: serde_json::Value::Null,
            });
        }
        let args = self.with_face_plane(name, args)?;
        let command = commands::command(self.document(), name, &args)
            .map_err(|e| (e.code.to_owned(), e.message))?;
        let bodies = self.model.bodies();
        let used: Vec<StepId> = match &command.operation {
            Operation::Boolean { target, tools, .. } => std::iter::once(*target)
                .chain(tools.iter().copied())
                .collect(),
            Operation::Move { bodies, .. }
            | Operation::Rotate { bodies, .. }
            | Operation::Scale { bodies, .. }
            | Operation::Delete { bodies } => bodies.clone(),
            Operation::Copy { body, .. } | Operation::Split { body, .. } => vec![*body],
            Operation::Extrude { target, .. }
            | Operation::Revolve { target, .. }
            | Operation::Sweep { target, .. }
            | Operation::Loft { target, .. } => target.iter().copied().collect(),
            Operation::Fillet { body, .. }
            | Operation::Shell { body, .. }
            | Operation::Process { body, .. }
            | Operation::PushPull { body, .. }
            | Operation::OffsetFaces { body, .. }
            | Operation::DeleteFaces { body, .. }
            | Operation::Thread { body, .. }
            | Operation::MoveHole { body, .. }
            | Operation::MoveElement { body, .. }
            | Operation::Draft { body, .. }
            | Operation::Hole { body, .. }
            | Operation::Mirror { body, .. }
            | Operation::Pattern { body, .. }
            | Operation::Flange { body, .. }
            | Operation::Fold { body, .. }
            | Operation::SheetCut { body, .. } => vec![*body],
            Operation::Mate { bodies, mates } => bodies
                .iter()
                .copied()
                .chain(mates.iter().map(|m| m.to))
                .collect(),
            Operation::Opening { wall, .. } => vec![*wall],
            Operation::Route { .. }
            | Operation::Wall { .. }
            | Operation::Subd { .. }
            | Operation::Slab { .. }
            | Operation::Roof { .. }
            | Operation::Stair { .. }
            | Operation::Primitive { .. }
            | Operation::Part { .. }
            | Operation::Frame { .. }
            | Operation::Import { .. }
            | Operation::Fixed { .. }
            | Operation::Enclosure { .. }
            | Operation::SheetBase { .. }
            | Operation::Scan { .. }
            | Operation::Blank { .. }
            | Operation::Script { .. }
            | Operation::Sketch { .. }
            | Operation::SpaceSketch { .. }
            | Operation::Plane { .. }
            | Operation::Axis { .. } => Vec::new(),
        };
        if let Some(gone) = used.iter().find(|id| !bodies.contains_key(id)) {
            return Err((
                "unknown_body".into(),
                format!("there is no body {} now; `list` names them", body_id(*gone)),
            ));
        }
        let label = commands::label(&command.operation);
        let kept = command.operation.clone();
        let details = command.details.clone();
        let step = self.editor.change(&label, |d| commands::apply(d, command));
        let (created, changed, deleted) = commands::effect(&kept, step);
        self.rebuild();
        if let Some((_, error)) = self.errors().into_iter().find(|(id, _)| *id == step) {
            self.editor.undo();
            self.rebuild();
            return Err(step_failed(&error));
        }
        self.save()?;
        Ok(RunResult {
            step,
            created,
            changed,
            deleted,
            details,
        })
    }

    /// Appends steps brought in from a file, as one change, each with its
    /// name; returns their ids. Not with a window: there the person imports.
    /// Adds the steps `edit` pushes as one change, undone if one of them
    /// fails to build.
    pub fn add_steps(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Document) -> Vec<StepId>,
    ) -> Result<Vec<StepId>, (String, String)> {
        if self.window.is_some() {
            return Err((
                "window_imports".into(),
                "with a window open, files are brought in by the person: File → Import".into(),
            ));
        }
        if self.read_only {
            return Err(read_only());
        }
        let ids = self.editor.change(label, edit);
        self.rebuild();
        let errors = self.errors();
        if let Some((_, error)) = errors.iter().find(|(id, _)| ids.contains(id)) {
            let failed = step_failed(error);
            self.editor.undo();
            self.rebuild();
            return Err(failed);
        }
        self.save()?;
        Ok(ids)
    }

    pub fn add_imported(
        &mut self,
        label: &str,
        steps: Vec<(String, Operation)>,
    ) -> Result<Vec<StepId>, (String, String)> {
        if self.window.is_some() {
            return Err((
                "window_imports".into(),
                "with a window open, files are brought in by the person: File → Import".into(),
            ));
        }
        if self.read_only {
            return Err(read_only());
        }
        let mut ids = Vec::new();
        self.editor.change(label, |d| {
            for (name, operation) in steps {
                let id = d.push(operation);
                d.looks.entry(id).or_default().name = name;
                ids.push(id);
            }
        });
        self.rebuild();
        let errors = self.errors();
        if let Some((_, error)) = errors.iter().find(|(id, _)| ids.contains(id)) {
            let failed = step_failed(error);
            self.editor.undo();
            self.rebuild();
            return Err(failed);
        }
        self.save()?;
        Ok(ids)
    }

    /// A screw in a round hole, with the mates that seat it: one change.
    pub fn add_fastener(
        &mut self,
        body: StepId,
        at: [f64; 3],
        socket: bool,
        length: Option<f64>,
    ) -> Result<(StepId, &'static str, f64), (String, String)> {
        if self.window.is_some() {
            return Err((
                "window_fastener".into(),
                "with a window open, the person adds fasteners on the assembly card".into(),
            ));
        }
        if self.read_only {
            return Err(read_only());
        }
        let screw = shapeit_document::assembly::fastener(&self.bodies(), body, at, socket, length)
            .map_err(|e| (e.code.to_string(), e.message))?;
        let mut made = None;
        self.editor.change("Fastener", |d| {
            let id = d.push(screw.part.clone());
            let mate = d.push(screw.mate(id));
            made = Some((id, mate));
        });
        self.rebuild();
        let errors = self.errors();
        if let Some((id, mate)) = made {
            if let Some((_, error)) = errors.iter().find(|(s, _)| *s == id || *s == mate) {
                let failed = step_failed(error);
                self.editor.undo();
                self.rebuild();
                return Err(failed);
            }
            self.save()?;
            return Ok((id, screw.size, screw.length));
        }
        Err(("failed".into(), "no step was made".into()))
    }

    /// Changes how bodies look or the scene, as one change that undo
    /// takes back; not a step of the history. Not with a window: there
    /// the person chooses.
    pub fn change_looks<T>(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Document) -> Result<T, (String, String)>,
    ) -> Result<T, (String, String)> {
        if self.window.is_some() {
            return Err((
                "window_looks".into(),
                "with a window open, the person chooses materials and the scene in the window"
                    .into(),
            ));
        }
        if self.read_only {
            return Err(read_only());
        }
        let mut changed = self.editor.document().clone();
        let value = edit(&mut changed)?;
        self.editor.change(label, |d| *d = changed);
        self.save()?;
        Ok(value)
    }

    /// The shown bodies with their names.
    pub fn shown_bodies(&self) -> Vec<(String, Body)> {
        let document = self.editor.document();
        self.model
            .bodies()
            .into_iter()
            .filter(|(id, _)| !document.looks.get(id).is_some_and(|l| l.hidden))
            .map(|(id, body)| (document.body_name(id), body))
            .collect()
    }

    /// Takes back the last step (`redo` false) or puts it back.
    pub fn undo(&mut self, redo: bool) -> Result<Option<String>, (String, String)> {
        if self.window.is_some() {
            if redo {
                return Err((
                    "redo_unavailable".into(),
                    "with a window, undo takes back a change of the proposal and there is no redo; run the command again".into(),
                ));
            }
            return self.undo_in_proposal();
        }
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
    /// What a sketch command reports; `null` otherwise.
    pub details: serde_json::Value,
}

fn step_failed(error: &shapeit_core::CoreError) -> (String, String) {
    (
        format!(
            "step_failed_{}",
            error
                .kind
                .message_key()
                .trim_start_matches("core-error-")
                .replace('-', "_")
        ),
        format!("{}; nothing was changed", error.detail),
    )
}

fn read_only() -> (String, String) {
    (
        "read_only".into(),
        "another ShapeIt is writing this file; it is open read-only".into(),
    )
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

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
