//! The open document in the window: its history, the model rebuilt on a
//! worker thread (the window never waits for the kernel), the selection,
//! and the file it came from.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

use eframe::egui;
use shapeit_core::compare::{self, Comparison};
use shapeit_core::{Cancel, CoreError, MassProperties, Mesh, isolate, mesh::DISPLAY_TOLERANCE};
use shapeit_document::commands::Part;
use shapeit_document::proposal::{AcceptError, Author, Proposal, ReplayError};
use shapeit_document::{Document, Editor, FileError, Lock, Model, StepId, file};
use shapeit_render::glam::DVec3;

use crate::sketch_places::{self, Offered};

/// What a rebuild produced: one mesh per body, the steps that failed, and
/// the mass properties shown for a selected body.
#[derive(Clone, Debug, Default)]
pub struct Built {
    /// The bodies themselves, for exact sizes of their parts.
    pub bodies: BTreeMap<StepId, shapeit_core::Body>,
    /// Shared: what keeps a mesh past a rebuild does not copy it.
    pub meshes: BTreeMap<StepId, Arc<Mesh>>,
    /// Which version of itself each body is: see `Model::versions`.
    pub versions: BTreeMap<StepId, u64>,
    /// What each body offers a sketch to snap to.
    pub(crate) offered: BTreeMap<StepId, Arc<Offered>>,
    /// Sketches whose face has moved since they were drawn, by where
    /// their plane lies now.
    pub planes: BTreeMap<StepId, shapeit_sketch::SketchPlane>,
    /// Linked copies and the body each repeats.
    pub links: BTreeMap<StepId, StepId>,
    pub mass: BTreeMap<StepId, MassProperties>,
    pub errors: Vec<(StepId, CoreError)>,
    /// Each built step, with its error and how long it took.
    pub states: Vec<shapeit_document::regen::StepState>,
    /// Bodies that are meshes, not exact surfaces.
    pub faceted: std::collections::BTreeSet<StepId>,
    /// The rebuild was stopped; the model is behind the document.
    pub cancelled: bool,
    /// Threads only noted, for the view to mark: found once per rebuild,
    /// since looking for them in every frame froze a big model.
    pub threads: Vec<shapeit_document::threads::Noted>,
    /// Where the time of this rebuild went.
    pub spent: Spent,
}

/// The parts of a rebuild, for the diagnostic log: which of them to speed up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spent {
    /// Building the steps of the history.
    pub history: std::time::Duration,
    /// Meshing and weighing the bodies that changed.
    pub shapes: std::time::Duration,
    /// Finding where the noted threads lie.
    pub threads: std::time::Duration,
}

/// Which document a rebuild is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Document,
    Proposal,
}

struct Request {
    kind: Kind,
    document: Document,
    cancel: Cancel,
    serial: u64,
    /// What the file stored as built, to take up before building.
    cache: Option<Vec<u8>>,
    /// How many of the last steps stay quick to change.
    keep: usize,
    /// Asks for the built model as bytes instead of a rebuild.
    stored: Option<mpsc::Sender<Option<Vec<u8>>>>,
}

/// The worker thread that owns the model. The document and a proposal on
/// it share the model: the proposal is the document with steps added, so
/// the model's cache of steps serves both.
struct Rebuilder {
    requests: mpsc::Sender<Request>,
    results: mpsc::Receiver<(Kind, u64, Built)>,
}

impl Rebuilder {
    fn start(ctx: Arc<OnceLock<egui::Context>>, at: Arc<AtomicUsize>) -> Self {
        let (requests, inbox) = mpsc::channel::<Request>();
        let (outbox, results) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("shapeit-rebuild".into())
            .spawn(move || {
                let mut model = Model::new();
                let mut looks = Looks::default();
                let watched = at;
                model.watch(watched.clone());
                while let Ok(first) = inbox.recv() {
                    // Only the newest of each kind matters; the document
                    // goes first.
                    let mut newest: [Option<Request>; 2] = [None, None];
                    let mut asked: Vec<Request> = Vec::new();
                    // A file's stored build must not be lost with a
                    // request a newer one replaces.
                    let mut cache = None;
                    let mut keep = |mut r: Request| {
                        if r.stored.is_some() {
                            asked.push(r);
                            return;
                        }
                        cache = r.cache.take().or(cache.take());
                        let slot = usize::from(r.kind == Kind::Proposal);
                        newest[slot] = Some(r);
                    };
                    keep(first);
                    while let Ok(newer) = inbox.try_recv() {
                        keep(newer);
                    }
                    for request in newest.into_iter().flatten() {
                        model.set_keep(request.keep);
                        if let Some(bytes) = cache.take() {
                            // Kernel code reads it: a bad file only costs
                            // the time to build.
                            let document = request.document.clone();
                            let mut taken = std::mem::take(&mut model);
                            taken =
                                isolate::run(isolate::DEFAULT_LIMIT, &request.cancel, move || {
                                    taken.restore(&document, &bytes);
                                    Ok(taken)
                                })
                                .unwrap_or_default();
                            taken.watch(watched.clone());
                            model = taken;
                        }
                        let built =
                            build(&mut model, &mut looks, &request.document, &request.cancel);
                        if outbox.send((request.kind, request.serial, built)).is_err() {
                            return;
                        }
                        if let Some(ctx) = ctx.get() {
                            ctx.request_repaint();
                        }
                    }
                    for request in asked {
                        if let Some(reply) = request.stored {
                            // Nobody waiting any more is no matter.
                            let _ = reply.send(model.snapshot(&request.document));
                        }
                    }
                }
            });
        if let Err(e) = spawned {
            eprintln!("no rebuild thread: {e}");
        }
        Self { requests, results }
    }
}

