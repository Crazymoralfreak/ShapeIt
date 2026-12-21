//! The open document in the window: its history, the model rebuilt on a
//! worker thread (the window never waits for the kernel), the selection,
//! and the file it came from.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};

use eframe::egui;
use shapeit_core::{Cancel, CoreError, MassProperties, Mesh, isolate, mesh::DISPLAY_TOLERANCE};
use shapeit_document::commands::Part;
use shapeit_document::{Document, Editor, FileError, Lock, Model, StepId, file};
use shapeit_render::glam::DVec3;

/// What a rebuild produced: one mesh per body, the steps that failed, and
/// the mass properties shown for a selected body.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub meshes: BTreeMap<StepId, Mesh>,
    pub mass: BTreeMap<StepId, MassProperties>,
    pub errors: Vec<(StepId, CoreError)>,
    /// Bodies that are meshes, not exact surfaces.
    pub faceted: std::collections::BTreeSet<StepId>,
    /// The rebuild was stopped; the model is behind the document.
    pub cancelled: bool,
}

struct Request {
    document: Document,
    cancel: Cancel,
    serial: u64,
}

/// The worker thread that owns the model.
struct Rebuilder {
    requests: mpsc::Sender<Request>,
    results: mpsc::Receiver<(u64, Built)>,
}

impl Rebuilder {
    fn start(ctx: Arc<OnceLock<egui::Context>>) -> Self {
        let (requests, inbox) = mpsc::channel::<Request>();
        let (outbox, results) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("shapeit-rebuild".into())
            .spawn(move || {
                let mut model = Model::new();
                while let Ok(mut request) = inbox.recv() {
                    // Only the newest document matters.
                    while let Ok(newer) = inbox.try_recv() {
                        request = newer;
                    }
                    let built = build(&mut model, &request.document, &request.cancel);
                    if outbox.send((request.serial, built)).is_err() {
                        return;
                    }
                    if let Some(ctx) = ctx.get() {
                        ctx.request_repaint();
                    }
                }
            });
        if let Err(e) = spawned {
            eprintln!("no rebuild thread: {e}");
        }
        Self { requests, results }
    }
}

fn build(model: &mut Model, document: &Document, cancel: &Cancel) -> Built {
    model.rebuild(document, isolate::DEFAULT_LIMIT, cancel);
    let mut built = Built {
        errors: model.errors(),
        cancelled: cancel.is_cancelled(),
        ..Built::default()
    };
    for (id, body) in model.bodies() {
        // Tessellation is kernel code too: isolated like the operations.
        if !body.is_exact() {
            built.faceted.insert(id);
        }
        let meshed = body.clone();
        let mesh = isolate::run(isolate::DEFAULT_LIMIT, cancel, move || {
            Ok((
                meshed.mesh(DISPLAY_TOLERANCE),
                meshed.mass_properties(DISPLAY_TOLERANCE),
            ))
        });
        match mesh {
            Ok((mesh, mass)) => {
                built.meshes.insert(id, mesh);
                built.mass.insert(id, mass);
            }
            Err(e) => built.errors.push((id, e)),
        }
    }
    built
}

/// The document of the window.
pub struct Workspace {
    pub editor: Editor,
    /// The name of a document without a file yet.
    name: Option<String>,
    pub path: Option<PathBuf>,
    lock: Option<Lock>,
    /// Another ShapeIt is editing the file, or a newer one wrote it.
    pub read_only: bool,
    /// The file was written by a newer ShapeIt: shown, never written back.
    pub newer: Option<file::Newer>,
    /// Selected bodies in the order they were picked: the first is what a
    /// boolean changes, the rest are its tools.
    pub selection: Vec<StepId>,
    /// Faces, edges and vertices picked in the viewport, in the order
    /// picked. Their bodies are in `selection` too.
    pub parts: Vec<(StepId, Part)>,
    /// What a click or a box in the viewport picks.
    pub filter: crate::picking::Filter,
    pub built: Built,
    rebuilder: Rebuilder,
    /// Lets the worker wake the window once it exists.
    ctx: Arc<OnceLock<egui::Context>>,
    cancel: Cancel,
    /// Serial of the last request and of the result on screen.
    asked: u64,
    shown: u64,
    /// Bumped whenever `built` changes, for the viewport.
    pub content: u64,
}

impl Workspace {
    pub fn new() -> Self {
        let ctx = Arc::new(OnceLock::new());
        let mut workspace = Self {
            editor: Editor::new(Document::new()),
            name: None,
            path: None,
            lock: None,
            read_only: false,
            newer: None,
            selection: Vec::new(),
            parts: Vec::new(),
            filter: crate::picking::Filter::default(),
            built: Built::default(),
            rebuilder: Rebuilder::start(ctx.clone()),
            ctx,
            cancel: Cancel::new(),
            asked: 0,
            shown: 0,
            content: 0,
        };
        workspace.rebuild();
        workspace
    }

    pub fn document(&self) -> &Document {
        self.editor.document()
    }

