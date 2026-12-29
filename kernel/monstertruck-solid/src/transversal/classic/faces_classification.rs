//! Classic (0.3.2) per-face and/or/unknown classification.
//!
//! Ported verbatim from the published 0.3.2 crate's
//! `transversal::faces_classification`. Kept private to the classic subtree so
//! it binds to the classic [`ShapesOpStatus`] (the crate-level
//! `faces_classification` binds to the loops-store status of the same
//! name, a distinct type).

use super::loops_store::ShapesOpStatus;
use monstertruck_topology::*;
use rustc_hash::FxHashMap as HashMap;

#[derive(Clone, Debug)]
pub(super) struct FacesClassification<P, C, S> {
    shell: Shell<P, C, S>,
    status: HashMap<FaceId<S>, ShapesOpStatus>,
}

impl<P, C, S> Default for FacesClassification<P, C, S> {
    fn default() -> Self {
        Self {
            shell: Default::default(),
            status: HashMap::default(),
        }
    }
}

impl<P, C, S> FacesClassification<P, C, S> {
    pub(super) fn push(&mut self, face: Face<P, C, S>, status: ShapesOpStatus) {
        self.status.insert(face.id(), status);
        self.shell.push(face);
    }

    pub(super) fn and_or_unknown(&self) -> [Shell<P, C, S>; 3] {
        let [mut and, mut or, mut unknown] = <[Shell<P, C, S>; 3]>::default();
        for face in &self.shell {
            match self.status.get(&face.id()) {
                Some(ShapesOpStatus::And) => and.push(face.clone()),
                Some(ShapesOpStatus::Or) => or.push(face.clone()),
                Some(ShapesOpStatus::Unknown) | None => unknown.push(face.clone()),
            }
        }
        [and, or, unknown]
    }

    pub(super) fn integrate_by_component(&mut self) {
        let [and, or, unknown] = self.and_or_unknown();
        let and_boundary = and.extract_boundaries();
        let or_boundary = or.extract_boundaries();
        let components = unknown.connected_components();
        for comp in components {
            let boundary = comp.extract_boundaries();
            // A closed component has no edge to tell its side by.
            let Some(first) = boundary.iter().flatten().next().map(|edge| edge.id()) else {
                continue;
            };
            if and_boundary
                .iter()
                .flatten()
                .any(|edge| edge.id() == first)
            {
                comp.iter().for_each(|face| {
                    self.status.insert(face.id(), ShapesOpStatus::And);
                })
            } else if or_boundary
                .iter()
                .flatten()
                .any(|edge| edge.id() == first)
            {
                comp.iter().for_each(|face| {
                    self.status.insert(face.id(), ShapesOpStatus::Or);
                })
            }
        }
    }
}
