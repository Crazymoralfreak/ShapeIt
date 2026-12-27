//! A proposal: changes made by the chat or an outside MCP client to a copy
//! of the document, which the person accepts as one step of undo, or
//! rejects. Until then the document itself does not change.
//!
//! Every command only adds steps to the history, so a proposal is kept as
//! the commands that made it. If the document changes under it, the
//! proposal is stale; it can be played again on the new document, with the
//! bodies it made itself renamed to their new ids.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::{self, CommandError, Part, body_id, parse_ref};
use crate::{Document, Editor, Operation, StepId};

/// Who made a proposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Author {
    /// The chat panel of the window.
    Chat,
    /// An MCP client outside the window, by the name it gave.
    External(String),
    /// Another design variant, shown for comparison: accepting it
    /// switches to it.
    Variant(String),
}

/// One command of a proposal and the step it added.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub command: String,
    pub arguments: Value,
    /// The step the command added to `Proposal::document`, or changed.
    pub step: StepId,
    /// What the command reported (see `commands::Command::details`).
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub details: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub author: Author,
    /// The document the proposal was made on.
    pub base: Document,
    /// The base with the proposed changes.
    pub document: Document,
    pub changes: Vec<Change>,
}

/// Why a proposal could not be played again on a changed document.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayError {
    /// The change that failed, counted from 0.
    pub change: usize,
    pub error: CommandError,
}

/// Why a proposal was not accepted.
#[derive(Clone, Debug, PartialEq)]
pub enum AcceptError {
    /// The document changed since the proposal was made; play it again.
    Stale,
    /// The proposal changes nothing.
    Empty,
}

impl Proposal {
    pub fn new(base: Document, author: Author) -> Self {
        Self {
            author,
            document: base.clone(),
            base,
            changes: Vec::new(),
        }
    }

    /// Runs command `name` on the proposal's document.
    pub fn run(&mut self, name: &str, arguments: &Value) -> Result<StepId, CommandError> {
        if crate::variants::is_variant_command(name) {
            let id = crate::variants::change(&mut self.document, name, arguments)?;
            self.changes.push(Change {
                command: name.to_owned(),
                arguments: arguments.clone(),
                step: StepId(0),
                details: serde_json::json!({ "variant": id }),
            });
            return Ok(StepId(0));
        }
        if crate::requirements::is_requirement_command(name) {
            crate::requirements::change(&mut self.document, name, arguments)?;
            self.changes.push(Change {
                command: name.to_owned(),
                arguments: arguments.clone(),
                step: StepId(0),
                details: Value::Null,
            });
            return Ok(StepId(0));
        }
        if crate::variables::is_variable_command(name) {
            let changed = crate::variables::change(&mut self.document, name, arguments)?;
            let step = changed.first().copied().unwrap_or(StepId(0));
            self.changes.push(Change {
                command: name.to_owned(),
                arguments: arguments.clone(),
                step,
                details: serde_json::json!({ "remade": changed.iter().map(|s| format!("b{}", s.0)).collect::<Vec<_>>() }),
            });
            return Ok(step);
        }
        let command = commands::command(&self.document, name, arguments)?;
        // A body it names must still be there at the end of the history.
        let alive = alive(&self.document);
        if let Some(gone) = uses(&command.operation)
            .into_iter()
            .find(|b| !alive.contains(b))
        {
            return Err(CommandError::new(
                "missing_body",
                format!("{} is not there any more", body_id(gone)),
            ));
        }
        let details = command.details.clone();
        let step = commands::apply(&mut self.document, command);
        self.changes.push(Change {
            command: name.to_owned(),
            arguments: arguments.clone(),
            step,
            details,
        });
        Ok(step)
    }

    /// Takes back the last change. Returns false if there was none.
    pub fn undo(&mut self) -> bool {
        if self.changes.pop().is_none() {
            return false;
        }
        // Played again from the base, the rest get the same ids as before.
        let mut again = Proposal::new(self.base.clone(), self.author.clone());
        for change in &self.changes {
            if again.run(&change.command, &change.arguments).is_err() {
                return false;
            }
        }
        *self = again;
        true
    }

    /// Whether `current` is no longer the document the proposal was made on.
    pub fn is_stale(&self, current: &Document) -> bool {
        *current != self.base
    }

