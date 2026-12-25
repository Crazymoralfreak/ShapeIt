//! What was built, kept with the file so that it opens without building
//! again. Only two points of the history are stored, the end and the one
//! [`Model::keep`] steps before it, and a body that is the same at both is
//! stored once: the file does not swell with the length of the history.
//! A change to one of the last steps then builds only from that second
//! point. Anything that does not match the steps of the document is left
//! aside, and the model is built from the start.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shapeit_core::body::Body;
use shapeit_core::error::{CoreError, ErrorKind};

use shapeit_sketch::SketchPlane;

use super::links::Links;
use super::{Bodies, Cached, Model};
use crate::model::{Document, Step, StepId};

const MAGIC: &[u8; 4] = b"SIC1";
/// Raised whenever an operation builds a different body than before, so
/// that what an older build stored is not shown as it was.
const VERSION: u32 = 4;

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

const KINDS: [ErrorKind; 7] = [
    ErrorKind::InvalidInput,
    ErrorKind::Unsupported,
    ErrorKind::InvalidResult,
    ErrorKind::Crashed,
    ErrorKind::TimedOut,
    ErrorKind::Cancelled,
    ErrorKind::MissingBody,
];

fn application() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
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
    /// The built model of `document` as bytes; none when the model has not
    /// got to the end of it.
    pub fn snapshot(&self, document: &Document) -> Option<Vec<u8>> {
        let steps = built_steps(document);
        let done = steps.len();
        // The model may run on past the document: a proposal was on it.
        if done == 0
            || self.cache.len() < done
            || self.cache.iter().zip(steps).any(|(c, s)| c.step != *s)
        {
            return None;
        }
        let mut blobs: Vec<Vec<u8>> = Vec::new();
        let mut points = Vec::new();
        // The end, and the nearest earlier step still in memory from where
        // the last steps can be built again. After a restore there may be
        // none: the end is stored all the same.
        let before = done.saturating_sub(self.keep());
        let earlier = (1..=before).rev().find(|&at| self.cache[at - 1].held);
        for at in earlier.into_iter().chain([done]) {
            let cached = self.cache.get(at - 1).filter(|c| c.held)?;
            let mut bodies = Vec::new();
            for (id, body) in &cached.bodies {
                if cached.links.contains_key(id) {
                    continue;
                }
                let bytes = body.to_bytes().ok()?;
                let index = blobs.iter().position(|b| *b == bytes).unwrap_or_else(|| {
                    blobs.push(bytes);
                    blobs.len() - 1
                });
                bodies.push((*id, index));
            }
            points.push(Point {
                steps: at,
                key: key(&steps[..at])?,
                bodies,
                links: cached.links.clone(),
            });
        }
        let header = Header {
            version: VERSION,
            application: application(),
            points,
            steps: self
                .cache
                .iter()
                .take(done)
                .map(|c| Done {
                    error: c
                        .error
                        .as_ref()
                        .map(|e| (format!("{:?}", e.kind), e.detail.clone())),
                    millis: c.time.as_millis().min(u128::from(u64::MAX)) as u64,
                    plane: c.plane.clone(),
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
        self.cache = steps
            .iter()
            .zip(header.steps)
            .take(done)
            .enumerate()
            .map(|(index, (step, was))| {
                // Between the stored points the links are only needed to
                // go on from one of them.
                let (bodies, links) = points.remove(&(index + 1)).unzip();
                Cached {
                    meetings: crate::bim::meetings(document, step.id),
                    plane: was.plane,
                    step: step.clone(),
                    held: bodies.is_some(),
                    bodies: bodies.unwrap_or_default(),
                    links: links.unwrap_or_default(),
                    error: was.error.and_then(|(kind, detail)| {
                        let kind = KINDS.into_iter().find(|k| format!("{k:?}") == kind)?;
                        Some(CoreError::new(kind, detail))
                    }),
                    time: Duration::from_millis(was.millis),
                }
            })
            .collect();
        Some(done)
    }
}
