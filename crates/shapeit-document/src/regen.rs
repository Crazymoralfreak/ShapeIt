//! Rebuilding the model from the steps. Every kernel call is isolated
//! (Д-33): a step that fails is marked with its error and the model keeps
//! the state before it; later steps still run.
//!
//! A step is built again only when it has changed, or what it reads has: the
//! bodies are kept by version, and each step remembers which versions it
//! read and which it made. A change to one body leaves the others alone,
//! and going back finds what was built before.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use shapeit_core::building::{self, Gap, Meeting};
use shapeit_core::{Body, Cancel, CoreError, ErrorKind, isolate};

use crate::model::{Document, Operation, Step, StepId};
use shapeit_sketch::{PlaneSource, SketchPlane};

/// Bodies of the model, by the step that made them.
pub type Bodies = BTreeMap<StepId, Body>;

mod ahead;
mod deps;
mod links;
mod store;

pub use deps::history_of;
pub(crate) use deps::refs;
use deps::{Out, State};

/// How many of the last steps stay quick to change, unless told otherwise.
pub const KEPT_STEPS: usize = 20;

/// How many builds of one step, and ends of the history, are remembered:
/// what an undo goes back to.
const REMEMBERED: usize = 4;

/// A number no version of a body has had yet, in this model or another.
fn new_version() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// What one step did.
#[derive(Clone, Debug)]
pub struct StepState {
    pub step: StepId,
    /// `None`: done or suppressed.
    pub error: Option<CoreError>,
    /// How long the step took when it was last built.
    pub time: Duration,
}

/// One step built: from what, and what came of it.
struct Built {
    step: Step,
    /// The walls a wall step met: they shape it, though they are other
    /// steps.
    meetings: [Option<Meeting>; 2],
    /// The other steps it was built from.
    refs: Vec<Step>,
    /// The bodies it read, by their versions.
    read: Vec<(StepId, u64)>,
    /// The plane of a sketch that followed its face.
    plane: Option<SketchPlane>,
    /// The bodies it made or changed, with their new versions; none: taken
    /// away.
    out: Vec<(StepId, Option<Out>)>,
    error: Option<CoreError>,
    time: Duration,
}

/// A body as one step left it.
struct Value {
    body: Body,
    link: Option<links::Link>,
}

fn take(state: &mut State, built: &Built) {
    for &(id, out) in &built.out {
        match out {
            Some(out) => state.insert(id, out),
            None => state.remove(&id),
        };
    }
}

fn set_plane(document: &mut Document, step: StepId, plane: &SketchPlane) {
    let Some(found) = document.steps.iter_mut().find(|s| s.id == step) else {
        return;
    };
    match &mut found.operation {
        Operation::Sketch { sketch } => sketch.plane = plane.clone(),
        Operation::Plane { plane: datum } => *datum = plane.clone(),
        _ => {}
    }
}

/// Where the plane of a sketch on a face lies now that the steps before it
/// have been built: `None` when it has not moved, or its face cannot be
/// told. The face is the one with the same direction that still lies in
/// the plane, else the one with the same number, else the nearest.
/// A sketch on a construction plane goes where that plane has gone.
fn follow(plane: &SketchPlane, bodies: &Bodies, document: &Document) -> Option<SketchPlane> {
    if let PlaneSource::Datum { datum } = &plane.source {
        let now = crate::datums::plane(document, datum).ok()?;
        let moved = SketchPlane {
            source: plane.source.clone(),
            ..now
        };
        return (moved != *plane).then_some(moved);
    }
    let PlaneSource::Face {
        face,
        offset: above,
    } = &plane.source
    else {
        return None;
    };
    let (body, number) = face.split_once(".f")?;
    let body = StepId(body.trim_start_matches('b').parse().ok()?);
    let number: usize = number.parse().ok()?;
    let mesh = bodies
        .get(&body)?
        .mesh(shapeit_core::mesh::DISPLAY_TOLERANCE);
    let normal = plane.normal();
    let offset = |k: usize| {
        let face = mesh.face_info(k);
        let same = (0..3).map(|i| face.normal[i] * normal[i]).sum::<f64>() > 0.999;
        (face.flat && same).then(|| {
            (0..3)
                .map(|i| (face.centre[i] - plane.origin[i]) * normal[i])
                .sum::<f64>()
                + above
        })
    };
    let found: Vec<(usize, f64)> = mesh
        .face_roots()
        .filter_map(|k| Some((k, offset(k)?)))
        .collect();
    if found.iter().any(|(_, d)| d.abs() < 1e-3) {
        return None;
    }
    let by = found
        .iter()
        .find(|(k, _)| *k == number)
        .or_else(|| found.iter().min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())))?
        .1;
    let mut moved = plane.clone();
    for i in 0..3 {
        moved.origin[i] += normal[i] * by;
    }
    Some(moved)
}