    /// The same commands, played on `current`. Bodies the proposal made
    /// itself get new ids there, and later commands follow them.
    pub fn replay(&self, current: &Document) -> Result<Proposal, ReplayError> {
        let mut out = Proposal::new(current.clone(), self.author.clone());
        let mut renamed: BTreeMap<StepId, StepId> = BTreeMap::new();
        for (index, change) in self.changes.iter().enumerate() {
            let arguments = rename(&change.arguments, &renamed);
            let step = out
                .run(&change.command, &arguments)
                .map_err(|error| ReplayError {
                    change: index,
                    error,
                })?;
            renamed.insert(change.step, step);
        }
        Ok(out)
    }

    /// Makes the proposal part of the document as one step of undo called
    /// `label`.
    pub fn accept(&self, editor: &mut Editor, label: &str) -> Result<(), AcceptError> {
        if self.changes.is_empty() {
            return Err(AcceptError::Empty);
        }
        if self.is_stale(editor.document()) {
            return Err(AcceptError::Stale);
        }
        let document = self.document.clone();
        editor.change(label, move |d| *d = document);
        Ok(())
    }

    /// A one-line list of the changes, such as "box, box, subtract".
    pub fn summary(&self) -> String {
        self.document
            .steps
            .iter()
            .filter(|s| self.changes.iter().any(|c| c.step == s.id))
            .filter(|s| self.base.step(s.id) != Some(*s))
            .map(|s| commands::label(&s.operation))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The bodies there are at the end of `document`'s history.
pub fn alive(document: &Document) -> BTreeSet<StepId> {
    let mut out = BTreeSet::new();
    for step in document.steps.iter().filter(|s| !s.suppressed) {
        let (made, _, removed) = commands::effect(&step.operation, step.id);
        out.extend(made);
        for body in removed {
            out.remove(&body);
        }
    }
    out
}

/// Every body `operation` names.
fn uses(operation: &Operation) -> Vec<StepId> {
    match operation {
        Operation::Mate { bodies, mates } => bodies
            .iter()
            .copied()
            .chain(mates.iter().map(|m| m.to))
            .collect(),
        Operation::Opening { wall, .. } => vec![*wall],
        Operation::Route { .. }
        | Operation::Wall { .. }
        | Operation::Subd { .. }
        | Operation::Slab { .. }
        | Operation::Roof { .. }
        | Operation::Stair { .. } => Vec::new(),
        Operation::Primitive { .. }
        | Operation::Part { .. }
        | Operation::Frame { .. }
        | Operation::Import { .. }
        | Operation::Fixed { .. }
        | Operation::Enclosure { .. }
        | Operation::SheetBase { .. }
        | Operation::Scan { .. }
        | Operation::Blank { .. }
        | Operation::Script { .. }
        | Operation::Sketch { .. }
        | Operation::SpaceSketch { .. }
        | Operation::Plane { .. }
        | Operation::Axis { .. } => Vec::new(),
        Operation::Boolean { target, tools, .. } => std::iter::once(*target)
            .chain(tools.iter().copied())
            .collect(),
        Operation::Move { bodies, .. }
        | Operation::Rotate { bodies, .. }
        | Operation::Scale { bodies, .. }
        | Operation::Delete { bodies } => bodies.clone(),
        Operation::Copy { body, .. } | Operation::Split { body, .. } => vec![*body],
        Operation::Extrude { target, .. }
        | Operation::Revolve { target, .. }
        | Operation::Sweep { target, .. }
        | Operation::Loft { target, .. } => target.iter().copied().collect(),
        Operation::Fillet { body, .. }
        | Operation::Shell { body, .. }
        | Operation::Process { body, .. }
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
        | Operation::Flange { body, .. }
        | Operation::Fold { body, .. }
        | Operation::SheetCut { body, .. } => vec![*body],
    }
}

/// `value` with every id of a body in `renamed` changed to its new id,
/// keeping the part: "b5.f2" becomes "b9.f2".
fn rename(value: &Value, renamed: &BTreeMap<StepId, StepId>) -> Value {
    match value {
        Value::String(text)
            if text.starts_with('s')
                && text[1..]
                    .parse::<u64>()
                    .is_ok_and(|n| renamed.contains_key(&StepId(n))) =>
        {
            let n = text[1..].parse::<u64>().unwrap_or(0);
            Value::String(format!("s{}", renamed[&StepId(n)].0))
        }
        Value::String(text) => match parse_ref(text) {
            Some((id, part)) if renamed.contains_key(&id) => {
                let new = body_id(renamed[&id]);
                Value::String(match part {
                    Part::Body => new,
                    Part::Face(k) => format!("{new}.f{k}"),
                    Part::Edge(k) => format!("{new}.e{k}"),
                    Part::Vertex(k) => format!("{new}.v{k}"),
                })
            }
            _ => value.clone(),
        },
        Value::Array(items) => Value::Array(items.iter().map(|v| rename(v, renamed)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), rename(v, renamed)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;

    fn with_a_box() -> Editor {
        let mut editor = Editor::new(Document::new());
        editor.change("box", |d| {
            d.push(commands::operation(d, "model.box", &json!({"size": [10, 10, 10]})).unwrap())
        });
        editor
    }

    #[test]
    fn a_proposal_is_accepted_as_one_step_and_the_document_waits_for_it() {
        let mut editor = with_a_box();
        let before = editor.document().clone();
        let mut proposal = Proposal::new(before.clone(), Author::Chat);
        let tool = proposal
            .run("model.cylinder", &json!({"radius": 2, "height": 20}))
            .unwrap();
        proposal
            .run(
                "model.subtract",
                &json!({"target": "b1", "tools": [body_id(tool)]}),
            )
            .unwrap();
        assert_eq!(editor.document(), &before);
        assert_eq!(proposal.summary(), "cylinder, subtract");

        proposal.accept(&mut editor, "Chat: hole").unwrap();
        assert_eq!(editor.document().steps.len(), 3);
        assert_eq!(editor.undo().as_deref(), Some("Chat: hole"));
        assert_eq!(editor.document(), &before);
    }

    #[test]
    fn a_stale_proposal_is_played_again_with_its_own_bodies_renamed() {
        let mut editor = with_a_box();
        let mut proposal = Proposal::new(editor.document().clone(), Author::External("x".into()));
        let tool = proposal
            .run("model.cylinder", &json!({"radius": 2, "height": 20}))
            .unwrap();
        proposal
            .run(
                "model.subtract",
                &json!({"target": "b1", "tools": [body_id(tool)]}),
            )
            .unwrap();

        // Meanwhile the person adds a sphere: ids move on.
        editor.change("sphere", |d| {
            d.push(commands::operation(d, "model.sphere", &json!({"radius": 3})).unwrap())
        });
        assert!(proposal.is_stale(editor.document()));
        assert_eq!(proposal.accept(&mut editor, "x"), Err(AcceptError::Stale));

        let again = proposal.replay(editor.document()).unwrap();
        assert!(!again.is_stale(editor.document()));
        let cylinder = again.changes[0].step;
        assert_ne!(cylinder, tool);
        assert_eq!(
            again.changes[1].arguments,
            json!({"target": "b1", "tools": [body_id(cylinder)]})
        );
        again.accept(&mut editor, "x").unwrap();
        assert_eq!(editor.document().steps.len(), 4);
    }

    #[test]
    fn a_proposal_that_cannot_be_played_again_says_which_change_failed() {
        let mut editor = with_a_box();
        let mut proposal = Proposal::new(editor.document().clone(), Author::Chat);
        proposal
            .run("model.move", &json!({"bodies": "b1", "offset": [5, 0, 0]}))
            .unwrap();
        // The person deletes the box the proposal moves.
        editor.change("delete", |d| {
            d.push(commands::operation(d, "edit.delete", &json!({"bodies": "b1"})).unwrap())
        });
        let error = proposal.replay(editor.document()).unwrap_err();
        assert_eq!(error.change, 0);
    }

    #[test]
    fn undo_inside_a_proposal_and_an_empty_one() {
        let mut editor = with_a_box();
        let mut proposal = Proposal::new(editor.document().clone(), Author::Chat);
        assert_eq!(proposal.accept(&mut editor, "x"), Err(AcceptError::Empty));
        proposal.run("model.sphere", &json!({"radius": 1})).unwrap();
        assert!(proposal.undo());
        assert_eq!(proposal.document, proposal.base);
        assert!(!proposal.undo());
    }

    #[test]
    fn ids_inside_arguments_are_renamed_with_their_parts() {
        let renamed = BTreeMap::from([(StepId(5), StepId(9))]);
        assert_eq!(
            rename(
                &json!({"a": "b5.f2", "b": ["b5", "b1.e3", "b5.v0"], "n": 5, "s": "box"}),
                &renamed
            ),
            json!({"a": "b9.f2", "b": ["b9", "b1.e3", "b9.v0"], "n": 5, "s": "box"})
        );
    }
}
