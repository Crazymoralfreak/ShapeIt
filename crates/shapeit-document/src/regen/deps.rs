//! What a step reads and writes. A step is built again only when it has
//! changed or something it reads has, so nothing it looks at may be missing
//! here: what it is not told of, it does not see.

use std::collections::{BTreeMap, BTreeSet};

use shapeit_core::Extent;
use shapeit_sketch::PlaneSource;

use crate::model::{Document, Operation, Step, StepId};

/// The version of a body after a step, and the body it is a linked copy of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Out {
    pub version: u64,
    pub source: Option<StepId>,
}

/// The bodies there are between two steps.
pub(super) type State = BTreeMap<StepId, Out>;

/// The body of a face named like `b12.f3`.
fn face_body(face: &str) -> Option<StepId> {
    let (body, _) = face.split_once(".f")?;
    Some(StepId(body.trim_start_matches('b').parse().ok()?))
}

/// The linked copies of `bodies`, and theirs in turn.
fn copies(state: &State, bodies: &mut BTreeSet<StepId>) {
    loop {
        let more: Vec<StepId> = state
            .iter()
            .filter(|(id, out)| {
                !bodies.contains(*id) && out.source.is_some_and(|s| bodies.contains(&s))
            })
            .map(|(id, _)| *id)
            .collect();
        if more.is_empty() {
            return;
        }
        bodies.extend(more);
    }
}

/// The bodies the step may change or take away, linked copies and all.
fn touched(step: &Step, state: &State) -> BTreeSet<StepId> {
    let (_, changed, removed) = crate::commands::effect(&step.operation, step.id);
    let mut out: BTreeSet<StepId> = changed.into_iter().chain(removed).collect();
    copies(state, &mut out);
    out
}

/// The bodies the step makes, changes or removes.
pub(super) fn writes(step: &Step, state: &State) -> Vec<StepId> {
    let (made, _, _) = crate::commands::effect(&step.operation, step.id);
    let mut out = touched(step, state);
    out.extend(made);
    out.into_iter().collect()
}

/// The bodies the step looks at, of those there are.
pub(super) fn reads(step: &Step, state: &State) -> Vec<StepId> {
    if step.suppressed {
        return Vec::new();
    }
    let mut out = touched(step, state);
    match &step.operation {
        Operation::Copy { body, .. } | Operation::Mirror { body, .. } => {
            out.insert(*body);
        }
        Operation::Boolean { tools, .. } => out.extend(tools),
        Operation::Mate { mates, .. } => out.extend(mates.iter().map(|m| m.to)),
        Operation::Extrude {
            combine,
            target,
            extent,
            ..
        } => {
            out.extend(target);
            // Through all of what is there: a cut only has its target to
            // get through, anything else reaches as far as the farthest.
            if matches!(extent, Extent::ThroughAll { .. })
                && crate::features::cut_target(&step.operation, *combine, *target).is_none()
            {
                out.extend(state.keys());
            }
        }
        Operation::Revolve { target, .. }
        | Operation::Sweep { target, .. }
        | Operation::Loft { target, .. } => out.extend(target),
        Operation::Sketch { sketch } => {
            if let PlaneSource::Face { face, .. } = &sketch.plane.source {
                out.extend(face_body(face));
            }
        }
        Operation::Plane { plane } => {
            if let PlaneSource::Face { face, .. } = &plane.source {
                out.extend(face_body(face));
            }
        }
        _ => {}
    }
    // A linked copy read is kept up with its original, and that with its
    // own.
    loop {
        let originals: Vec<StepId> = out
            .iter()
            .filter_map(|id| state.get(id)?.source)
            .filter(|source| !out.contains(source))
            .collect();
        if originals.is_empty() {
            break;
        }
        out.extend(originals);
    }
    out.retain(|id| state.contains_key(id));
    out.into_iter().collect()
}

