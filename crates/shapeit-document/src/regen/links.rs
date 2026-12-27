//! Linked copies: a copy that keeps the shape of the body it was made of,
//! each in its own place. Whatever changes the shape of the original shows
//! in the copies; moving either leaves the other where it is. A step that
//! changes the shape of a copy itself makes it a body of its own.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use shapeit_core::body::Body;
use shapeit_core::error::CoreError;

use super::Bodies;
use crate::model::{Operation, Step, StepId};

/// One rigid move or scaling on the way from the original to its copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Place {
    Move([f64; 3]),
    Rotate {
        about: [f64; 3],
        axis: [f64; 3],
        degrees: f64,
    },
    Scale {
        about: [f64; 3],
        factor: f64,
        #[serde(default = "crate::model::every_axis")]
        axes: [bool; 3],
    },
}

impl Place {
    fn inverse(&self) -> Place {
        match *self {
            Place::Move(o) => Place::Move(o.map(|x| -x)),
            Place::Rotate {
                about,
                axis,
                degrees,
            } => Place::Rotate {
                about,
                axis,
                degrees: -degrees,
            },
            Place::Scale {
                about,
                factor,
                axes,
            } => Place::Scale {
                about,
                factor: 1.0 / factor,
                axes,
            },
        }
    }

    fn apply(&self, body: &Body) -> Result<Body, CoreError> {
        match *self {
            Place::Move(o) => Ok(body.translated(o)),
            Place::Rotate {
                about,
                axis,
                degrees,
            } => body.rotated(about, axis, degrees),
            Place::Scale {
                about,
                factor,
                axes,
            } => body.scaled_along(about, factor, axes),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Link {
    pub source: StepId,
    /// Applied to the original in this order, they give the copy.
    places: Vec<Place>,
}

impl Link {
    /// The copy, made of its original.
    pub(crate) fn copy_of(&self, original: &Body) -> Result<Body, CoreError> {
        let mut body = original.clone();
        for place in &self.places {
            body = place.apply(&body)?;
        }
        body.check_extent()?;
        Ok(body)
    }
}

/// The linked copies and what each is a copy of.
pub(crate) type Links = BTreeMap<StepId, Link>;

/// The bodies a step only moves or scales, and how.
fn placed(step: &Step, before: &Bodies) -> Option<(Vec<StepId>, Vec<Place>)> {
    match &step.operation {
        Operation::Move { bodies, offset } => Some((bodies.clone(), vec![Place::Move(*offset)])),
        Operation::Rotate {
            bodies,
            about,
            axis,
            degrees,
        } => Some((
            bodies.clone(),
            vec![Place::Rotate {
                about: *about,
                axis: *axis,
                degrees: *degrees,
            }],
        )),
        Operation::Scale {
            bodies,
            about,
            factor,
            axes,
        } => Some((
            bodies.clone(),
            vec![Place::Scale {
                about: *about,
                factor: *factor,
                axes: *axes,
            }],
        )),
        Operation::Mate { bodies, mates } => {
            let pose = crate::assembly::pose(bodies, mates, before).ok()?;
            let mut places = Vec::new();
            if pose.angle_degrees() > 1e-9 {
                places.push(Place::Rotate {
                    about: [0.0; 3],
                    axis: pose.rotation,
                    degrees: pose.angle_degrees(),
                });
            }
            places.push(Place::Move(pose.shift));
            Some((bodies.clone(), places))
        }
        _ => None,
    }
}

/// Brings `links` and the linked copies in `after` up to date with a step
/// that has just been built.
pub(crate) fn follow(links: &mut Links, step: &Step, before: &Bodies, after: &mut Bodies) {
    links.retain(|copy, link| after.contains_key(copy) && after.contains_key(&link.source));
    if let Some((moved, places)) = placed(step, before) {
        for (copy, link) in links.iter_mut() {
            if moved.contains(&link.source) {
                let undone = places.iter().rev().map(Place::inverse);
                link.places.splice(0..0, undone);
            }
            if moved.contains(copy) {
                link.places.extend(places.iter().cloned());
            }
        }
        return;
    }
    let mut changed: BTreeSet<StepId> = crate::commands::effect(&step.operation, step.id)
        .1
        .into_iter()
        .collect();
    links.retain(|copy, _| !changed.contains(copy));
    // By id, so that an original comes before the copies of it.
    for (copy, link) in links.iter() {
        if !changed.contains(&link.source) {
            continue;
        }
        if let Some(Ok(body)) = after.get(&link.source).map(|s| link.copy_of(s)) {
            after.insert(*copy, body);
            changed.insert(*copy);
        }
    }
    if let Operation::Copy {
        body,
        offset,
        linked: true,
    } = step.operation
    {
        links.insert(
            step.id,
            Link {
                source: body,
                places: vec![Place::Move(offset)],
            },
        );
    }
}