    /// Asks the worker to rebuild the current document.
    pub fn rebuild(&mut self) {
        self.cancel.cancel();
        self.cancel = Cancel::new();
        self.asked += 1;
        let request = Request {
            document: self.editor.document().clone(),
            cancel: self.cancel.clone(),
            serial: self.asked,
        };
        if self.rebuilder.requests.send(request).is_err() {
            eprintln!("the rebuild thread is gone");
        }
    }

    /// Takes finished rebuilds. Returns whether the model on screen changed.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let _ = self.ctx.set(ctx.clone());
        let mut changed = false;
        while let Ok((serial, built)) = self.rebuilder.results.try_recv() {
            if serial >= self.shown {
                self.shown = serial;
                self.built = built;
                self.content += 1;
                changed = true;
            }
        }
        if changed {
            let bodies = &self.built.meshes;
            self.selection.retain(|id| bodies.contains_key(id));
            // A rebuilt body may number its parts anew: keep only what still
            // exists. Stable references come with the history (phase 5).
            self.parts.retain(|(id, part)| {
                bodies.get(id).is_some_and(|mesh| match part {
                    Part::Body => true,
                    Part::Face(k) => *k < mesh.faces.len(),
                    Part::Edge(k) => *k < mesh.edges.len(),
                    Part::Vertex(k) => *k < mesh.corners().len(),
                })
            });
        }
        changed
    }

    /// A rebuild is under way.
    pub fn busy(&self) -> bool {
        self.shown < self.asked
    }

    /// Stops the rebuild under way (Esc).
    pub fn cancel(&mut self) {
        self.cancel.cancel();
    }

    /// Changes the document as one undoable step, then rebuilds.
    pub fn change<T>(&mut self, label: &str, edit: impl FnOnce(&mut Document) -> T) -> T {
        let result = self.editor.change(label, edit);
        self.rebuild();
        result
    }

    pub fn undo(&mut self) -> bool {
        let done = self.editor.undo().is_some();
        if done {
            self.rebuild();
        }
        done
    }

    pub fn redo(&mut self) -> bool {
        let done = self.editor.redo().is_some();
        if done {
            self.rebuild();
        }
        done
    }

    /// Waits for the rebuild under way: for tests.
    #[cfg(test)]
    pub fn wait(&mut self, ctx: &egui::Context) {
        let started = std::time::Instant::now();
        while self.busy() && started.elapsed() < isolate::DEFAULT_LIMIT {
            if !self.poll(ctx) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }

    /// Selects `body`, or adds it to the selection.
    pub fn select(&mut self, body: Option<StepId>, add: bool) {
        if !add {
            self.selection.clear();
            self.parts.clear();
        }
        if let Some(body) = body {
            if let Some(at) = self.selection.iter().position(|b| *b == body) {
                if add {
                    self.selection.remove(at);
                }
            } else {
                self.selection.push(body);
            }
        }
    }

    /// Selects what a click picked, or with `add` adds it to the selection
    /// or takes it out. A face, an edge or a vertex selects its body too.
    pub fn pick_part(&mut self, hit: Option<(StepId, Part)>, add: bool) {
        match hit {
            None | Some((_, Part::Body)) => self.select(hit.map(|(body, _)| body), add),
            Some((body, part)) => {
                if !add {
                    self.selection.clear();
                    self.parts.clear();
                }
                if let Some(at) = self.parts.iter().position(|p| *p == (body, part)) {
                    self.parts.remove(at);
                    if !self.parts.iter().any(|(b, _)| *b == body) {
                        self.selection.retain(|b| *b != body);
                    }
                } else {
                    self.parts.push((body, part));
                    if !self.selection.contains(&body) {
                        self.selection.push(body);
                    }
                }
            }
        }
    }

    /// Selects what a box picked; with `add`, adds it to the selection.
    pub fn pick_many(&mut self, hits: &[(StepId, Part)], add: bool) {
        if !add {
            self.selection.clear();
            self.parts.clear();
        }
        for &(body, part) in hits {
            if part != Part::Body && !self.parts.contains(&(body, part)) {
                self.parts.push((body, part));
            }
            if !self.selection.contains(&body) {
                self.selection.push(body);
            }
        }
    }

    /// Replaces the document with an empty one.
    pub fn clear(&mut self) {
        self.editor = Editor::new(Document::new());
        self.name = None;
        self.path = None;
        self.lock = None;
        self.read_only = false;
        self.newer = None;
        self.selection.clear();
        self.parts.clear();
        self.rebuild();
    }

    /// Opens `path`. A file another ShapeIt is editing, or one a newer
    /// ShapeIt wrote, opens read-only.
    pub fn open(&mut self, path: &Path) -> Result<(), FileError> {
        let (document, newer) = match file::load(path) {
            Ok(document) => (document, None),
            Err(FileError::NewerSchema(_)) => {
                let (document, newer) = file::load_newer(path)?;
                (document, Some(newer))
            }
            Err(e) => return Err(e),
        };
        let (lock, read_only) = match (&newer, Lock::take(path)) {
            (Some(_), _) => (None, true),
            (None, Ok(lock)) => (Some(lock), false),
            (None, Err(FileError::Locked)) => (None, true),
            (None, Err(e)) => return Err(e),
        };
        self.newer = newer;
        self.editor = Editor::new(document);
        self.name = None;
        self.path = Some(path.to_owned());
        self.lock = lock;
        self.read_only = read_only;
        self.selection.clear();
        self.parts.clear();
        self.rebuild();
        Ok(())
    }

    /// Saves to `path` and keeps writing there.
    pub fn save_to(&mut self, path: &Path) -> Result<(), FileError> {
        if self.read_only && self.path.as_deref() == Some(path) {
            // Over a newer file it would lose what this version cannot
            // read; over one another ShapeIt edits, that one's work.
            return Err(match &self.newer {
                Some(newer) => FileError::NewerSchema(newer.schema),
                None => FileError::Locked,
            });
        }
        if self.path.as_deref() != Some(path) {
            self.lock = Some(Lock::take(path)?);
            self.read_only = false;
            self.newer = None;
        }
        file::save(self.editor.document(), path)?;
        self.path = Some(path.to_owned());
        self.editor.mark_saved();
        Ok(())
    }

    /// A new, unsaved document named `name`: an example, say.
    pub fn open_copy(&mut self, document: Document, name: &str) {
        self.clear();
        self.editor = Editor::new(document);
        self.name = Some(name.to_owned());
        self.rebuild();
    }

    /// The name of the document: its file's, or the one it was opened with.
    pub fn name(&self) -> Option<String> {
        self.path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| self.name.clone())
    }

    /// The window title: the file name, `*` when changed.
    pub fn title(&self) -> String {
        let name = self.name();
        let dirty = if self.editor.is_dirty() { "*" } else { "" };
        match name {
            Some(name) => format!("{name}{dirty} — ShapeIt"),
            None => format!("ShapeIt{dirty}"),
        }
    }

    /// The bounds of all visible bodies, for "Fit to view".
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let document = self.editor.document();
        let mut out: Option<(DVec3, DVec3)> = None;
        for (id, mass) in &self.built.mass {
            if document.looks.get(id).is_some_and(|l| l.hidden) {
                continue;
            }
            let (lo, hi) = (DVec3::from(mass.min), DVec3::from(mass.max));
            out = Some(match out {
                Some((a, b)) => (a.min(lo), b.max(hi)),
                None => (lo, hi),
            });
        }
        out
    }

    /// The bounds of the selected bodies, or of everything shown when
    /// nothing is selected.
    pub fn frame_bounds(&self) -> Option<(DVec3, DVec3)> {
        let mut out: Option<(DVec3, DVec3)> = None;
        for id in &self.selection {
            let Some(mass) = self.built.mass.get(id) else {
                continue;
            };
            let (lo, hi) = (DVec3::from(mass.min), DVec3::from(mass.max));
            out = Some(match out {
                Some((a, b)) => (a.min(lo), b.max(hi)),
                None => (lo, hi),
            });
        }
        out.or_else(|| self.bounds())
    }

    /// The distance along a ray from the camera to the nearest face shown,
    /// with its body and index.
    pub fn hit(&self, origin: DVec3, direction: DVec3) -> Option<(f64, StepId, usize)> {
        let document = self.editor.document();
        let mut best: Option<(f64, StepId, usize)> = None;
        for (id, mesh) in &self.built.meshes {
            if document.looks.get(id).is_some_and(|l| l.hidden) {
                continue;
            }
            for t in 0..mesh.triangle_count() {
                let corner = |k: usize| {
                    let p = mesh.positions[mesh.indices[t * 3 + k] as usize];
                    DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
                };
                if let Some(distance) = hit(origin, direction, [corner(0), corner(1), corner(2)])
                    && best.is_none_or(|(d, _, _)| distance < d)
                    && let Some(face) = mesh.face_of(t as u32)
                {
                    best = Some((distance, *id, face));
                }
            }
        }
        best
    }
}

/// Möller–Trumbore: the distance along the ray to the triangle, either side.
fn hit(origin: DVec3, direction: DVec3, [a, b, c]: [DVec3; 3]) -> Option<f64> {
    let (ab, ac) = (b - a, c - a);
    let p = direction.cross(ac);
    let det = ab.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inverse = 1.0 / det;
    let s = origin - a;
    let u = s.dot(p) * inverse;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(ab);
    let v = direction.dot(q) * inverse;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = ac.dot(q) * inverse;
    (distance > 0.0).then_some(distance)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_ray_hits_a_triangle_from_either_side() {
        let triangle = [DVec3::ZERO, DVec3::X, DVec3::Y];
        let down = hit(DVec3::new(0.2, 0.2, 5.0), DVec3::NEG_Z, triangle).unwrap();
        assert!((down - 5.0).abs() < 1e-9);
        assert!(hit(DVec3::new(0.2, 0.2, -5.0), DVec3::Z, triangle).is_some());
        assert!(hit(DVec3::new(2.0, 2.0, 5.0), DVec3::NEG_Z, triangle).is_none());
        assert!(hit(DVec3::new(0.2, 0.2, 5.0), DVec3::Z, triangle).is_none());
    }
}
