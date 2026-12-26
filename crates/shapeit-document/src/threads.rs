//! Threads that are only noted: where each runs on the model as built, for
//! the view to mark it.

use std::collections::BTreeMap;

use glam::{DQuat, DVec3};
use shapeit_core::{Body, Mesh, Thread, ThreadPlace, mesh::DISPLAY_TOLERANCE};

use crate::{Document, Operation, StepId};

/// A noted thread and where it runs now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noted {
    pub step: StepId,
    pub body: StepId,
    pub place: ThreadPlace,
    pub diameter: f64,
    pub pitch: f64,
}

/// The threads of `document` whose turns are not cut, on `bodies`. A body
/// moved or turned after its thread was made takes the thread with it.
pub fn noted(document: &Document, bodies: &BTreeMap<StepId, Body>) -> Vec<Noted> {
    noted_on(document, bodies, &BTreeMap::new())
}

/// [`noted`], with the meshes at [`DISPLAY_TOLERANCE`] that there already
/// are: what is not among them is made here.
pub fn noted_on(
    document: &Document,
    bodies: &BTreeMap<StepId, Body>,
    made: &BTreeMap<StepId, Mesh>,
) -> Vec<Noted> {
    let steps = &document.steps;
    let mut out = Vec::new();
    let mut meshes = BTreeMap::new();
    for (i, step) in steps.iter().enumerate() {
        let Operation::Thread {
            body,
            face,
            diameter,
            pitch,
            length,
            flip,
            real: false,
            ..
        } = step.operation
        else {
            continue;
        };
        if step.suppressed {
            continue;
        }
        let mut at = DVec3::from(face);
        for later in steps.iter().skip(i + 1).filter(|s| !s.suppressed) {
            match &later.operation {
                Operation::Move { bodies, offset } if bodies.contains(&body) => {
                    at += DVec3::from(*offset);
                }
                Operation::Rotate {
                    bodies,
                    degrees,
                    axis,
                    about,
                } if bodies.contains(&body) => {
                    let turn = DQuat::from_axis_angle(
                        DVec3::from(*axis).normalize_or_zero(),
                        degrees.to_radians(),
                    );
                    let about = DVec3::from(*about);
                    at = about + turn * (at - about);
                }
                _ => {}
            }
        }
        let thread = Thread {
            diameter,
            pitch,
            length,
            flip,
        };
        let place = bodies.get(&body).and_then(|solid| {
            let mesh = made.get(&body).unwrap_or_else(|| {
                meshes
                    .entry(body)
                    .or_insert_with(|| solid.mesh(DISPLAY_TOLERANCE))
            });
            solid
                .thread_place_on(mesh, at.to_array(), &thread, 0.5)
                .ok()
        });
        if let Some(place) = place {
            out.push(Noted {
                step: step.id,
                body,
                place,
                diameter,
                pitch,
            });
        }
    }
    out
}