/// The model of a document, rebuilt as its steps change.
#[derive(Default)]
pub struct Model {
    /// The steps of the document as last built, in order.
    chain: Vec<Arc<Built>>,
    /// The builds of each step still remembered, the latest first.
    memory: HashMap<StepId, Vec<Arc<Built>>>,
    /// The bodies held, by version. Far back in the history they are let
    /// go, which would else grow with a copy of a body for every step.
    values: HashMap<u64, Value>,
    /// The bodies after the last step built.
    state: State,
    /// The versions the last rebuilds ended with: held, so that going back
    /// is at once.
    past: VecDeque<Vec<u64>>,
    /// How many times a step was run through the kernel.
    runs: usize,
    /// Bodies that could not be built again, though they once were.
    lost: Vec<(StepId, CoreError)>,
    /// Where a rebuild says which step it is on.
    at: Arc<AtomicUsize>,
    /// 0: [`KEPT_STEPS`].
    keep: usize,
    /// The first step the last change had built again: the next change is
    /// likely to be near it.
    edited: Option<StepId>,
    /// The last rebuild was given up on: `state` holds only the bodies it
    /// got to.
    cut_short: bool,
    /// A test's way of giving a rebuild up at a step.
    #[cfg(test)]
    pub(crate) stop_at: Option<usize>,
}

