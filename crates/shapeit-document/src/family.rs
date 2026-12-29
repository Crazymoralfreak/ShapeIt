//! Which body belongs to which: a child goes along when its parent is
//! moved, turned, scaled or mated. The link is kept with how a body is
//! shown, not in the history: a step names every body it moved, so linking
//! or parting bodies later changes nothing already made.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Document, Operation, StepId};

impl Document {
    /// The parent of each body that has one, both in the model as it is
    /// built now. The children of a body joined into another go to that
    /// one; those of a body that is gone, to its own parent.
    pub fn parents(&self) -> BTreeMap<StepId, StepId> {
        let mut parents = BTreeMap::new();
        if !self.looks.values().any(|l| l.parent.is_some()) {
            return parents;
        }
        let built = self.built_until().unwrap_or(self.steps.len());
        let (mut living, mut joined) = (BTreeSet::new(), BTreeMap::new());
        for step in self.steps[..built].iter().filter(|s| !s.suppressed) {
            let (made, _, gone) = crate::commands::effect(&step.operation, step.id);
            living.extend(made);
            for id in gone {
                living.remove(&id);
                if let Operation::Boolean { target, .. } = &step.operation {
                    joined.insert(id, *target);
                }
            }
        }
        for (&child, look) in &self.looks {
            if !living.contains(&child) {
                continue;
            }
            let mut next = look.parent;
            let mut seen = BTreeSet::from([child]);
            while let Some(id) = next.filter(|id| seen.insert(*id)) {
                if living.contains(&id) {
                    // Joining bodies can close a ring; its last link is left out.
                    if !above(&parents, id).any(|a| a == child) {
                        parents.insert(child, id);
                    }
                    break;
                }
                next = joined
                    .get(&id)
                    .copied()
                    .or_else(|| self.looks.get(&id).and_then(|l| l.parent));
            }
        }
        parents
    }

    /// `bodies` and all that goes along with them: their children and the
    /// children of those. One fixed in place or frozen stays, and its own
    /// children with it.
    pub fn family(&self, bodies: &[StepId]) -> Vec<StepId> {
        let parents = self.parents();
        let mut all: Vec<StepId> = Vec::new();
        for &body in bodies {
            if !all.contains(&body) {
                all.push(body);
            }
        }
        let mut at = 0;
        while let Some(&body) = all.get(at) {
            at += 1;
            for (&child, _) in parents.iter().filter(|(_, p)| **p == body) {
                let stays = self.looks.get(&child).is_some_and(|l| l.pinned || l.frozen);
                if !stays && !all.contains(&child) {
                    all.push(child);
                }
            }
        }
        all
    }

    /// Makes `child` go along with `parent`, or with nothing. Refused when
    /// `parent` already goes along with `child`.
    pub fn set_parent(&mut self, child: StepId, parent: Option<StepId>) -> bool {
        if let Some(parent) = parent
            && (parent == child || above(&self.parents(), parent).any(|a| a == child))
        {
            return false;
        }
        if parent.is_some() || self.looks.contains_key(&child) {
            self.look_mut(child).parent = parent;
        }
        true
    }
}

/// The parent of `id`, the parent of that, and so on.
fn above(parents: &BTreeMap<StepId, StepId>, id: StepId) -> impl Iterator<Item = StepId> + '_ {
    std::iter::successors(parents.get(&id).copied(), |id| parents.get(id).copied())
}

