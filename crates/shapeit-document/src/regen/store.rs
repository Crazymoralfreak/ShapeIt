//! What was built, kept with the file so that it opens without building
//! again. Only two points of the history are stored, the end and the one
//! [`Model::keep`] steps before it, and a body that is the same at both is
//! stored once: the file does not swell with the length of the history.
//! A change to one of the last steps then builds only from that second
//! point. Anything that does not match the steps of the document is left
//! aside, and the model is built from the start.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shapeit_core::body::Body;
use shapeit_core::error::{CoreError, ErrorKind};

use shapeit_sketch::SketchPlane;

use super::deps::{self, Out, State};
use super::links::Links;
use super::{Bodies, Built, Model, Value, new_version, set_plane, take};
use crate::model::{Document, Step, StepId};

const MAGIC: &[u8; 4] = b"SIC1";
/// Raised whenever an operation builds a different body than before, so
/// that what an older build stored is not shown as it was.
const VERSION: u32 = 8;

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    application: String,
    points: Vec<Point>,
    steps: Vec<Done>,
}

/// The bodies after the first `steps` steps.
#[derive(Serialize, Deserialize)]
struct Point {
    steps: usize,
    key: u64,
    /// Each body and which of the stored ones it is.
    bodies: Vec<(StepId, usize)>,
    /// Linked copies: not stored, made again from their originals.
    #[serde(default, skip_serializing_if = "Links::is_empty")]
    links: Links,
}

#[derive(Serialize, Deserialize)]
struct Done {
    error: Option<(String, String)>,
    millis: u64,
    plane: Option<SketchPlane>,
}

const KINDS: [ErrorKind; 8] = [
    ErrorKind::InvalidInput,
    ErrorKind::Unsupported,
    ErrorKind::InvalidResult,
    ErrorKind::Crashed,
    ErrorKind::TimedOut,
    ErrorKind::Cancelled,
    ErrorKind::MissingBody,
    ErrorKind::MissingFace,
];

/// The version, and a print of the code that makes shapes (see `build.rs`):
/// shapes made by other code are not taken for this one's, or a fix of the
/// kernel would never reach the files that need it.
fn application() -> String {
    concat!(env!("CARGO_PKG_VERSION"), "+", env!("SHAPEIT_SHAPES")).to_owned()
}

/// FNV-1a of the steps as they are written.
fn key(steps: &[Step]) -> Option<u64> {
    let text = serde_json::to_vec(steps).ok()?;
    Some(text.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    }))
}

fn built_steps(document: &Document) -> &[Step] {
    let built = document.built_until().unwrap_or(document.steps.len());
    &document.steps[..built.min(document.steps.len())]
}

impl Model {
    /// The bodies after the first `at` steps.
    fn state_after(&self, at: usize) -> State {
        let mut state = State::new();
        for built in self.chain.iter().take(at) {
            take(&mut state, built);
        }
        state
    }

    /// The built model of `document` as bytes; none when the model has not
    /// got to the end of it.
    pub fn snapshot(&self, document: &Document) -> Option<Vec<u8>> {
        let steps = built_steps(document);
        let done = steps.len();
        // The model may run on past the document: a proposal was on it.
        if done == 0
            || self.chain.len() < done
            || self.chain.iter().zip(steps).any(|(b, s)| b.step != *s)
        {
            return None;
        }
        let mut blobs: Vec<Vec<u8>> = Vec::new();
        let mut points = Vec::new();
        // The end, and the nearest earlier step still in memory from where
        // the last steps can be built again. After a restore there may be
        // none: the end is stored all the same.
        let before = done.saturating_sub(self.keep());
        let mut state = State::new();
        let mut earlier = None;
        for (index, built) in self.chain.iter().take(before).enumerate() {
            take(&mut state, built);
            if state.values().all(|o| self.values.contains_key(&o.version)) {
                earlier = Some(index + 1);
            }
        }
        for at in earlier.into_iter().chain([done]) {
            let mut bodies = Vec::new();
            let mut links = Links::new();
            for (id, out) in self.state_after(at) {
                let value = self.values.get(&out.version)?;
                if let Some(link) = &value.link {
                    links.insert(id, link.clone());
                    continue;
                }
                let bytes = value.body.to_bytes().ok()?;
                let index = blobs.iter().position(|b| *b == bytes).unwrap_or_else(|| {
                    blobs.push(bytes);
                    blobs.len() - 1
                });
                bodies.push((id, index));
            }
            points.push(Point {
                steps: at,
                key: key(&steps[..at])?,
                bodies,
                links,
            });
        }
        let header = Header {
            version: VERSION,
            application: application(),
            points,
            steps: self
                .chain
                .iter()
                .take(done)
                .map(|b| Done {
                    error: b
                        .error
                        .as_ref()
                        .map(|e| (format!("{:?}", e.kind), e.detail.clone())),
                    millis: b.time.as_millis().min(u128::from(u64::MAX)) as u64,
                    plane: b.plane.clone(),
                })
                .collect(),
        };
        let header = serde_json::to_vec(&header).ok()?;
        let mut out = MAGIC.to_vec();
        for part in std::iter::once(&header).chain(&blobs) {
            out.extend(u32::try_from(part.len()).ok()?.to_le_bytes());
            out.extend(part);
        }
        Some(out)
    }

