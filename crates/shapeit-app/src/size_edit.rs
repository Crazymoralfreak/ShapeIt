//! Sizes that can be changed where they are shown (plan Д-40): a double
//! click on the label of a box's edge, a cylinder's or sphere's diameter,
//! or a fillet's radius opens a field, and the new value changes the step
//! that made that size. Any other round wall is offset by a new step. The same changes are what the handles of Д-39
//! make.

use shapeit_core::Primitive;
use shapeit_core::measure::{EdgeShape, FaceShape, Measure, Measured};
use shapeit_document::commands::effect;
use shapeit_document::{Document, Operation, StepId};

/// Which number of which step a shown size is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A box's size along an axis.
    BoxSize { step: StepId, axis: usize },
    /// A cylinder's, cone's or sphere's radius; shown and typed as a
    /// diameter.
    Radius { step: StepId },
    /// A fillet's radius.
    Fillet { step: StepId },
    /// The diameter of a round wall of `body` at the point `at`, now of
    /// `radius`; `hole`: the material is round it.
    Wall {
        body: StepId,
        at: [f64; 3],
        radius: f64,
        hole: bool,
    },
}

/// A size that can be changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Editable {
    pub target: Target,
    /// The value as it is shown and typed, in millimetres.
    pub value: f64,
}

/// How close a measured size must be to the step's number to be it.
const SAME: f64 = 1e-6;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME * a.abs().max(b.abs()).max(1.0)
}

/// The steps that made or changed `body`, in order.
fn steps_of(document: &Document, body: StepId) -> Vec<StepId> {
    document
        .steps
        .iter()
        .filter(|s| {
            let (made, changed, _) = effect(&s.operation, s.id);
            made.contains(&body) || changed.contains(&body)
        })
        .map(|s| s.id)
        .collect()
}

/// The changeable size a measured part of `body` shows, if there is one.
pub fn editable(document: &Document, body: StepId, measured: &Measured) -> Option<Editable> {
    let steps = steps_of(document, body);
    let last = document.step(*steps.last()?)?;
    match &last.operation {
        Operation::Fillet {
            radius,
            chamfer: false,
            ..
        } => {
            let round = match &measured.measure {
                Measure::Edge {
                    shape: EdgeShape::Circle { radius: r, .. },
                    ..
                }
                | Measure::Face {
                    shape: FaceShape::Cylinder { radius: r, .. },
                    ..
                } => *r,
                _ => return None,
            };
            close(round, *radius).then_some(Editable {
                target: Target::Fillet { step: last.id },
                value: *radius,
            })
        }
        _ => primitive_size(document, &steps, measured),
    }
}

/// A size of a primitive that only moves have followed since.
fn primitive_size(document: &Document, steps: &[StepId], measured: &Measured) -> Option<Editable> {
    let (first, rest) = steps.split_first()?;
    let moved_only = rest.iter().all(|id| {
        document
            .step(*id)
            .is_some_and(|s| matches!(s.operation, Operation::Move { .. }))
    });
    if !moved_only {
        return None;
    }
    let Operation::Primitive { primitive, .. } = &document.step(*first)?.operation else {
        return None;
    };
    let step = *first;
    match (primitive, &measured.measure) {
        (
            Primitive::Box { size },
            Measure::Edge {
                length,
                shape: EdgeShape::Line { start, end },
                ..
            },
        ) => {
            let d = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
            let axis = (0..3).find(|&k| close(d[k].abs(), *length))?;
            close(size[axis], *length).then_some(Editable {
                target: Target::BoxSize { step, axis },
                value: size[axis],
            })
        }
        (
            Primitive::Cylinder { radius, .. } | Primitive::Cone { radius, .. },
            Measure::Edge {
                shape: EdgeShape::Circle { radius: r, .. },
                ..
            }
            | Measure::Face {
                shape: FaceShape::Cylinder { radius: r, .. },
                ..
            },
        )
        | (
            Primitive::Sphere { radius },
            Measure::Face {
                shape: FaceShape::Sphere { radius: r, .. },
                ..
            },
        ) if close(*r, *radius) => Some(Editable {
            target: Target::Radius { step },
            value: 2.0 * radius,
        }),
        _ => None,
    }
}

/// Puts `value` (as shown: a diameter for [`Target::Radius`]) into the
/// step; false if the value cannot be a size.
pub fn apply(document: &mut Document, target: Target, value: f64) -> bool {
    if !value.is_finite() || value <= 0.0 {
        return false;
    }
    let step = match target {
        Target::Wall {
            body,
            at,
            radius,
            hole,
        } => {
            let wider = value / 2.0 - radius;
            if close(wider, 0.0) {
                return false;
            }
            document.push(Operation::OffsetFaces {
                body,
                faces: vec![at],
                distance: if hole { -wider } else { wider },
            });
            return true;
        }
        Target::BoxSize { step, .. } | Target::Radius { step } | Target::Fillet { step } => step,
    };
    let Some(step) = document.steps.iter_mut().find(|s| s.id == step) else {
        return false;
    };
    match (&mut step.operation, target) {
        (Operation::Primitive { primitive, .. }, Target::BoxSize { axis, .. }) => {
            if let Primitive::Box { size } = primitive
                && let Some(v) = size.get_mut(axis)
            {
                *v = value;
                return true;
            }
            false
        }
        (
            Operation::Primitive {
                primitive:
                    Primitive::Cylinder { radius, .. }
                    | Primitive::Cone { radius, .. }
                    | Primitive::Sphere { radius },
                ..
            },
            Target::Radius { .. },
        ) => {
            *radius = value / 2.0;
            true
        }
        (Operation::Fillet { radius, .. }, Target::Fillet { .. }) => {
            *radius = value;
            true
        }
        _ => false,
    }
}
