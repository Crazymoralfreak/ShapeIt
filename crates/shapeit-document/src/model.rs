//! What a document is: a list of steps. Geometry is never stored as the
//! truth; it is rebuilt from the steps (see `regen`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shapeit_core::{Boolean, Primitive};

/// The schema of `document.json`. Raised whenever its meaning changes;
/// `file::migrate` brings older files up to it.
pub const SCHEMA: u32 = 1;

/// A step of the history. A body is known by the id of the step that made
/// it, so steps can refer to bodies made before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StepId(pub u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    /// Makes a new body.
    Primitive { primitive: Primitive, at: [f64; 3] },
    /// Changes `target`; the tools are used up unless `keep_tools`.
    Boolean {
        operation: Boolean,
        target: StepId,
        tools: Vec<StepId>,
        #[serde(default)]
        keep_tools: bool,
    },
    /// Moves bodies.
    Move {
        bodies: Vec<StepId>,
        offset: [f64; 3],
    },
    /// Turns bodies by `degrees` about the line through `about` along
    /// `axis` (right-hand rule).
    Rotate {
        bodies: Vec<StepId>,
        about: [f64; 3],
        axis: [f64; 3],
        degrees: f64,
    },
    /// Removes bodies.
    Delete { bodies: Vec<StepId> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    pub operation: Operation,
    /// Skipped when the model is rebuilt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
}

/// How a body is shown; kept apart from the steps so hiding one is not a
/// step of the history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyLook {
    /// Empty: the default name, "Body N".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Folder in the list of bodies; empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
}

/// Something a person can select and name in a selection set.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reference {
    Body { body: StepId },
    Face { body: StepId, face: usize },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub steps: Vec<Step>,
    #[serde(default)]
    pub looks: BTreeMap<StepId, BodyLook>,
    /// Named selection sets.
    #[serde(default)]
    pub selections: BTreeMap<String, Vec<Reference>>,
    next_id: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            looks: BTreeMap::new(),
            selections: BTreeMap::new(),
            next_id: 1,
        }
    }
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a step and returns its id.
    pub fn push(&mut self, operation: Operation) -> StepId {
        let id = StepId(self.next_id.max(1));
        self.next_id = id.0 + 1;
        self.steps.push(Step {
            id,
            operation,
            suppressed: false,
        });
        id
    }

    pub fn step(&self, id: StepId) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The name a body is shown with.
    pub fn body_name(&self, body: StepId) -> String {
        match self.looks.get(&body) {
            Some(look) if !look.name.is_empty() => look.name.clone(),
            _ => format!("Body {}", body.0),
        }
    }

    pub fn look_mut(&mut self, body: StepId) -> &mut BodyLook {
        self.looks.entry(body).or_default()
    }

    /// Makes `next_id` larger than every step id: a hand-edited or migrated
    /// file must not reuse an id.
    pub(crate) fn repair_ids(&mut self) {
        let largest = self.steps.iter().map(|s| s.id.0).max().unwrap_or(0);
        self.next_id = self.next_id.max(largest + 1);
    }
}
