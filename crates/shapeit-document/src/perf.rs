//! Plan Д-35: why the model is slow. From the times the rebuild recorded,
//! the steps by cost with a share of the whole and hints at the usual
//! causes. Local only: nothing leaves the machine.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::features::Pattern;
use crate::model::{Document, Operation, StepId};
use crate::regen::StepState;

/// A usual reason a step is slow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// Rounding or chamfering many edges at once.
    ManyEdges,
    /// A pattern of many copies.
    ManyCopies,
    /// A boolean or feature on a body that is a mesh.
    OnMesh,
    /// Built again whenever a variable it uses changes.
    FollowsVariables,
}

impl Hint {
    pub fn message_key(self) -> &'static str {
        match self {
            Hint::ManyEdges => "slow-hint-many-edges",
            Hint::ManyCopies => "slow-hint-many-copies",
            Hint::OnMesh => "slow-hint-on-mesh",
            Hint::FollowsVariables => "slow-hint-variables",
        }
    }
}

/// One step of the report.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub step: StepId,
    /// Its place in the history, from 1.
    pub number: usize,
    pub time: Duration,
    /// Of the whole rebuild, 0–1.
    pub share: f64,
    pub hints: Vec<Hint>,
}

/// Steps from the slowest; `faceted` are the bodies that are meshes.
pub fn report(document: &Document, states: &[StepState], faceted: &BTreeSet<StepId>) -> Vec<Row> {
    let total: f64 = states.iter().map(|s| s.time.as_secs_f64()).sum();
    let mut rows: Vec<Row> = states
        .iter()
        .filter_map(|state| {
            let number = document.steps.iter().position(|s| s.id == state.step)? + 1;
            let step = document.step(state.step)?;
            let mut hints = Vec::new();
            match &step.operation {
                Operation::Fillet { edges, .. } if edges.len() > 6 => {
                    hints.push(Hint::ManyEdges);
                }
                Operation::Pattern { pattern, .. } => {
                    let count = match pattern {
                        Pattern::Linear { count, .. }
                        | Pattern::Circular { count, .. }
                        | Pattern::Path { count, .. } => *count,
                        #[allow(unreachable_patterns)]
                        _ => 0,
                    };
                    if count > 12 {
                        hints.push(Hint::ManyCopies);
                    }
                }
                _ => {}
            }
            if uses(&step.operation).iter().any(|b| faceted.contains(b)) {
                hints.push(Hint::OnMesh);
            }
            if step.source.is_some() {
                hints.push(Hint::FollowsVariables);
            }
            Some(Row {
                step: state.step,
                number,
                time: state.time,
                share: if total > 0.0 {
                    state.time.as_secs_f64() / total
                } else {
                    0.0
                },
                hints,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.time.cmp(&a.time).then(a.number.cmp(&b.number)));
    rows
}

/// The bodies a step works on.
fn uses(operation: &Operation) -> Vec<StepId> {
    match operation {
        Operation::Boolean { target, tools, .. } => std::iter::once(*target)
            .chain(tools.iter().copied())
            .collect(),
        Operation::Fillet { body, .. }
        | Operation::Shell { body, .. }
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
        | Operation::Copy { body, .. }
        | Operation::Split { body, .. } => vec![*body],
        Operation::Extrude { target, .. }
        | Operation::Revolve { target, .. }
        | Operation::Sweep { target, .. }
        | Operation::Loft { target, .. } => target.iter().copied().collect(),
        _ => Vec::new(),
    }
}