/// What a rebuild goes by besides the model.
struct Pass<'a> {
    /// The document as it is built: sketches on faces that have moved go
    /// with them.
    followed: Document,
    /// The step that made each version met so far, by its place.
    made_at: HashMap<u64, usize>,
    limit: Duration,
    cancel: &'a Cancel,
    /// Steps built before their turn, by place.
    ahead: HashMap<usize, ahead::Made>,
    /// The places whose result was taken from there.
    taken: HashSet<usize>,
    /// The place of the step being built.
    place: usize,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    /// Has a rebuild write the index of the step it is on into `at`.
    pub fn watch(&mut self, at: Arc<AtomicUsize>) {
        self.at = at;
    }

    /// Builds what of `document` is not built yet. Each operation has
    /// `limit` and stops on `cancel`; on cancel the rest is left undone and
    /// built next time.
    pub fn rebuild(&mut self, document: &Document, limit: Duration, cancel: &Cancel) {
        let built = document
            .built_until()
            .unwrap_or(document.steps.len())
            .min(document.steps.len());
        self.remember_end();
        let mut unchanged = !self.chain.is_empty();
        self.chain.clear();
        self.lost.clear();
        let mut pass = Pass {
            followed: document.clone(),
            made_at: HashMap::new(),
            limit,
            cancel,
            ahead: ahead::run(self, document, built, limit, cancel, &self.at),
            taken: HashSet::new(),
            place: 0,
        };
        let mut state = State::new();
        let mut cut_short = false;
        for (index, step) in document.steps[..built].iter().enumerate() {
            #[cfg(test)]
            if self.stop_at == Some(index) {
                cancel.cancel();
            }
            if cancel.is_cancelled() {
                cut_short = true;
                break;
            }
            self.at.store(index, Ordering::Relaxed);
            let meetings = crate::bim::meetings(document, step.id);
            let refs = deps::refs(&pass.followed, step);
            let read: Vec<(StepId, u64)> = deps::reads(step, &state)
                .into_iter()
                .filter_map(|id| Some((id, state.get(&id)?.version)))
                .collect();
            let known = self.memory.get(&step.id).and_then(|known| {
                known
                    .iter()
                    .find(|b| {
                        b.step == *step
                            && b.meetings == meetings
                            && b.refs == refs
                            && b.read == read
                    })
                    .cloned()
            });
            let was_known = known.is_some();
            let made = match known {
                Some(made) => made,
                None => {
                    if std::mem::take(&mut unchanged) {
                        self.edited = Some(step.id);
                    }
                    let asked = Built {
                        step: step.clone(),
                        meetings,
                        refs,
                        read,
                        plane: None,
                        out: Vec::new(),
                        error: None,
                        time: Duration::ZERO,
                    };
                    pass.place = index;
                    match self.build(&mut pass, asked, &state) {
                        Some(made) => Arc::new(made),
                        None => {
                            cut_short = true;
                            break;
                        }
                    }
                }
            };
            if let Some(plane) = &made.plane {
                set_plane(&mut pass.followed, step.id, plane);
            }
            take(&mut state, &made);
            for &(_, out) in &made.out {
                if let Some(out) = out {
                    pass.made_at.insert(out.version, index);
                }
            }
            self.chain.push(Arc::clone(&made));
            let known = self.memory.entry(step.id).or_default();
            if was_known {
                known.retain(|b| !Arc::ptr_eq(b, &made));
            }
            known.insert(0, made);
            known.truncate(REMEMBERED);
            if index % 16 == 15 {
                self.trim(&state);
            }
        }
        // The bodies as they stand now must all be here.
        let wanted: Vec<(StepId, u64)> = state.iter().map(|(id, o)| (*id, o.version)).collect();
        for (id, version) in wanted {
            match self.materialize(&mut pass, version) {
                Err(e) if e.kind != ErrorKind::Cancelled => self.lost.push((id, e)),
                _ => {}
            }
        }
        self.state = state;
        self.cut_short = cut_short || cancel.is_cancelled();
        // What a rebuild given up on did not get to is not gone: letting it
        // go here would have the next one build the history over again.
        if !self.cut_short {
            let state = self.state.clone();
            self.trim(&state);
        }
    }

    fn remember_end(&mut self) {
        let end: Vec<u64> = self.state.values().map(|o| o.version).collect();
        // Half a model is not an end to come back to, and must not push the
        // whole ones out.
        if !self.cut_short && !end.is_empty() && self.past.front() != Some(&end) {
            self.past.push_front(end);
            self.past.truncate(REMEMBERED);
        }
    }

    /// The bodies and links a step reads, as they are held.
    fn inputs(&self, read: &[(StepId, u64)]) -> (Bodies, links::Links) {
        let (mut bodies, mut links) = (Bodies::new(), links::Links::new());
        for (id, version) in read {
            if let Some(value) = self.values.get(version) {
                bodies.insert(*id, value.body.clone());
                if let Some(link) = &value.link {
                    links.insert(*id, link.clone());
                }
            }
        }
        (bodies, links)
    }

    /// Runs `step` on the bodies it reads.
    fn run(
        &mut self,
        pass: &Pass<'_>,
        step: &Step,
        read: &[(StepId, u64)],
    ) -> Result<(Bodies, links::Links), CoreError> {
        let (before, mut links) = self.inputs(read);
        self.runs += 1;
        let mut after = apply(&pass.followed, step, &before, pass.limit, pass.cancel)?;
        links::follow(&mut links, step, &before, &mut after);
        Ok((after, links))
    }

    /// Builds a step not met before; none when cancelled.
    fn build(&mut self, pass: &mut Pass<'_>, mut built: Built, state: &State) -> Option<Built> {
        for &(_, version) in &built.read {
            match self.materialize(pass, version) {
                Ok(()) => {}
                Err(e) if e.kind == ErrorKind::Cancelled => return None,
                Err(e) => {
                    built.error = Some(e);
                    return Some(built);
                }
            }
        }
        // What it took to bring back the bodies it reads is not its time.
        let started = Instant::now();
        let step = built.step.clone();
        built.plane = match &step.operation {
            Operation::Sketch { sketch } if !step.suppressed => {
                follow(&sketch.plane, &self.inputs(&built.read).0, &pass.followed)
            }
            Operation::Plane { plane } if !step.suppressed => {
                follow(plane, &self.inputs(&built.read).0, &pass.followed)
            }
            _ => None,
        };
        if let Some(plane) = &built.plane {
            set_plane(&mut pass.followed, step.id, plane);
        }
        if step.suppressed {
        } else if let Some(why) = &step.binding_error {
            built.error = Some(CoreError::new(ErrorKind::InvalidInput, why.clone()));
        } else {
            let early = self.early(pass, &step, &built.read);
            let spent = early.as_ref().map(|(_, time)| *time);
            let result = match early {
                Some((result, _)) => result,
                None => self.run(pass, &step, &built.read),
            };
            built.time = spent.unwrap_or_default();
            match result {
                Ok((after, links)) => {
                    let mut writes = deps::writes(&step, state);
                    // Whatever is new was made by this step too.
                    let new: Vec<StepId> = after
                        .keys()
                        .filter(|id| !state.contains_key(id) && !writes.contains(id))
                        .copied()
                        .collect();
                    writes.extend(new);
                    for id in writes {
                        match after.get(&id) {
                            Some(body) => {
                                let link = links.get(&id).cloned();
                                let out = Out {
                                    version: new_version(),
                                    source: link.as_ref().map(|l| l.source),
                                };
                                let body = body.clone();
                                self.values.insert(out.version, Value { body, link });
                                built.out.push((id, Some(out)));
                            }
                            None if state.contains_key(&id) => built.out.push((id, None)),
                            None => {}
                        }
                    }
                }
                Err(e) if e.kind == ErrorKind::Cancelled => return None,
                Err(e) => built.error = Some(e),
            }
        }
        built.time += started.elapsed();
        Some(built)
    }

    /// The result of `step` built before its turn, when it was built from
    /// these very bodies.
    #[allow(clippy::type_complexity)]
    fn early(
        &mut self,
        pass: &mut Pass<'_>,
        step: &Step,
        read: &[(StepId, u64)],
    ) -> Option<(Result<(Bodies, links::Links), CoreError>, Duration)> {
        let made = pass.ahead.remove(&pass.place)?;
        let same = made.read.len() == read.len()
            && made.refs == deps::refs(&pass.followed, step)
            && made.read.iter().zip(read).all(|(had, &(id, version))| {
                had.0 == id
                    && match had.1 {
                        ahead::From::Held(held) => held == version,
                        ahead::From::Step(at) => {
                            pass.taken.contains(&at) && pass.made_at.get(&version) == Some(&at)
                        }
                    }
            });
        same.then(|| {
            pass.taken.insert(pass.place);
            self.runs += 1;
            (made.result, made.time)
        })
    }

    /// Puts the body of `version` back in memory, building again what led
    /// to it.
    fn materialize(&mut self, pass: &mut Pass<'_>, version: u64) -> Result<(), CoreError> {
        let gone = || CoreError::new(ErrorKind::MissingBody, "a body could not be built again");
        let mut wanted = vec![version];
        while let Some(&next) = wanted.last() {
            if self.values.contains_key(&next) {
                wanted.pop();
                continue;
            }
            if pass.cancel.is_cancelled() {
                return Err(CoreError::new(ErrorKind::Cancelled, "cancelled"));
            }
            let built = pass
                .made_at
                .get(&next)
                .and_then(|&at| self.chain.get(at))
                .cloned()
                .ok_or_else(gone)?;
            let before = wanted.len();
            wanted.extend(
                built
                    .read
                    .iter()
                    .map(|r| r.1)
                    .filter(|v| !self.values.contains_key(v)),
            );
            if wanted.len() > before {
                continue;
            }
            let (after, links) = self.run(pass, &built.step, &built.read)?;
            for &(id, out) in &built.out {
                if let (Some(out), Some(body)) = (out, after.get(&id)) {
                    let value = Value {
                        body: body.clone(),
                        link: links.get(&id).cloned(),
                    };
                    self.values.insert(out.version, value);
                }
            }
            if !self.values.contains_key(&next) {
                return Err(gone());
            }
        }
        Ok(())
    }

    /// Sets how many of the last steps stay quick to change.
    pub fn set_keep(&mut self, steps: usize) {
        self.keep = steps;
    }

    pub fn keep(&self) -> usize {
        if self.keep == 0 {
            KEPT_STEPS
        } else {
            self.keep
        }
    }

    /// Lets go of bodies but those there are now, those of the last ends
    /// and of the last steps, those round the last change, and one of every
    /// so many changes of a body, so that an old step is not built from the
    /// very start.
    fn trim(&mut self, state: &State) {
        let keep = self.keep();
        let mut held: HashSet<u64> = state.values().map(|o| o.version).collect();
        held.extend(self.past.iter().flatten());
        let recent = self.chain.len().saturating_sub(keep);
        let edited = (self.edited)
            .and_then(|id| self.chain.iter().position(|b| b.step.id == id))
            .unwrap_or(recent);
        let near = self.chain.iter().skip(edited.saturating_sub(keep / 4));
        for built in near.take(keep).chain(self.chain.iter().skip(recent)) {
            held.extend(built.read.iter().map(|r| r.1));
            held.extend(built.out.iter().filter_map(|o| o.1.map(|o| o.version)));
        }
        let mut changes: HashMap<StepId, usize> = HashMap::new();
        for built in &self.chain {
            for &(id, out) in &built.out {
                if let Some(out) = out {
                    let count = changes.entry(id).or_default();
                    *count += 1;
                    if count.is_multiple_of(keep) {
                        held.insert(out.version);
                    }
                }
            }
        }
        self.values.retain(|version, _| held.contains(version));
    }

    /// Rebuilds with the default limit and no cancel.
    pub fn rebuild_all(&mut self, document: &Document) {
        self.rebuild(document, isolate::DEFAULT_LIMIT, &Cancel::new());
    }

    /// How many steps have been run through the kernel since the model was
    /// made: what a change cost.
    pub fn runs(&self) -> usize {
        self.runs
    }

    /// The linked copies and the body each repeats.
    pub fn links(&self) -> BTreeMap<StepId, StepId> {
        self.state
            .iter()
            .filter_map(|(id, out)| Some((*id, out.source?)))
            .collect()
    }

    /// Where the sketches that followed their faces lie now.
    pub fn planes(&self) -> BTreeMap<StepId, SketchPlane> {
        self.chain
            .iter()
            .filter_map(|b| Some((b.step.id, b.plane.clone()?)))
            .collect()
    }

    /// Which version of itself each body is: one that has the number it
    /// had is the body it was.
    pub fn versions(&self) -> BTreeMap<StepId, u64> {
        self.state
            .iter()
            .map(|(id, out)| (*id, out.version))
            .collect()
    }

    /// The bodies after the last step.
    pub fn bodies(&self) -> Bodies {
        self.state
            .iter()
            .filter_map(|(id, out)| Some((*id, self.values.get(&out.version)?.body.clone())))
            .collect()
    }

    pub fn states(&self) -> Vec<StepState> {
        self.chain
            .iter()
            .map(|b| StepState {
                step: b.step.id,
                error: b.error.clone(),
                time: b.time,
            })
            .collect()
    }

    /// Steps that failed.
    pub fn errors(&self) -> Vec<(StepId, CoreError)> {
        self.chain
            .iter()
            .filter_map(|b| b.error.clone().map(|e| (b.step.id, e)))
            .chain(self.lost.iter().cloned())
            .collect()
    }
}

