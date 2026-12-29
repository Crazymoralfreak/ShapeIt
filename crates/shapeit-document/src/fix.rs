//! A body fixed as it is: the steps that made it give way to one step that
//! holds the built body, under the same number, so that changing anything
//! else no longer builds it again.

use std::collections::BTreeSet;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use shapeit_core::body::Body;
use shapeit_core::error::{CoreError, ErrorKind};

use crate::commands::effect;
use crate::model::{Document, Operation, Step, StepId};

/// Why a body cannot be fixed.
#[derive(Clone, Debug, PartialEq)]
pub enum NotFixed {
    /// No step made the body, or it is gone.
    Missing,
    /// The step, by its place in the history from 1, took the body or one
    /// of its tools on the way: fixing would change what it did.
    Used(usize),
    /// The built body could not be stored.
    Unstorable,
}

pub(crate) fn thaw(data: &str) -> Result<Body, CoreError> {
    let bytes = STANDARD.decode(data).map_err(|_| {
        CoreError::new(
            ErrorKind::InvalidInput,
            "the fixed body of the step is damaged",
        )
    })?;
    Body::from_bytes(&bytes)
}

/// The bodies a step looks at without changing them.
fn read(operation: &Operation) -> Vec<StepId> {
    match operation {
        Operation::Copy { body, .. }
        | Operation::Mirror {
            body,
            separate: true,
            ..
        } => vec![*body],
        Operation::Boolean { tools, .. } => tools.clone(),
        Operation::Mate { mates, .. } => mates.iter().map(|m| m.to).collect(),
        _ => Vec::new(),
    }
}

/// Takes out of `steps` the sketches and planes that only the steps given
/// up were built from.
fn drop_orphans(document: &Document, body: StepId, steps: &mut Vec<Step>) {
    let closure = |mut next: Vec<Step>| {
        let mut ids = BTreeSet::new();
        while let Some(step) = next.pop() {
            for of in crate::regen::refs(document, &step) {
                if ids.insert(of.id) {
                    next.push(of);
                }
            }
        }
        ids
    };
    let gone = closure(
        document
            .steps
            .iter()
            .filter(|s| s.id == body || !steps.iter().any(|kept| kept.id == s.id))
            .cloned()
            .collect(),
    );
    let held = closure(
        steps
            .iter()
            .filter(|s| !gone.contains(&s.id))
            .cloned()
            .collect(),
    );
    steps.retain(|s| {
        !(matches!(
            s.operation,
            Operation::Sketch { .. } | Operation::Plane { .. }
        ) && gone.contains(&s.id)
            && !held.contains(&s.id))
    });
}

/// Whether the step only notes something on the body and builds nothing.
fn only_notes(operation: &Operation) -> bool {
    matches!(operation, Operation::Thread { real: false, .. })
}

/// `document` with the history of `body` replaced by the body itself, as
/// `built`. The tools it used up go with it.
pub fn fix(document: &Document, body: StepId, built: &Body) -> Result<Document, NotFixed> {
    let deleted = document.steps.iter().any(|s| {
        !s.suppressed
            && matches!(&s.operation, Operation::Delete { bodies } if bodies.contains(&body))
    });
    if document.step(body).is_none() || deleted {
        return Err(NotFixed::Missing);
    }
    // The body and every tool that went into it, and into its tools.
    let mut gone = BTreeSet::from([body]);
    for step in document.steps.iter().rev() {
        let (_, changed, removed) = effect(&step.operation, step.id);
        if let Operation::Boolean { .. } = step.operation
            && changed.iter().any(|b| gone.contains(b))
        {
            gone.extend(removed);
        }
    }
    let mut steps: Vec<Step> = Vec::new();
    let mut notes: Vec<Step> = Vec::new();
    let mut at = None;
    // A step that took the body as it was then: nothing may change it after.
    let mut took: Option<usize> = None;
    for (index, step) in document.steps.iter().enumerate() {
        let (made, changed, removed) = effect(&step.operation, step.id);
        let touched: Vec<StepId> = made
            .iter()
            .chain(&changed)
            .chain(&removed)
            .copied()
            .collect();
        let inside = touched.iter().filter(|b| gone.contains(b)).count();
        if inside == 0 {
            if read(&step.operation).iter().any(|b| gone.contains(b)) {
                took = took.or(Some(index + 1));
            }
            steps.push(step.clone());
            continue;
        }
        if !only_notes(&step.operation)
            && let Some(took) = took
        {
            return Err(NotFixed::Used(took));
        }
        if inside == touched.len() {
            if only_notes(&step.operation) {
                notes.push(step.clone());
            } else {
                at = Some(steps.len());
            }
            continue;
        }
        // Moved or turned together with other bodies: those still are.
        let mut kept = step.clone();
        match &mut kept.operation {
            Operation::Move { bodies, .. }
            | Operation::Rotate { bodies, .. }
            | Operation::Scale { bodies, .. }
            | Operation::Delete { bodies } => bodies.retain(|b| !gone.contains(b)),
            _ => return Err(NotFixed::Used(index + 1)),
        }
        kept.source = None;
        at = Some(steps.len() + 1);
        steps.push(kept);
    }
    let at = at.ok_or(NotFixed::Missing)?;
    let data = STANDARD.encode(built.to_bytes().map_err(|_| NotFixed::Unstorable)?);
    let frozen = Step {
        id: body,
        operation: Operation::Fixed { data },
        suppressed: false,
        source: None,
        binding_error: None,
    };
    steps.splice(at..at, std::iter::once(frozen).chain(notes));
    drop_orphans(document, body, &mut steps);
    let mut out = document.clone();
    out.steps = steps;
    Ok(out)
}