/// How fine the display meshes are: coarser in a big assembly, so that it
/// still turns smoothly (plan Д-34). Sizes and mass stay as fine as ever.
fn tolerance_for(bodies: usize) -> f64 {
    let coarser = match bodies {
        0..=100 => 1.0,
        101..=500 => 3.0,
        _ => 8.0,
    };
    DISPLAY_TOLERANCE * coarser
}

/// What was made of one body for the window.
type Look = (Arc<Mesh>, MassProperties, Arc<Offered>);

/// The mesh and mass of each body, by its version and how fine the mesh
/// is, for the last two builds: a change to one body leaves the others as
/// they are, and going back one finds them.
#[derive(Default)]
struct Looks {
    now: HashMap<(u64, u64), Look>,
    before: HashMap<(u64, u64), Look>,
    /// Shared with the thread that searches, so that a search given up on
    /// does not take with it all that was found before.
    threads: Arc<std::sync::Mutex<shapeit_document::threads::Found>>,
}

fn build(model: &mut Model, looks: &mut Looks, document: &Document, cancel: &Cancel) -> Built {
    let started = std::time::Instant::now();
    model.rebuild(document, isolate::DEFAULT_LIMIT, cancel);
    let mut built = Built {
        errors: model.errors(),
        states: model.states(),
        cancelled: cancel.is_cancelled(),
        planes: model.planes(),
        links: model.links(),
        ..Built::default()
    };
    let bodies = model.bodies();
    let versions = model.versions();
    built.spent.history = started.elapsed();
    let tolerance = tolerance_for(bodies.len());
    let mut shown = HashMap::new();
    for (id, body) in bodies {
        // Tessellation is kernel code too: isolated like the operations.
        if !body.is_exact() {
            built.faceted.insert(id);
        }
        let key = versions.get(&id).map(|&v| (v, tolerance.to_bits()));
        let made = key.and_then(|k| looks.now.get(&k).or_else(|| looks.before.get(&k)).cloned());
        let meshed = body.clone();
        let mesh = match made {
            Some(made) => Ok(made),
            None => isolate::run(isolate::DEFAULT_LIMIT, cancel, move || {
                let mesh = meshed.mesh(tolerance);
                // What the window would else work out on first use.
                mesh.prepare();
                let offered = Arc::new(sketch_places::offered(&mesh));
                let mass = meshed.mass_properties(DISPLAY_TOLERANCE);
                Ok((Arc::new(mesh), mass, offered))
            }),
        };
        match mesh {
            Ok((mesh, mass, offered)) => {
                if let Some(key) = key {
                    shown.insert(key, (mesh.clone(), mass, offered.clone()));
                }
                built.offered.insert(id, offered);
                built.meshes.insert(id, mesh);
                built.mass.insert(id, mass);
                built.bodies.insert(id, body);
                if let Some(&version) = versions.get(&id) {
                    built.versions.insert(id, version);
                }
            }
            Err(e) => built.errors.push((id, e)),
        }
    }
    // What the last build showed and this one did not stays for going back.
    // A rebuild given up on has seen only some bodies: it adds to what is
    // remembered and drops nothing.
    if cancel.is_cancelled() {
        looks.now.extend(shown);
    } else {
        looks.before = std::mem::replace(&mut looks.now, shown);
    }
    built.spent.shapes = started.elapsed() - built.spent.history;
    let (noted, solids) = (document.clone(), built.bodies.clone());
    // The marks of the threads are found on meshes as fine as sizes are.
    let meshes = if tolerance == DISPLAY_TOLERANCE {
        built.meshes.clone()
    } else {
        BTreeMap::new()
    };
    let shared = Arc::clone(&looks.threads);
    let versions = built.versions.clone();
    match isolate::run(isolate::DEFAULT_LIMIT, cancel, move || {
        // Held by an abandoned search: go without what was remembered
        // rather than wait for it.
        let mut fresh = shapeit_document::threads::Found::default();
        let mut held = shared.try_lock();
        let found = held.as_deref_mut().unwrap_or(&mut fresh);
        found.of(&versions);
        Ok(shapeit_document::threads::noted_on(
            &noted, &solids, &meshes, found,
        ))
    }) {
        Ok(threads) => built.threads = threads,
        Err(e) => built.cancelled |= e.kind == shapeit_core::ErrorKind::Cancelled,
    }
    built.spent.threads = started.elapsed() - built.spent.history - built.spent.shapes;
    built.cancelled |= cancel.is_cancelled();
    built
}