    /// Takes up what [`Model::snapshot`] stored, as far as it still is
    /// what `document` says. Returns how many steps need no building.
    pub fn restore(&mut self, document: &Document, bytes: &[u8]) -> usize {
        self.take_up(document, bytes).unwrap_or(0)
    }

    fn take_up(&mut self, document: &Document, bytes: &[u8]) -> Option<usize> {
        let mut rest = bytes.strip_prefix(MAGIC)?;
        let mut parts = Vec::new();
        while !rest.is_empty() {
            let (length, tail) = rest.split_first_chunk::<4>()?;
            let (part, tail) = tail.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            parts.push(part);
            rest = tail;
        }
        let (header, blobs) = parts.split_first()?;
        let header: Header = serde_json::from_slice(header).ok()?;
        if header.version != VERSION || header.application != application() {
            return None;
        }
        let steps = built_steps(document);
        let mut built: Vec<Option<Body>> = blobs.iter().map(|_| None).collect();
        let mut points: BTreeMap<usize, (Bodies, Links)> = BTreeMap::new();
        for point in &header.points {
            if point.steps > steps.len() || key(&steps[..point.steps]) != Some(point.key) {
                continue;
            }
            let mut bodies = Bodies::new();
            for &(id, index) in &point.bodies {
                let slot = built.get_mut(index)?;
                if slot.is_none() {
                    *slot = Some(Body::from_bytes(blobs.get(index)?).ok()?);
                }
                bodies.insert(id, slot.clone()?);
            }
            for (copy, link) in &point.links {
                let body = link.copy_of(bodies.get(&link.source)?).ok()?;
                bodies.insert(*copy, body);
            }
            points.insert(point.steps, (bodies, point.links.clone()));
        }
        let done = *points.keys().next_back()?;
        if header.steps.len() < done {
            return None;
        }
        // The steps up to there are remembered as built, with the bodies of
        // the stored points; those between are built when something asks.
        let mut followed = document.clone();
        let mut state = State::new();
        let mut chain = Vec::new();
        let mut values = Vec::new();
        for (index, (step, was)) in steps.iter().zip(header.steps).take(done).enumerate() {
            let meetings = crate::bim::meetings(document, step.id);
            let refs = deps::refs(&followed, step);
            let read = deps::reads(step, &state)
                .into_iter()
                .filter_map(|id| Some((id, state.get(&id)?.version)))
                .collect();
            let error = was.error.and_then(|(kind, detail)| {
                let kind = KINDS.into_iter().find(|k| format!("{k:?}") == kind)?;
                Some(CoreError::new(kind, detail))
            });
            let mut out = Vec::new();
            if error.is_none() && !step.suppressed {
                let (_, _, removed) = crate::commands::effect(&step.operation, step.id);
                for id in deps::writes(step, &state) {
                    if !removed.contains(&id) {
                        let source = deps::linked_after(step, &state, id);
                        let version = new_version();
                        out.push((id, Some(Out { version, source })));
                    } else if state.contains_key(&id) {
                        out.push((id, None));
                    }
                }
            }
            if let Some(plane) = &was.plane {
                set_plane(&mut followed, step.id, plane);
            }
            let built = Built {
                step: step.clone(),
                meetings,
                refs,
                read,
                plane: was.plane,
                out,
                error,
                time: Duration::from_millis(was.millis),
            };
            take(&mut state, &built);
            chain.push(Arc::new(built));
            if let Some((bodies, links)) = points.remove(&(index + 1)) {
                // What was stored must be what the steps say there is.
                if !bodies.keys().eq(state.keys())
                    || state
                        .iter()
                        .any(|(id, o)| o.source != links.get(id).map(|l| l.source))
                {
                    return None;
                }
                for (id, body) in bodies {
                    let value = Value {
                        body,
                        link: links.get(&id).cloned(),
                    };
                    values.push((state.get(&id)?.version, value));
                }
            }
        }
        for built in &chain {
            self.memory.insert(built.step.id, vec![Arc::clone(built)]);
        }
        self.chain = chain;
        self.values.extend(values);
        self.state = state;
        Some(done)
    }
}