fn missing(body: StepId) -> CoreError {
    CoreError::new(
        ErrorKind::MissingBody,
        format!("body b{} does not exist at this step", body.0),
    )
}

/// `body` combined with each of `tools`. What comes out does not depend on
/// their order, but the kernel may fail in one order and not in another. When
/// it does in the order picked, they are taken in the order they were made,
/// and then in that order backwards.
fn in_any_order(
    body: Body,
    mut tools: Vec<(StepId, Body)>,
    operation: shapeit_core::Boolean,
    limit: Duration,
    cancel: &Cancel,
) -> Result<Body, CoreError> {
    // A shaft with lobes on it is made directly: the kernel's unions lose
    // its exact surfaces after a few of them.
    if operation == shapeit_core::Boolean::Union {
        let shaft = body.clone();
        let collars: Vec<Body> = tools.iter().map(|(_, tool)| tool.clone()).collect();
        let made = isolate::run(limit, cancel, move || {
            Ok(shaft.with_collars(&collars).and_then(Result::ok))
        })?;
        if let Some(made) = made {
            return Ok(made);
        }
    }
    let chain = |tools: &[(StepId, Body)]| {
        let mut out = body.clone();
        for (_, tool) in tools {
            let (current, next) = (out, tool.clone());
            out = isolate::run(limit, cancel, move || current.boolean(operation, &next))?;
        }
        Ok(out)
    };
    let kernel = |e: &CoreError| {
        matches!(
            e.kind,
            ErrorKind::Unsupported | ErrorKind::InvalidResult | ErrorKind::Crashed
        )
    };
    let first = match chain(&tools) {
        Err(e) if kernel(&e) && tools.len() > 1 => e,
        done => return done,
    };
    tools.sort_by_key(|(made, _)| *made);
    for _ in 0..2 {
        match chain(&tools) {
            Err(e) if kernel(&e) => tools.reverse(),
            done => return done,
        }
    }
    Err(first)
}