/// What the window takes up of a finished rebuild. One cut short has not
/// drawn all its bodies: when a newer one is on the way it is passed over,
/// and when it was stopped by hand the bodies it lost stay as they were
/// shown.
fn take_up(old: &Built, mut new: Built, superseded: bool) -> Option<Built> {
    if !new.cancelled {
        return Some(new);
    }
    if superseded {
        return None;
    }
    for (id, body) in &old.bodies {
        if new.bodies.contains_key(id) {
            continue;
        }
        if let (Some(mesh), Some(mass)) = (old.meshes.get(id), old.mass.get(id)) {
            new.bodies.insert(*id, body.clone());
            new.meshes.insert(*id, mesh.clone());
            new.mass.insert(*id, *mass);
            if let Some(offered) = old.offered.get(id) {
                new.offered.insert(*id, offered.clone());
            }
            if let Some(&version) = old.versions.get(id) {
                new.versions.insert(*id, version);
            }
        }
    }
    Some(new)
}

/// A body coloured by the stress in it.
#[derive(Clone)]
pub struct Heat {
    pub body: StepId,
    pub field: std::sync::Arc<shapeit_topopt::Field>,
    /// The stress the top of the scale stands for, MPa.
    pub peak: f64,
    /// Which answer it is, so the view redraws for a new one.
    pub run: u64,
}

/// The meshes of the bodies and the parts picked in them.
type Picked = (BTreeMap<StepId, Arc<Mesh>>, Vec<(StepId, Part)>);

/// A save being written on a thread of its own.
struct Saving {
    /// What goes into the file.
    document: Document,
    path: PathBuf,
    /// Taken for a file that was not the document's until now.
    lock: Option<Lock>,
    writer: std::thread::JoinHandle<Result<(), FileError>>,
}

/// What the rebuild thread answers with the built model.
fn received(answer: mpsc::Receiver<Option<Vec<u8>>>) -> Option<Vec<u8>> {
    answer
        .recv_timeout(std::time::Duration::from_secs(10))
        .ok()
        .flatten()
}

/// Closing the program must not lose a save half done.
impl Drop for Workspace {
    fn drop(&mut self) {
        self.finish_saving();
    }
}

/// The document of the window.
pub struct Workspace {
    /// A save being written, if one is.
    saving: Option<Saving>,
    /// Why the last save in the background failed, until it is shown.
    save_error: Option<FileError>,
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
    /// What the meshes were before the rebuild under way.
    picked_in: Option<BTreeMap<StepId, Arc<Mesh>>>,
    /// What was picked before a rebuild let some of it go, and the meshes
    /// then: going back to that shape, as a cancel does, picks it again.
    let_go: Option<Picked>,
    /// What a click or a box in the viewport picks.
    pub filter: crate::picking::Filter,
    /// The plane that cuts the view open.
    pub section: Option<crate::section::Cut>,
    /// Bodies touched by the step of the history under the pointer.
    pub touched: Vec<StepId>,
    /// The stress map shown on a body, if the strength card asks for one.
    pub heat: Option<Heat>,
    /// The bodies singled out, if any.
    pub isolation: Option<crate::section::Isolation>,
    /// The whole model seen through, to find what is inside.
    pub xray: bool,
    pub built: Built,
    rebuilder: Rebuilder,
    /// Read from the file being opened, for the next rebuild.
    cache: Option<Vec<u8>>,
    keep: usize,
    /// The step the worker is on.
    at: Arc<AtomicUsize>,
    /// Since when the model on screen has been behind the document.
    behind: Option<std::time::Instant>,
    /// Lets the worker wake the window once it exists.
    ctx: Arc<OnceLock<egui::Context>>,
    cancel: Cancel,
    /// Serial of the last request and of the result on screen.
    asked: u64,
    shown: u64,
    /// Bumped whenever `built` or the proposal shown changes, for the
    /// viewport.
    pub content: u64,
    /// Changes the chat or an outside MCP client propose, not yet accepted.
    pub proposal: Option<Proposal>,
    /// The proposal's model, once rebuilt.
    pub proposal_built: Option<Built>,
    proposal_asked: u64,
    proposal_shown: u64,
    /// Per body, what the proposal adds and takes away: added faces are of
    /// the body in `proposal_built`, removed ones of the body in `built`.
    pub diff: BTreeMap<StepId, Comparison>,
    /// Sizes of parts already measured, for the `content` they are of.
    sizes: std::cell::RefCell<SizeCache>,
    /// Points of scans, unpacked once.
    scan_points:
        std::cell::RefCell<std::collections::HashMap<StepId, std::sync::Arc<Vec<[f64; 3]>>>>,
}

use shapeit_core::measure::{Element, Measured};

/// Measured parts and those being measured, and the `content` they are of.
#[derive(Default)]
struct SizeCache {
    content: u64,
    done: std::collections::HashMap<(StepId, Part), Option<Measured>>,
    running: std::collections::HashMap<(StepId, Part), std::sync::mpsc::Receiver<Option<Measured>>>,
}

/// How long a frame waits for sizes before going on without them; tests
/// wait for them.
const SOON: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(test) { 10_000 } else { 4 });
const MOST_MEASURING: usize = 2;

/// How long measuring one part may take before it is given up.
const MEASURE_LIMIT: std::time::Duration = std::time::Duration::from_secs(8);

/// The proposal in numbers: how the volume and the overall size change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProposalNumbers {
    pub volume_before: f64,
    pub volume_after: f64,
    pub size_before: [f64; 3],
    pub size_after: [f64; 3],
}

