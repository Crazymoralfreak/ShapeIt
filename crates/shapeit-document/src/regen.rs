//! Rebuilding the model from the steps. Every kernel call is isolated
//! (Д-33): a step that fails is marked with its error and the model keeps
//! the state before it; later steps still run.
//!
//! The rebuild starts at the first step that changed: the bodies after each
//! step are cached with the step they came from.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use shapeit_core::building::{self, Gap, Meeting};
use shapeit_core::{Body, Cancel, CoreError, ErrorKind, isolate};

use crate::model::{Document, Operation, Step, StepId};
use shapeit_sketch::{PlaneSource, SketchPlane};

/// Bodies of the model, by the step that made them.
pub type Bodies = BTreeMap<StepId, Body>;

mod links;
mod store;

/// How many of the last steps stay quick to change, unless told otherwise.
pub const KEPT_STEPS: usize = 20;

/// What one step did.
#[derive(Clone, Debug)]
pub struct StepState {
    pub step: StepId,
    /// `None`: done or suppressed.
    pub error: Option<CoreError>,
    /// How long the step took when it was last built.
    pub time: Duration,
}

struct Cached {
    /// The walls a wall step met: they shape it, though they are other
    /// steps.
    meetings: [Option<Meeting>; 2],
    /// The plane of a sketch that followed its face.
    plane: Option<SketchPlane>,
    step: Step,
    bodies: Bodies,
    /// The linked copies after this step.
    links: links::Links,
    /// Whether `bodies` is here: they are let go far back in the history,
    /// which would else grow with a copy of the model for every step.
    held: bool,
    error: Option<CoreError>,
    time: Duration,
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
    cache: Vec<Cached>,
    /// Where a rebuild says which step it is on.
    at: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// 0: [`KEPT_STEPS`].
    keep: usize,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    /// Has a rebuild write the index of the step it is on into `at`.
    pub fn watch(&mut self, at: std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        self.at = at;
    }

    /// Rebuilds `document` from its first changed step. Each operation has
    /// `limit` and stops on `cancel`; on cancel the rest is left undone and
    /// rebuilt next time.
    pub fn rebuild(&mut self, document: &Document, limit: Duration, cancel: &Cancel) {
        let built = document
            .built_until()
            .unwrap_or(document.steps.len())
            .min(document.steps.len());
        let steps = &document.steps[..built];
        let same = self
            .cache
            .iter()
            .zip(steps)
            .take_while(|(cached, step)| {
                cached.step == **step && cached.meetings == crate::bim::meetings(document, step.id)
            })
            .count();
        let mut same = same;
        // Building goes on from the last step whose bodies are here.
        while same > 0 && !self.cache[same - 1].held {
            same -= 1;
        }
        self.cache.truncate(same);
        // The document as it is built: sketches on faces that have moved
        // go with them.
        let mut followed = document.clone();
        for cached in &self.cache {
            if let Some(plane) = &cached.plane {
                set_plane(&mut followed, cached.step.id, plane);
            }
        }
        for (index, step) in steps.iter().enumerate().skip(same) {
            if cancel.is_cancelled() {
                return;
            }
            self.at.store(index, std::sync::atomic::Ordering::Relaxed);
            let before = self
                .cache
                .last()
                .map(|c| c.bodies.clone())
                .unwrap_or_default();
            let plane = match &step.operation {
                Operation::Sketch { sketch } if !step.suppressed => {
                    follow(&sketch.plane, &before, &followed)
                }
                Operation::Plane { plane } if !step.suppressed => follow(plane, &before, &followed),
                _ => None,
            };
            if let Some(plane) = &plane {
                set_plane(&mut followed, step.id, plane);
            }
            let started = Instant::now();
            let mut links = self
                .cache
                .last()
                .map(|c| c.links.clone())
                .unwrap_or_default();
            let (bodies, error) = if step.suppressed {
                (before, None)
            } else if let Some(why) = &step.binding_error {
                (
                    before,
                    Some(CoreError::new(ErrorKind::InvalidInput, why.clone())),
                )
            } else {
                match apply(&followed, step, &before, limit, cancel) {
                    Ok(mut after) => {
                        links::follow(&mut links, step, &before, &mut after);
                        (after, None)
                    }
                    Err(e) if e.kind == ErrorKind::Cancelled => return,
                    Err(e) => (before, Some(e)),
                }
            };
            self.cache.push(Cached {
                meetings: crate::bim::meetings(document, step.id),
                step: step.clone(),
                plane,
                bodies,
                links,
                held: true,
                error,
                time: started.elapsed(),
            });
            self.trim(index + 1);
        }
        self.trim(self.cache.len());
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

    /// Lets go of the bodies further back than the kept steps, but one of
    /// every so many, so that an old step is not built from the very start.
    fn trim(&mut self, done: usize) {
        let keep = self.keep();
        for (index, cached) in self.cache.iter_mut().enumerate() {
            if index + keep + 1 < done && (index + 1) % keep != 0 {
                cached.held = false;
                cached.bodies = Bodies::new();
            }
        }
    }

    /// Rebuilds with the default limit and no cancel.
    pub fn rebuild_all(&mut self, document: &Document) {
        self.rebuild(document, isolate::DEFAULT_LIMIT, &Cancel::new());
    }

    /// The linked copies and the body each repeats.
    pub fn links(&self) -> BTreeMap<StepId, StepId> {
        self.cache
            .last()
            .map(|c| c.links.iter().map(|(copy, l)| (*copy, l.source)).collect())
            .unwrap_or_default()
    }

    /// Where the sketches that followed their faces lie now.
    pub fn planes(&self) -> BTreeMap<StepId, SketchPlane> {
        self.cache
            .iter()
            .filter_map(|c| Some((c.step.id, c.plane.clone()?)))
            .collect()
    }

    /// The bodies after the last step.
    pub fn bodies(&self) -> Bodies {
        self.cache
            .last()
            .map(|c| c.bodies.clone())
            .unwrap_or_default()
    }

    pub fn states(&self) -> Vec<StepState> {
        self.cache
            .iter()
            .map(|c| StepState {
                step: c.step.id,
                error: c.error.clone(),
                time: c.time,
            })
            .collect()
    }

    /// Steps that failed.
    pub fn errors(&self) -> Vec<(StepId, CoreError)> {
        self.cache
            .iter()
            .filter_map(|c| c.error.clone().map(|e| (c.step.id, e)))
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
        } => {
            for id in bodies {
                let body = before.get(id).ok_or_else(|| missing(*id))?;
                after.insert(*id, body.scaled(*about, *factor)?);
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