/// The bodies a step that carries bodies about takes along.
pub(crate) fn carried(operation: &mut Operation) -> Option<&mut Vec<StepId>> {
    match operation {
        Operation::Move { bodies, .. }
        | Operation::Rotate { bodies, .. }
        | Operation::Scale { bodies, .. }
        | Operation::Mate { bodies, .. } => Some(bodies),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::commands::{apply, body_id, command};

    fn run(d: &mut Document, name: &str, args: serde_json::Value) -> StepId {
        let c = command(d, name, &args).unwrap();
        apply(d, c)
    }

    fn boxes(d: &mut Document, n: usize) -> Vec<StepId> {
        (0..n)
            .map(|i| {
                run(
                    d,
                    "model.box",
                    json!({"size": [5, 5, 5], "at": [i * 10, 0, 0]}),
                )
            })
            .collect()
    }

    fn places(d: &Document) -> BTreeMap<StepId, [f64; 3]> {
        let mut model = crate::Model::new();
        model.rebuild_all(d);
        assert!(model.errors().is_empty(), "{:?}", model.errors());
        let bodies = model.bodies();
        bodies
            .iter()
            .map(|(id, b)| (*id, b.bounding_box().0.map(f64::round)))
            .collect()
    }

    #[test]
    fn children_go_along_with_their_parent() {
        let mut d = Document::new();
        let b = boxes(&mut d, 5);
        assert!(d.set_parent(b[1], Some(b[0])));
        assert!(d.set_parent(b[2], Some(b[1])));
        assert!(d.set_parent(b[3], Some(b[0])));
        d.look_mut(b[3]).pinned = true;
        let before = places(&d);
        run(
            &mut d,
            "model.move",
            json!({"bodies": [body_id(b[0])], "offset": [0, 0, 100]}),
        );
        let after = places(&d);
        let up = |i: usize| after[&b[i]][2] - before[&b[i]][2];
        assert_eq!([0, 1, 2, 3, 4].map(up), [100.0, 100.0, 100.0, 0.0, 0.0]);
        // The child moved by itself leaves the parent where it is.
        run(
            &mut d,
            "model.move",
            json!({"bodies": [body_id(b[1])], "offset": [0, 50, 0]}),
        );
        let last = places(&d);
        let along = |i: usize| last[&b[i]][1] - after[&b[i]][1];
        assert_eq!([0, 1, 2].map(along), [0.0, 50.0, 50.0]);
        // Turned and scaled about the same point as the parent.
        for (name, more) in [
            ("model.rotate", json!({"degrees": 90, "axis": [0, 0, 1]})),
            ("model.scale", json!({"factor": 2})),
        ] {
            let mut args = more;
            args["bodies"] = json!([body_id(b[0])]);
            run(&mut d, name, args);
            let (Operation::Rotate { bodies, .. } | Operation::Scale { bodies, .. }) =
                &d.steps.last().unwrap().operation
            else {
                panic!("{name}")
            };
            assert_eq!(*bodies, [b[0], b[1], b[2]], "{name}");
        }
    }

    #[test]
    fn no_body_goes_along_with_its_own_child() {
        let mut d = Document::new();
        let b = boxes(&mut d, 3);
        assert!(!d.set_parent(b[0], Some(b[0])));
        assert!(d.set_parent(b[1], Some(b[0])));
        assert!(d.set_parent(b[2], Some(b[1])));
        assert!(!d.set_parent(b[0], Some(b[2])));
        // Parted, it may.
        assert!(d.set_parent(b[1], None));
        assert!(d.set_parent(b[0], Some(b[2])));
    }

    #[test]
    fn the_children_of_a_body_that_is_gone_find_another_parent() {
        let mut d = Document::new();
        let b = boxes(&mut d, 5);
        d.set_parent(b[1], Some(b[0]));
        d.set_parent(b[2], Some(b[1]));
        d.set_parent(b[4], Some(b[3]));
        // Deleted: to its parent. Joined: to what it was joined into.
        run(&mut d, "edit.delete", json!({"bodies": [body_id(b[1])]}));
        run(
            &mut d,
            "model.union",
            json!({"target": body_id(b[0]), "tools": [body_id(b[3])]}),
        );
        let parents = d.parents();
        assert_eq!(parents, BTreeMap::from([(b[2], b[0]), (b[4], b[0])]));
    }

    #[test]
    fn bodies_joined_into_a_ring_still_have_a_first_one() {
        let mut d = Document::new();
        let b = boxes(&mut d, 3);
        // C under A under B; B joined into C.
        d.set_parent(b[2], Some(b[0]));
        d.set_parent(b[0], Some(b[1]));
        run(
            &mut d,
            "model.union",
            json!({"target": body_id(b[2]), "tools": [body_id(b[1])]}),
        );
        assert_eq!(d.parents().len(), 1);
        assert_eq!(d.family(&[b[0], b[2]]).len(), 2);
    }

    #[test]
    fn a_variable_changed_later_does_not_add_to_a_move_made_before() {
        let mut d = Document::new();
        let b = boxes(&mut d, 1);
        d.set_variable("lift", "10", None).unwrap();
        let step = run(
            &mut d,
            "model.move",
            json!({"bodies": [body_id(b[0])], "offset": [0, 0, "lift"]}),
        );
        let late = run(&mut d, "model.box", json!({"size": [5, 5, 5]}));
        d.set_parent(late, Some(b[0]));
        d.set_variable("lift", "20", None).unwrap();
        let Operation::Move { bodies, offset } = &d.step(step).unwrap().operation else {
            panic!()
        };
        assert_eq!((bodies.as_slice(), offset[2]), ([b[0]].as_slice(), 20.0));
    }
}