impl Workspace {
    pub fn new() -> Self {
        let ctx = Arc::new(OnceLock::new());
        let at = Arc::new(AtomicUsize::new(0));
        let mut workspace = Self {
            editor: Editor::new(Document::new()),
            name: None,
            path: None,
            lock: None,
            saving: None,
            save_error: None,
            read_only: false,
            newer: None,
            selection: Vec::new(),
            parts: Vec::new(),
            picked_in: None,
            let_go: None,
            filter: crate::picking::Filter::default(),
            section: None,
            touched: Vec::new(),
            isolation: None,
            xray: false,
            heat: None,
            built: Built::default(),
            rebuilder: Rebuilder::start(ctx.clone(), at.clone()),
            cache: None,
            keep: shapeit_document::regen::KEPT_STEPS,
            at,
            behind: None,
            ctx,
            cancel: Cancel::new(),
            asked: 0,
            shown: 0,
            content: 0,
            proposal: None,
            sizes: std::cell::RefCell::default(),
            scan_points: std::cell::RefCell::default(),
            proposal_built: None,
            proposal_asked: 0,
            proposal_shown: 0,
            diff: BTreeMap::new(),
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
        if !self.busy() {
            self.behind = Some(std::time::Instant::now());
            self.at.store(0, Ordering::Relaxed);
        }
        self.asked += 1;
        let request = Request {
            kind: Kind::Document,
            document: self.editor.document().clone(),
            cancel: self.cancel.clone(),
            serial: self.asked,
            cache: self.cache.take(),
            keep: self.keep,
            stored: None,
        };
        if self.rebuilder.requests.send(request).is_err() {
            eprintln!("the rebuild thread is gone");
        }
    }

    /// Takes finished rebuilds. Returns whether the model on screen changed.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let _ = self.ctx.set(ctx.clone());
        if let Some(saving) = &self.saving {
            if saving.writer.is_finished() {
                self.finish_saving();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        let mut changed = false;
        let mut proposal_changed = false;
        while let Ok((kind, serial, built)) = self.rebuilder.results.try_recv() {
            match kind {
                Kind::Document if serial >= self.shown => {
                    self.shown = serial;
                    let Some(built) = take_up(&self.built, built, serial < self.asked) else {
                        continue;
                    };
                    // The meshes the parts were picked in, until the last
                    // rebuild asked for is here.
                    if !self.parts.is_empty() && self.picked_in.is_none() {
                        self.picked_in = Some(self.built.meshes.clone());
                    }
                    // A body made while some are shown alone is shown with
                    // them: it would be built out of sight otherwise.
                    if let Some(isolation) = &mut self.isolation {
                        let new = built.meshes.keys();
                        let new = new.filter(|id| !self.built.meshes.contains_key(id));
                        isolation.keep.extend(new.copied());
                    }
                    self.built = built;
                    self.content += 1;
                    changed = true;
                }
                Kind::Proposal if serial >= self.proposal_shown && self.proposal.is_some() => {
                    self.proposal_shown = serial;
                    self.proposal_built = Some(built);
                    self.content += 1;
                    proposal_changed = true;
                }
                _ => {}
            }
        }
        if changed || proposal_changed {
            self.compare();
        }
        // An older rebuild, cut short by a newer one, may lack bodies: it
        // must not drop what is picked.
        if changed && self.shown == self.asked {
            let bodies = &self.built.meshes;
            self.selection.retain(|id| bodies.contains_key(id));
            // A rebuilt body may number its parts anew: each is looked for
            // where it was, and what is gone is let go.
            let before = self.picked_in.take().unwrap_or_default();
            if let Some((_, parts)) = self.let_go.take_if(|(shape, _)| shape == bodies) {
                self.parts = parts;
                for (id, _) in &self.parts {
                    if !self.selection.contains(id) {
                        self.selection.push(*id);
                    }
                }
            } else {
                let kept: Vec<(StepId, Part)> = self
                    .parts
                    .iter()
                    .filter_map(|&(id, part)| {
                        let new = bodies.get(&id)?;
                        let old = before.get(&id).unwrap_or(new);
                        crate::part_anchor::follow(old, new, part).map(|p| (id, p))
                    })
                    .collect();
                if kept.len() < self.parts.len() && self.let_go.is_none() {
                    self.let_go = Some((before, std::mem::take(&mut self.parts)));
                }
                self.parts = kept;
                self.parts.dedup();
            }
        }
        changed
    }

    /// A rebuild is under way.
    pub fn busy(&self) -> bool {
        self.shown < self.asked
    }

    /// While rebuilding: the step being worked on, from 0, and for how long
    /// the model has been behind.
    pub fn computing(&self) -> Option<(usize, std::time::Duration)> {
        let since = self.behind.filter(|_| self.busy())?;
        Some((self.at.load(Ordering::Relaxed), since.elapsed()))
    }

    /// The proposal, begun on the current document if there is none.
    /// The chat and the MCP bridge (phase 2) start proposals with it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn propose(&mut self, author: Author) -> &mut Proposal {
        let document = self.editor.document().clone();
        self.proposal
            .get_or_insert_with(|| Proposal::new(document, author))
    }

    /// Rebuilds the proposal after a change to it.
    pub fn rebuild_proposal(&mut self) {
        let Some(proposal) = &self.proposal else {
            return;
        };
        self.proposal_asked += 1;
        let request = Request {
            kind: Kind::Proposal,
            document: proposal.document.clone(),
            cancel: self.cancel.clone(),
            serial: self.proposal_asked,
            cache: None,
            keep: self.keep,
            stored: None,
        };
        if self.rebuilder.requests.send(request).is_err() {
            eprintln!("the rebuild thread is gone");
        }
    }

    /// The proposal is still being rebuilt.
    pub fn proposal_busy(&self) -> bool {
        self.proposal.is_some() && self.proposal_shown < self.proposal_asked
    }

    /// The document changed since the proposal was made.
    pub fn proposal_stale(&self) -> bool {
        self.proposal
            .as_ref()
            .is_some_and(|p| p.is_stale(self.editor.document()))
    }

    /// Makes the proposal part of the document as one step of undo.
    pub fn accept_proposal(&mut self, label: &str) -> Result<(), AcceptError> {
        let Some(proposal) = &self.proposal else {
            return Err(AcceptError::Empty);
        };
        proposal.accept(&mut self.editor, label)?;
        self.drop_proposal();
        self.rebuild();
        Ok(())
    }

    /// Throws the proposal away; the document stays as it is.
    pub fn reject_proposal(&mut self) {
        self.drop_proposal();
    }

    /// Plays a stale proposal again on the document as it is now.
    pub fn replay_proposal(&mut self) -> Result<(), ReplayError> {
        let Some(proposal) = &self.proposal else {
            return Ok(());
        };
        let again = proposal.replay(self.editor.document())?;
        self.proposal = Some(again);
        self.rebuild_proposal();
        Ok(())
    }

    fn drop_proposal(&mut self) {
        self.proposal = None;
        self.proposal_built = None;
        self.proposal_shown = self.proposal_asked;
        self.diff.clear();
        self.content += 1;
    }

    /// What the proposal changes, face by face.
    fn compare(&mut self) {
        self.diff.clear();
        let Some(after) = &self.proposal_built else {
            return;
        };
        let before = &self.built;
        for (id, new) in &after.meshes {
            let comparison = match before.meshes.get(id) {
                Some(old) => {
                    let size = after.mass.get(id).map_or(1.0, |m| {
                        (0..3).map(|i| m.max[i] - m.min[i]).fold(0.0, f64::max)
                    });
                    compare::faces(old, new, compare::tolerance(size))
                }
                None => Comparison {
                    added: (0..new.faces.len()).collect(),
                    ..Comparison::default()
                },
            };
            if !comparison.is_empty() {
                self.diff.insert(*id, comparison);
            }
        }
        for (id, old) in &before.meshes {
            if !after.meshes.contains_key(id) {
                self.diff.insert(
                    *id,
                    Comparison {
                        removed: (0..old.faces.len()).collect(),
                        ..Comparison::default()
                    },
                );
            }
        }
    }

    /// The volume and overall size before and after the proposal.
    pub fn proposal_numbers(&self) -> Option<ProposalNumbers> {
        let after = self.proposal_built.as_ref()?;
        let sum = |built: &Built| -> (f64, [f64; 3]) {
            let mut volume = 0.0;
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for mass in built.mass.values() {
                volume += mass.volume;
                for i in 0..3 {
                    lo[i] = lo[i].min(mass.min[i]);
                    hi[i] = hi[i].max(mass.max[i]);
                }
            }
            let size = [0, 1, 2].map(|i| (hi[i] - lo[i]).max(0.0));
            (volume, size)
        };
        let (volume_before, size_before) = sum(&self.built);
        let (volume_after, size_after) = sum(after);
        Some(ProposalNumbers {
            volume_before,
            volume_after,
            size_before,
            size_after,
        })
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

    /// Changes the document as part of the last change, and rebuilds.
    pub fn amend<T>(&mut self, edit: impl FnOnce(&mut Document) -> T) -> T {
        let result = self.editor.amend(edit);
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
        while (self.busy() || self.proposal_busy()) && started.elapsed() < isolate::DEFAULT_LIMIT {
            if !self.poll(ctx) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        self.finish_saving();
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

    /// Edges picked for the last change that it did not touch: they are
    /// still picked, while what it did touch has been let go.
    pub fn left_sharp(&self) -> usize {
        if self.let_go.is_none() || self.busy() {
            return 0;
        }
        self.parts
            .iter()
            .filter(|(_, p)| matches!(p, Part::Edge(_)))
            .count()
    }

    /// Selects what a click picked, or with `add` adds it to the selection
    /// or takes it out. A face, an edge or a vertex selects its body too.
    pub fn pick_part(&mut self, hit: Option<(StepId, Part)>, add: bool) {
        // Picked in what is on screen now.
        self.picked_in = None;
        self.let_go = None;
        match hit {
            None | Some((_, Part::Body)) => self.select(hit.map(|(body, _)| body), add),
            Some((body, part)) => {
                // A piece stands for its whole face or edge.
                let part = match (self.built.meshes.get(&body), part) {
                    (Some(m), Part::Face(k)) => Part::Face(m.face_root(k)),
                    (Some(m), Part::Edge(k)) => Part::Edge(m.edge_root(k).unwrap_or(k)),
                    _ => part,
                };
                // Edges are gathered one click after another, as fillets
                // and chamfers take several; a click on nothing lets go.
                let gathering = matches!(part, Part::Edge(_))
                    && !self.parts.is_empty()
                    && self
                        .parts
                        .iter()
                        .all(|(b, p)| *b == body && matches!(p, Part::Edge(_)));
                let add = add || gathering;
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
        self.picked_in = None;
        self.let_go = None;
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
    /// A new document that begins as `document`: nothing to undo yet.
    pub fn start_from(&mut self, document: Document) {
        self.clear();
        self.editor = Editor::new(document);
        self.rebuild();
    }

    pub fn clear(&mut self) {
        self.finish_saving();
        self.editor = Editor::new(Document::new());
        self.name = None;
        self.path = None;
        self.lock = None;
        self.read_only = false;
        self.newer = None;
        self.selection.clear();
        self.parts.clear();
        self.section = None;
        self.isolation = None;
        self.drop_proposal();
        self.rebuild();
    }

    /// Opens `path`. A file another ShapeIt is editing, or one a newer
    /// ShapeIt wrote, opens read-only.
    pub fn open(&mut self, path: &Path) -> Result<(), FileError> {
        self.finish_saving();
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
        self.drop_proposal();
        self.cache = self
            .newer
            .is_none()
            .then(|| file::load_cache(path))
            .flatten();
        self.rebuild();
        Ok(())
    }

    /// Sets how many of the last steps stay quick to change.
    pub fn keep_steps(&mut self, steps: usize) {
        self.keep = steps.max(1);
    }

    /// The built model as the file stores it; none while it is being built,
    /// when the file goes without.
    fn stored(&self) -> Option<Vec<u8>> {
        received(self.stored_later()?)
    }

    /// Asks the rebuild thread for the built model, to be taken when ready.
    fn stored_later(&self) -> Option<mpsc::Receiver<Option<Vec<u8>>>> {
        if self.busy() {
            return None;
        }
        let (reply, answer) = mpsc::channel();
        let request = Request {
            kind: Kind::Document,
            document: self.editor.document().clone(),
            cancel: Cancel::new(),
            serial: self.asked,
            cache: None,
            keep: self.keep,
            stored: Some(reply),
        };
        self.rebuilder.requests.send(request).ok()?;
        Some(answer)
    }

    /// Refuses a save that must not happen; takes the lock a new path needs.
    fn ready_to_save(&self, path: &Path) -> Result<Option<Lock>, FileError> {
        if self.read_only && self.path.as_deref() == Some(path) {
            // Over a newer file it would lose what this version cannot
            // read; over one another ShapeIt edits, that one's work.
            return Err(match &self.newer {
                Some(newer) => FileError::NewerSchema(newer.schema),
                None => FileError::Locked,
            });
        }
        Ok(if self.path.as_deref() == Some(path) {
            None
        } else {
            Some(Lock::take(path)?)
        })
    }

    fn saved(&mut self, path: PathBuf, lock: Option<Lock>, written: Document) {
        if lock.is_some() {
            self.lock = lock;
            self.read_only = false;
            self.newer = None;
        }
        self.path = Some(path);
        self.editor.mark_saved_as(written);
    }

    /// Saves to `path` and keeps writing there; returns when it is written.
    pub fn save_to(&mut self, path: &Path) -> Result<(), FileError> {
        self.finish_saving();
        let lock = self.ready_to_save(path)?;
        let document = self.editor.document().clone();
        file::save_with(&document, self.stored().as_deref(), path)?;
        self.saved(path.to_owned(), lock, document);
        Ok(())
    }

    /// The same without holding the window up: a big model takes half a
    /// second to pack and write. `poll` or `finish_saving` takes the result.
    pub fn save_behind(&mut self, path: &Path) -> Result<(), FileError> {
        self.finish_saving();
        let lock = self.ready_to_save(path)?;
        let document = self.editor.document().clone();
        let built = self.stored_later();
        let (written, at, ctx) = (document.clone(), path.to_owned(), self.ctx.get().cloned());
        let writer = std::thread::Builder::new()
            .name("save".into())
            .spawn(move || {
                let cache = built.and_then(received);
                let done = file::save_with(&written, cache.as_deref(), &at);
                if let Some(ctx) = ctx {
                    ctx.request_repaint();
                }
                done
            })
            .map_err(FileError::Io)?;
        self.saving = Some(Saving {
            document,
            path: path.to_owned(),
            lock,
            writer,
        });
        Ok(())
    }

    /// Waits for a save under way and takes its result: before the document
    /// is replaced, the window closed or another save begun.
    pub fn finish_saving(&mut self) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        match saving.writer.join() {
            Ok(Ok(())) => self.saved(saving.path, saving.lock, saving.document),
            Ok(Err(e)) => self.save_error = Some(e),
            Err(_) => {
                let stopped = std::io::Error::other("the save thread stopped");
                self.save_error = Some(FileError::Io(stopped));
            }
        }
    }

    /// Why a save in the background failed, once.
    pub fn take_save_error(&mut self) -> Option<FileError> {
        self.save_error.take()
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

    /// The scans in the model with their points.
    pub fn scans(&self) -> Vec<(StepId, std::sync::Arc<Vec<[f64; 3]>>)> {
        let document = self.editor.document();
        let mut cache = self.scan_points.borrow_mut();
        shapeit_document::datums::scans(document)
            .into_iter()
            .filter_map(|(id, op)| {
                let shapeit_document::Operation::Scan { points, .. } = op else {
                    return None;
                };
                let points = cache
                    .entry(id)
                    .or_insert_with(|| {
                        std::sync::Arc::new(
                            shapeit_document::import::unpack_points(points).unwrap_or_default(),
                        )
                    })
                    .clone();
                Some((id, points))
            })
            .collect()
    }

    /// The bounds of all visible bodies and scans.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        self.bounds_where(|_| true)
    }

    fn bounds_where(&self, counts: impl Fn(StepId) -> bool) -> Option<(DVec3, DVec3)> {
        let document = self.editor.document();
        let mut out: Option<(DVec3, DVec3)> = None;
        for (id, points) in self.scans() {
            if !counts(id) {
                continue;
            }
            for p in points.iter().step_by((points.len() / 4096).max(1)) {
                let p = DVec3::from(*p);
                out = Some(match out {
                    Some((a, b)) => (a.min(p), b.max(p)),
                    None => (p, p),
                });
            }
        }
        for (id, mass) in &self.built.mass {
            if document.looks.get(id).is_some_and(|l| l.hidden) || !counts(*id) {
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
    /// nothing is selected: what isolation leaves out does not count.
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
        out.or_else(|| self.bounds_where(|id| !self.left_out(id)))
            .or_else(|| self.bounds())
    }

    /// The distance along a ray from the camera to the nearest face shown,
    /// with its body and index.
    /// The sketch of step `id`, lying where its face is now.
    pub fn sketch_of(&self, id: StepId) -> Option<shapeit_sketch::Sketch> {
        let shapeit_document::Operation::Sketch { sketch } = &self.document().step(id)?.operation
        else {
            return None;
        };
        let mut sketch = sketch.clone();
        if let Some(plane) = self.built.planes.get(&id) {
            sketch.plane = plane.clone();
        }
        Some(sketch)
    }

    pub fn hit(&self, origin: DVec3, direction: DVec3) -> Option<(f64, StepId, usize)> {
        let document = self.editor.document();
        let mut best: Option<(f64, StepId, usize)> = None;
        for (id, mesh) in &self.built.meshes {
            if document.looks.get(id).is_some_and(|l| l.hidden) || self.left_out(*id) {
                continue;
            }
            for t in mesh.along_ray(origin.to_array(), direction.to_array()) {
                let t = t as usize;
                let corner = |k: usize| {
                    let p = mesh.positions[mesh.indices[t * 3 + k] as usize];
                    DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
                };
                if let Some(distance) = hit(origin, direction, [corner(0), corner(1), corner(2)])
                    && best.is_none_or(|(d, _, _)| distance < d)
                    && !self.cut_away(origin + direction * distance)
                    && let Some(face) = mesh.face_of(t as u32)
                {
                    best = Some((distance, *id, face));
                }
            }
        }
        best
    }
}

impl Workspace {
    /// Whether the body is not shown because others are singled out.
    pub fn left_out(&self, body: StepId) -> bool {
        self.isolation
            .as_ref()
            .is_some_and(|i| !i.keep.contains(&body))
    }

    /// Whether the point lies on the side the cutting plane leaves out.
    pub fn cut_away(&self, point: DVec3) -> bool {
        self.section.is_some_and(|c| c.hides(point))
    }
}

/// Möller–Trumbore: the distance along the ray to the triangle, either side.
pub(crate) fn hit(origin: DVec3, direction: DVec3, [a, b, c]: [DVec3; 3]) -> Option<f64> {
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

impl Workspace {
    /// The sizes of a part of a body (`None` for a whole body, a part that
    /// is gone, or one that could not be measured); measured once per
    /// rebuild.
    pub fn measure(&self, body: StepId, part: Part) -> Option<Measured> {
        let key = (body, part);
        let mut sizes = self.current_sizes();
        if let Some(found) = sizes.done.get(&key) {
            return found.clone();
        }
        let running = match sizes.running.remove(&key) {
            Some(running) => running,
            None => self.start_measuring(body, part)?,
        };
        let found = running.recv().ok().flatten();
        sizes.done.insert(key, found.clone());
        found
    }

    /// The same without holding up the frame, for what is only under the
    /// pointer: `None` while the sizes are still being worked out, which
    /// [`Workspace::measuring`] tells apart from there being none.
    pub fn measure_soon(&self, body: StepId, part: Part) -> Option<Measured> {
        let key = (body, part);
        let mut sizes = self.current_sizes();
        let SizeCache { done, running, .. } = &mut *sizes;
        running.retain(|&key, receiver| match receiver.try_recv() {
            Ok(found) => {
                done.insert(key, found);
                false
            }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        });
        if let Some(found) = done.get(&key) {
            return found.clone();
        }
        // A pointer swept over a body must not start a thread for every
        // face it crosses.
        if !running.contains_key(&key) && running.len() < MOST_MEASURING {
            running.insert(key, self.start_measuring(body, part)?);
        }
        let found = running.get(&key)?.recv_timeout(SOON).ok()?;
        running.remove(&key);
        done.insert(key, found.clone());
        found
    }

    /// Whether the sizes of this part are still to come.
    pub fn measuring(&self, body: StepId, part: Part) -> bool {
        !self.current_sizes().done.contains_key(&(body, part)) && part != Part::Body
    }

    fn current_sizes(&self) -> std::cell::RefMut<'_, SizeCache> {
        let mut sizes = self.sizes.borrow_mut();
        if sizes.content != self.content {
            *sizes = SizeCache {
                content: self.content,
                ..SizeCache::default()
            };
        }
        sizes
    }

    /// Measures a part on a thread of its own.
    fn start_measuring(
        &self,
        body: StepId,
        part: Part,
    ) -> Option<std::sync::mpsc::Receiver<Option<Measured>>> {
        let element = match part {
            Part::Face(k) => Element::Face(k),
            Part::Edge(k) => Element::Edge(k),
            Part::Vertex(k) => Element::Vertex(k),
            Part::Body => return None,
        };
        let shown = self.built.meshes.get(&body).cloned();
        let body = self.built.bodies.get(&body).cloned()?;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let found = isolate::run(MEASURE_LIMIT, &Cancel::new(), move || match &shown {
                Some(mesh) => body.measure_on(element, mesh),
                None => body.measure(element),
            });
            // Nobody waits once the model has changed.
            let _ = sender.send(found.ok());
        });
        Some(receiver)
    }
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

#[cfg(test)]
mod take_up_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn with_a_box() -> Built {
        let mut document = Document::new();
        let c = shapeit_document::commands::command(
            &document,
            "model.box",
            &serde_json::json!({ "size": [10, 10, 10] }),
        )
        .unwrap();
        shapeit_document::commands::apply(&mut document, c);
        build(
            &mut Model::new(),
            &mut Looks::default(),
            &document,
            &Cancel::new(),
        )
    }

    #[test]
    fn a_change_to_one_body_makes_only_its_mesh_anew() {
        let mut document = Document::new();
        let run = |d: &mut Document, name: &str, args: serde_json::Value| {
            let c = shapeit_document::commands::command(d, name, &args).unwrap();
            shapeit_document::commands::apply(d, c)
        };
        run(
            &mut document,
            "model.box",
            serde_json::json!({"size": [10, 10, 10]}),
        );
        run(
            &mut document,
            "model.cylinder",
            serde_json::json!({"radius": 3, "height": 8}),
        );
        let (mut model, mut looks, cancel) = (Model::new(), Looks::default(), Cancel::new());
        let first = build(&mut model, &mut looks, &document, &cancel);
        assert_eq!(looks.now.len(), 2);
        let was: Vec<_> = looks.now.keys().copied().collect();

        let before = document.clone();
        run(
            &mut document,
            "model.move",
            serde_json::json!({"bodies": ["b2"], "offset": [20, 0, 0]}),
        );
        let moved = build(&mut model, &mut looks, &document, &cancel);
        // The box is the one it was; the cylinder is new.
        assert_eq!(looks.now.keys().filter(|k| was.contains(k)).count(), 1);
        for (id, mesh) in &moved.meshes {
            assert_eq!(mesh.positions == first.meshes[id].positions, id.0 == 1);
        }
        // Going back finds both as they were.
        build(&mut model, &mut looks, &before, &cancel);
        assert!(looks.now.keys().all(|k| was.contains(k)));
    }

    #[test]
    fn a_rebuild_cut_short_does_not_empty_the_view() {
        let old = with_a_box();
        assert_eq!(old.meshes.len(), 1);
        let short = || Built {
            cancelled: true,
            ..Built::default()
        };
        // A newer one is coming: the view stays as it is.
        assert!(take_up(&old, short(), true).is_none());
        // Stopped by hand: the body it did not draw stays.
        let kept = take_up(&old, short(), false).unwrap();
        assert_eq!(kept.meshes.len(), 1);
        assert!(kept.cancelled);
        // A whole one without bodies means there are none.
        let empty = take_up(&old, Built::default(), false).unwrap();
        assert!(empty.meshes.is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod rebuild_tests {
    use shapeit_document::model::Operation;

    /// Every edit cancels the rebuild before it: what was found and meshed
    /// must outlive that, or a big model is searched again each time.
    #[test]
    fn a_cancelled_rebuild_keeps_what_was_found() {
        let mut document = shapeit_document::model::Document::default();
        let mut model = shapeit_document::regen::Model::new();
        let mut looks = super::Looks::default();
        for (name, args) in [
            (
                "model.cylinder",
                serde_json::json!({ "radius": 4, "height": 20 }),
            ),
            (
                "model.thread",
                serde_json::json!({ "body": "b1", "face": [4, 0, 10], "diameter": 8, "pitch": 1.25 }),
            ),
        ] {
            let operation = shapeit_document::commands::operation(&document, name, &args).unwrap();
            document.push(operation);
        }
        assert!(matches!(
            document.steps.last().map(|s| &s.operation),
            Some(Operation::Thread { .. })
        ));

        super::build(&mut model, &mut looks, &document, &super::Cancel::new());
        let found = looks.threads.lock().unwrap().len();
        assert!(found > 0 && !looks.now.is_empty());

        let cancelled = super::Cancel::new();
        cancelled.cancel();
        for _ in 0..2 {
            super::build(&mut model, &mut looks, &document, &cancelled);
        }
        assert_eq!(looks.threads.lock().unwrap().len(), found);
        assert!(!looks.now.is_empty() || !looks.before.is_empty());
    }
}