/// The other steps the step is built from, as they stand in `document`.
pub(super) fn refs(document: &Document, step: &Step) -> Vec<Step> {
    if step.suppressed {
        return Vec::new();
    }
    let mut ids: Vec<StepId> = Vec::new();
    let datum = |source: &PlaneSource, ids: &mut Vec<StepId>| {
        if let PlaneSource::Datum { datum } = source {
            ids.extend(
                datum
                    .trim()
                    .trim_start_matches(char::is_alphabetic)
                    .parse()
                    .ok()
                    .map(StepId),
            );
        }
    };
    match &step.operation {
        Operation::Sketch { sketch } => datum(&sketch.plane.source, &mut ids),
        Operation::Plane { plane } => datum(&plane.source, &mut ids),
        Operation::Extrude { sketch, .. }
        | Operation::Revolve { sketch, .. }
        | Operation::SheetBase { sketch, .. } => ids.push(*sketch),
        Operation::Sweep { sketch, path, .. } => ids.extend([*sketch, *path]),
        Operation::Loft {
            sketch, sections, ..
        } => {
            ids.push(*sketch);
            ids.extend(sections);
        }
        Operation::Frame { sketch, .. } => ids.push(*sketch),
        Operation::Opening { wall, .. } => ids.push(*wall),
        Operation::Pattern {
            pattern: crate::features::Pattern::Path { path, .. },
            ..
        } => ids.push(*path),
        _ => {}
    }
    // A sheet is folded from everything done to it before.
    let sheet = match &step.operation {
        Operation::Flange { body, .. }
        | Operation::Fold { body, .. }
        | Operation::SheetCut { body, .. } => Some(*body),
        _ => None,
    };
    if let Some(of) = sheet {
        for earlier in document.steps.iter().take_while(|s| s.id != step.id) {
            match &earlier.operation {
                Operation::SheetBase { sketch, .. } if earlier.id == of => {
                    ids.extend([earlier.id, *sketch]);
                }
                Operation::Flange { body, .. } | Operation::Fold { body, .. } if *body == of => {
                    ids.push(earlier.id);
                }
                Operation::SheetCut { body, sketch, .. } if *body == of => {
                    ids.extend([earlier.id, *sketch]);
                }
                _ => {}
            }
        }
        if let Operation::SheetCut { sketch, .. } = &step.operation {
            ids.push(*sketch);
        }
    }
    // Where each stands tells whether it comes before the step.
    let at = |id: StepId| document.steps.iter().position(|s| s.id == id);
    let own = at(step.id);
    ids.iter()
        .filter(|&&id| at(id) < own)
        .filter_map(|&id| document.step(id).cloned())
        .collect()
}

/// The linked copies after a step that was built, as far as its operation
/// alone tells: used where the bodies are taken from a file, not built.
pub(super) fn linked_after(step: &Step, state: &State, id: StepId) -> Option<StepId> {
    let was = state.get(&id).and_then(|o| o.source);
    let (_, changed, removed) = crate::commands::effect(&step.operation, step.id);
    let gone = |x: &StepId| removed.contains(x);
    match &step.operation {
        Operation::Copy {
            body, linked: true, ..
        } if id == step.id => Some(*body),
        Operation::Move { .. }
        | Operation::Rotate { .. }
        | Operation::Scale { .. }
        | Operation::Mate { .. } => was,
        _ => was.filter(|source| !changed.contains(&id) && !gone(source)),
    }
}

/// The steps that made `bodies` what they are: what a part's own history
/// shows. With them the sketches and planes they are built from, the steps
/// of bodies copied or joined into them, and sketches on their faces that
/// nothing is built from yet.
pub fn history_of(document: &Document, bodies: &[StepId]) -> BTreeSet<StepId> {
    let mut of: BTreeMap<StepId, BTreeSet<StepId>> = BTreeMap::new();
    let mut linked: BTreeMap<StepId, StepId> = BTreeMap::new();
    let mut used = BTreeSet::new();
    let mut on_face: Vec<(StepId, StepId)> = Vec::new();
    for step in &document.steps {
        let (made, changed, removed) = crate::commands::effect(&step.operation, step.id);
        let mut with = BTreeSet::from([step.id]);
        let mut next = refs(document, step);
        while let Some(s) = next.pop() {
            used.insert(s.id);
            if with.insert(s.id) {
                next.extend(refs(document, &s));
            }
        }
        // The shape taken from other bodies.
        let from = match &step.operation {
            Operation::Copy { body, .. }
            | Operation::Mirror { body, .. }
            | Operation::Split { body, .. } => std::slice::from_ref(body),
            Operation::Boolean { tools, .. } => tools.as_slice(),
            _ => &[],
        };
        for body in from {
            with.extend(of.get(body).into_iter().flatten());
        }
        match &step.operation {
            Operation::Sketch { sketch } => {
                if let PlaneSource::Face { face, .. } = &sketch.plane.source {
                    on_face.extend(face_body(face).map(|b| (b, step.id)));
                }
            }
            Operation::Copy {
                body, linked: true, ..
            } => {
                linked.insert(step.id, *body);
            }
            Operation::Move { .. }
            | Operation::Rotate { .. }
            | Operation::Scale { .. }
            | Operation::Mate { .. } => {}
            _ => {
                for id in changed.iter().chain(&removed) {
                    linked.remove(id);
                }
            }
        }
        for id in made.iter().chain(&changed).chain(&removed) {
            of.entry(*id).or_default().extend(&with);
        }
        // A linked copy changes with its original.
        for (copy, source) in &linked {
            if changed.contains(source) {
                of.entry(*copy).or_default().extend(&with);
            }
        }
    }
    let mut out = BTreeSet::new();
    for body in bodies {
        out.extend(of.get(body).into_iter().flatten());
        out.extend(
            on_face
                .iter()
                .filter(|(b, sketch)| b == body && !used.contains(sketch))
                .map(|(_, sketch)| *sketch),
        );
    }
    out
}
