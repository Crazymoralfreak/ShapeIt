//! Threads that are only noted: where each runs on the model as built, for
//! the view to mark it.

use std::collections::{BTreeMap, HashMap};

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
    noted_on::<Mesh>(document, bodies, &BTreeMap::new(), &mut Found::default())
}

/// Where threads were found before: by the version of the body and all that
/// the search goes by.
#[derive(Default)]
pub struct Found {
    places: HashMap<(StepId, u64, [u64; 7]), Option<ThreadPlace>>,
    versions: BTreeMap<StepId, u64>,
}

/// How many places are remembered before starting over.
const REMEMBERED: usize = 4000;

impl Found {
    /// How many places are remembered.
    pub fn len(&self) -> usize {
        self.places.len()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Says which version each body is now; a body without one is searched
    /// every time.
    pub fn of(&mut self, versions: &BTreeMap<StepId, u64>) {
        self.versions.clone_from(versions);
        if self.places.len() > REMEMBERED {
            self.places.clear();
        }
    }
}

/// Where the point `at` of `body`, given at step `i`, is after the moves and
/// turns that follow.
pub(crate) fn carried(steps: &[crate::model::Step], i: usize, body: StepId, at: [f64; 3]) -> DVec3 {
    let mut at = DVec3::from(at);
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
    at
}

/// A point on each wall of `body` that has a thread already, cut or noted.
pub fn threaded(document: &Document, body: StepId) -> Vec<[f64; 3]> {
    let steps = &document.steps;
    steps
        .iter()
        .enumerate()
        .filter(|(_, step)| !step.suppressed)
        .filter_map(|(i, step)| match step.operation {
            Operation::Thread { body: b, face, .. } if b == body => {
                Some(carried(steps, i, body, face).to_array())
            }
            _ => None,
        })
        .collect()
}

/// Which of the `clashes` between `bodies` are nothing but a screw in its
/// thread: noted turns are not cut, and cut ones seldom meet in phase. A
/// copy of such a joint is one too.
pub fn joints(
    document: &Document,
    bodies: &[StepId],
    clashes: &[shapeit_core::clash::Clash],
) -> Vec<bool> {
    let steps = &document.steps;
    let mut walls: HashMap<StepId, Vec<(DVec3, f64, f64)>> = HashMap::new();
    for (i, step) in steps.iter().enumerate().filter(|(_, s)| !s.suppressed) {
        if let Operation::Thread {
            body,
            face,
            diameter,
            pitch,
            ..
        } = step.operation
        {
            let at = carried(steps, i, body, face);
            walls.entry(body).or_default().push((at, diameter, pitch));
        }
    }
    let mut out: Vec<bool> = clashes
        .iter()
        .map(|clash| {
            let near: Vec<_> = [clash.a, clash.b]
                .iter()
                .filter_map(|&k| walls.get(bodies.get(k)?))
                .flatten()
                .collect();
            !clash.pieces.is_empty()
                && clash.pieces.iter().all(|piece| {
                    let (lo, hi) = (DVec3::from(piece.min), DVec3::from(piece.max));
                    near.iter().any(|&&(at, diameter, pitch)| {
                        let room = DVec3::splat(diameter);
                        let mut sides = (hi - lo).to_array();
                        sides.sort_by(f64::total_cmp);
                        // No thicker than a turn is high and no wider than
                        // the screw, beside the wall that has the thread.
                        piece.depth < 0.65 * pitch
                            && sides[1] < 1.1 * diameter
                            && at.cmpge(lo - room).all()
                            && at.cmple(hi + room).all()
                    })
                })
        })
        .collect();
    let alike = |a: f64, b: f64| (a - b).abs() < 0.01 * a.max(b);
    let known: Vec<_> = (clashes.iter().zip(&out))
        .filter(|(_, joint)| **joint)
        .map(|(c, _)| (c.volume, c.depth))
        .collect();
    for (clash, joint) in clashes.iter().zip(&mut out) {
        *joint = *joint
            || known
                .iter()
                .any(|&(v, d)| alike(v, clash.volume) && alike(d, clash.depth));
    }
    out
}

/// [`noted`], with the meshes at [`DISPLAY_TOLERANCE`] that there already
/// are (what is not among them is made here) and what was found before.
pub fn noted_on<M: std::borrow::Borrow<Mesh>>(
    document: &Document,
    bodies: &BTreeMap<StepId, Body>,
    made: &BTreeMap<StepId, M>,
    found: &mut Found,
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
        let at = carried(steps, i, body, face);
        let thread = Thread {
            diameter,
            pitch,
            length,
            flip,
        };
        let key = found.versions.get(&body).map(|&version| {
            let how = [
                at.x,
                at.y,
                at.z,
                diameter,
                pitch,
                length.unwrap_or(-1.0),
                f64::from(u8::from(flip)),
            ];
            (step.id, version, how.map(f64::to_bits))
        });
        let before = key.and_then(|k| found.places.get(&k).copied());
        let place = before.unwrap_or_else(|| {
            let place = bodies.get(&body).and_then(|solid| {
                let mesh = match made.get(&body) {
                    Some(mesh) => mesh.borrow(),
                    None => meshes
                        .entry(body)
                        .or_insert_with(|| solid.mesh(DISPLAY_TOLERANCE)),
                };
                solid
                    .thread_place_followed(mesh, at.to_array(), &thread, 0.5)
                    .ok()
            });
            if let Some(key) = key {
                found.places.insert(key, place);
            }
            place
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