fn apply(
    document: &Document,
    step: &Step,
    before: &Bodies,
    limit: Duration,
    cancel: &Cancel,
) -> Result<Bodies, CoreError> {
    let mut after = before.clone();
    match &step.operation {
        Operation::Primitive { primitive, at } => {
            let (primitive, at) = (primitive.clone(), *at);
            let body = isolate::run(limit, cancel, move || primitive.build(at))?;
            after.insert(step.id, body);
        }
        Operation::Part { part, params, at } => {
            let generator = shapeit_library::generator(part).ok_or_else(|| {
                CoreError::new(
                    ErrorKind::InvalidInput,
                    format!("there is no part {part} in this version"),
                )
            })?;
            let (params, at) = (params.clone(), *at);
            let body = isolate::run(limit, cancel, move || generator.build(&params, at))?;
            after.insert(step.id, body);
        }
        Operation::Script {
            code, params, api, ..
        } => {
            let (code, params, api) = (code.clone(), params.clone(), *api);
            let body = isolate::run(limit, cancel, move || {
                crate::scripts::build(&code, &params, api, limit)
            })?;
            after.insert(step.id, body);
        }
        Operation::Blank {
            source, params, at, ..
        } => {
            let (source, params, at) = (source.clone(), params.clone(), *at);
            let body = isolate::run(limit, cancel, move || {
                crate::blanks::build(&source, &params, at)
            })?;
            after.insert(step.id, body);
        }
        Operation::Enclosure { board, params, lid } => {
            let (board, params, lid) = (board.clone(), params.clone(), *lid);
            let body = isolate::run(limit, cancel, move || {
                if lid {
                    shapeit_library::enclosure::lid(&board, &params)
                } else {
                    shapeit_library::enclosure::base(&board, &params)
                }
            })?;
            after.insert(step.id, body);
        }
        Operation::SheetBase { .. } => {
            let sheet = crate::sheet::checked(document, step.id, step.id)?;
            let body = isolate::run(limit, cancel, move || sheet.body())?;
            after.insert(step.id, body);
        }
        Operation::Flange { body, .. }
        | Operation::Fold { body, .. }
        | Operation::SheetCut { body, .. } => {
            if !before.contains_key(body) {
                return Err(missing(*body));
            }
            let sheet = crate::sheet::checked(document, *body, step.id)?;
            let built = isolate::run(limit, cancel, move || sheet.body())?;
            after.insert(*body, built);
        }
        Operation::Process { body, process } => {
            let solid = before.get(body).cloned().ok_or_else(|| missing(*body))?;
            let process = process.clone();
            let made = isolate::run(limit, cancel, move || process.apply(&solid))?;
            after.insert(*body, made);
        }
        Operation::Fixed { data } => {
            after.insert(step.id, crate::fix::thaw(data)?);
        }
        Operation::Import { data, .. } => {
            let data = data.clone();
            let body = isolate::run(limit, cancel, move || data.build())?;
            after.insert(step.id, body);
        }
        Operation::Frame {
            sketch,
            section,
            rotation,
        } => {
            let Some(Operation::SpaceSketch { sketch: drawn }) =
                document.step(*sketch).map(|s| &s.operation)
            else {
                return Err(CoreError::new(
                    ErrorKind::InvalidInput,
                    format!("the sketch s{} of the frame is gone", sketch.0),
                ));
            };
            let lines = crate::parts::lines_of(drawn);
            let (section, rotation) = (section.clone(), *rotation);
            let body = isolate::run(limit, cancel, move || {
                shapeit_library::frames::frame(&lines, &section, rotation).map(|f| f.body)
            })?;
            after.insert(step.id, body);
        }
        Operation::Wall {
            from,
            to,
            height,
            thickness,
        } => {
            let (from, to, height, thickness) = (*from, *to, *height, *thickness);
            let ends = crate::bim::meetings(document, step.id);
            let body = isolate::run(limit, cancel, move || {
                building::joined_wall(from, to, height, thickness, ends)
            })?;
            after.insert(step.id, body);
        }
        Operation::Opening {
            wall,
            door,
            offset,
            width,
            height,
            sill,
        } => {
            let solid = before.get(wall).cloned().ok_or_else(|| missing(*wall))?;
            let line = crate::bim::wall_line(document, *wall).ok_or_else(|| missing(*wall))?;
            let gap = Gap {
                offset: *offset,
                width: *width,
                height: *height,
                sill: *sill,
            };
            let door = *door;
            let (cut, leaf) = isolate::run(limit, cancel, move || {
                crate::bim::open(solid, line, door, gap)
            })?;
            after.insert(*wall, cut);
            after.insert(step.id, leaf);
        }
        Operation::Slab { points, thickness } => {
            let (points, thickness) = (points.clone(), *thickness);
            let body = isolate::run(limit, cancel, move || building::slab(&points, thickness))?;
            after.insert(step.id, body);
        }
        Operation::Roof {
            from,
            to,
            pitch,
            overhang,
        } => {
            let (from, to, pitch, overhang) = (*from, *to, *pitch, *overhang);
            let body = isolate::run(limit, cancel, move || {
                building::roof(from, to, pitch, overhang)
            })?;
            after.insert(step.id, body);
        }
        Operation::Stair {
            from,
            to,
            width,
            riser,
        } => {
            let (from, to, width, riser) = (*from, *to, *width, *riser);
            let body = isolate::run(limit, cancel, move || {
                building::stair(from, to, width, riser)
            })?;
            after.insert(step.id, body);
        }
        Operation::Subd { cage } => {
            let cage = cage.clone();
            let body = isolate::run(limit, cancel, move || crate::subd::build(&cage))?;
            after.insert(step.id, body);
        }
        Operation::Mate { bodies, mates } => {
            crate::assembly::apply_mate(bodies, mates, before, &mut after)?;
        }
        Operation::Route {
            points,
            diameter,
            wall,
            bend,
        } => {
            let (points, diameter, wall, bend) = (points.clone(), *diameter, *wall, *bend);
            let body = isolate::run(limit, cancel, move || {
                Body::route(&points, diameter, wall, bend)
            })?;
            after.insert(step.id, body);
        }
        Operation::Boolean {
            operation,
            target,
            tools,
            keep_tools,
        } => {
            let start = before
                .get(target)
                .cloned()
                .ok_or_else(|| missing(*target))?;
            let mut others = Vec::with_capacity(tools.len());
            for tool in tools {
                if tool == target {
                    return Err(CoreError::new(
                        ErrorKind::InvalidInput,
                        "a body cannot be its own tool",
                    ));
                }
                let body = before.get(tool).cloned().ok_or_else(|| missing(*tool))?;
                others.push((*tool, body));
            }
            let body = in_any_order(start, others, *operation, limit, cancel)?;
            if !keep_tools {
                for tool in tools {
                    after.remove(tool);
                }
            }
            after.insert(*target, body);
        }
        Operation::Move { bodies, offset } => {
            for id in bodies {
                let body = before.get(id).ok_or_else(|| missing(*id))?;
                let moved = body.translated(*offset);
                moved.check_extent()?;
                after.insert(*id, moved);
            }
        }
        Operation::Rotate {
            bodies,
            about,
            axis,
            degrees,
        } => {
            for id in bodies {
                let body = before.get(id).ok_or_else(|| missing(*id))?;
                shapeit_core::body::check_position(*about)?;
                let turned = body.rotated(*about, *axis, *degrees)?;
                turned.check_extent()?;
                after.insert(*id, turned);
            }
        }
        Operation::Scale {
            bodies,
            about,
            factor,
            axes,
        } => {
            for id in bodies {
                let body = before.get(id).ok_or_else(|| missing(*id))?;
                after.insert(*id, body.scaled_along(*about, *factor, *axes)?);
            }
        }
        Operation::Copy { body, offset, .. } => {
            let copy = before
                .get(body)
                .ok_or_else(|| missing(*body))?
                .translated(*offset);
            copy.check_extent()?;
            after.insert(step.id, copy);
        }
        Operation::Split {
            body,
            origin,
            normal,
        } => {
            let whole = before.get(body).cloned().ok_or_else(|| missing(*body))?;
            let (origin, normal) = (*origin, *normal);
            let (kept, cut) = isolate::run(limit, cancel, move || whole.split(origin, normal))?;
            after.insert(*body, kept);
            after.insert(step.id, cut);
        }
        Operation::Delete { bodies } => {
            for id in bodies {
                let datum = matches!(
                    document.step(*id).map(|s| &s.operation),
                    Some(Operation::Plane { .. } | Operation::Axis { .. })
                );
                if after.remove(id).is_none() && !datum {
                    return Err(missing(*id));
                }
            }
        }
        // A sketch is solved when it is changed; it makes no body.
        Operation::Sketch { .. }
        | Operation::SpaceSketch { .. }
        | Operation::Plane { .. }
        | Operation::Axis { .. }
        | Operation::Scan { .. } => {}
        Operation::Shell { .. }
        | Operation::PushPull { .. }
        | Operation::OffsetFaces { .. }
        | Operation::DeleteFaces { .. }
        | Operation::Thread { .. }
        | Operation::MoveHole { .. }
        | Operation::MoveElement { .. }
        | Operation::Draft { .. }
        | Operation::Hole { .. }
        | Operation::Mirror { .. }
        | Operation::Pattern { .. } => {
            crate::features::apply_body(
                document,
                step.id,
                &step.operation,
                before,
                &mut after,
                limit,
                cancel,
            )?;
        }
        Operation::Fillet { .. } => {
            crate::features::apply_fillet(&step.operation, before, &mut after, limit, cancel)?;
        }
        Operation::Extrude { .. }
        | Operation::Revolve { .. }
        | Operation::Sweep { .. }
        | Operation::Loft { .. } => {
            crate::features::apply(
                document,
                step.id,
                &step.operation,
                before,
                &mut after,
                limit,
                cancel,
            )?;
        }
    }
    Ok(after)
}
