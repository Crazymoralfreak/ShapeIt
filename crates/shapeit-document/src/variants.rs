//! Design variants (Д-36): branches of the history inside one document.
//! A variant is made from a step: it takes the history up to that step and
//! goes on on its own. Steps a variant shares with another are the same
//! steps — the run of equal step ids at the start — so a change to a shared
//! step made in one variant reaches the others when the variant is left.
//! Variables, requirements and versions belong to the document, not to a
//! variant.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::{CommandError, Spec, arg, optional};
use crate::model::{Document, Step, StepId};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variant {
    /// Unique in the document; never reused.
    pub id: u32,
    pub name: String,
    /// Its steps. For the active variant this is what they were when it
    /// was entered: the live steps are `Document::steps`.
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback: Option<StepId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VariantError {
    NotFound(u32),
    /// The step to branch from is not in the history.
    NoStep(StepId),
    /// The variant in use, or the last one, cannot be deleted.
    InUse,
}

impl std::fmt::Display for VariantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VariantError::NotFound(id) => write!(f, "there is no variant {id}"),
            VariantError::NoStep(id) => write!(f, "there is no step {}", id.0),
            VariantError::InUse => write!(f, "the variant in use cannot be deleted; switch first"),
        }
    }
}

/// Names variants are given in order: А, Б, В… in Russian, A, B, C… else.
fn letter(n: usize, russian: bool) -> String {
    const RU: [&str; 28] = [
        "А", "Б", "В", "Г", "Д", "Е", "Ж", "З", "И", "К", "Л", "М", "Н", "О", "П", "Р", "С", "Т",
        "У", "Ф", "Х", "Ц", "Ч", "Ш", "Щ", "Э", "Ю", "Я",
    ];
    if russian {
        RU.get(n)
            .map_or_else(|| format!("{}", n + 1), |s| (*s).to_owned())
    } else {
        u8::try_from(n).ok().filter(|n| *n < 26).map_or_else(
            || format!("{}", n + 1),
            |n| char::from(b'A' + n).to_string(),
        )
    }
}

/// Keys of an operation that hold step ids.
const REFERENCES: [&str; 7] = [
    "target", "tools", "bodies", "body", "sketch", "path", "sections",
];

fn remap_value(value: &mut Value, map: &std::collections::HashMap<u64, u64>) {
    match value {
        Value::Number(n) => {
            if let Some(new) = n.as_u64().and_then(|n| map.get(&n)) {
                *value = Value::from(*new);
            }
        }
        Value::String(text) => {
            // "b12" / "s12" in a command's arguments.
            if let Some((prefix, n)) = text.split_at_checked(1)
                && (prefix == "b" || prefix == "s")
                && let Some(new) = n.parse::<u64>().ok().and_then(|n| map.get(&n))
            {
                *text = format!("{prefix}{new}");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| remap_value(v, map)),
        _ => {}
    }
}

/// Gives a copied step its new id and points its references at the other
/// copies in `map` (old id → new id).
fn remap(step: &mut Step, map: &std::collections::HashMap<u64, u64>) {
    if let Some(new) = map.get(&step.id.0) {
        step.id = StepId(*new);
    }
    if let Ok(mut value) = serde_json::to_value(&step.operation) {
        // `{"Kind": {fields}}` or `{"kind": "...", fields}`.
        let mut fields: Vec<&mut serde_json::Map<String, Value>> = Vec::new();
        if let Value::Object(outer) = &mut value {
            let nested = outer.len() == 1 && outer.values().all(Value::is_object);
            if nested {
                fields.extend(outer.values_mut().filter_map(Value::as_object_mut));
            } else {
                fields.push(outer);
            }
        }
        for object in fields {
            for key in REFERENCES {
                if let Some(v) = object.get_mut(key)
                    && !v.is_object()
                {
                    remap_value(v, map);
                }
            }
        }
        if let Ok(operation) = serde_json::from_value(value) {
            step.operation = operation;
        }
    }
    if let Some(source) = &mut step.source
        && let Ok(mut value) = serde_json::to_value(&*source)
    {
        walk(&mut value, map);
        if let Ok(new) = serde_json::from_value(value) {
            *source = new;
        }
    }
}

/// Every reference-looking value under a command's arguments.
fn walk(value: &mut Value, map: &std::collections::HashMap<u64, u64>) {
    match value {
        Value::Object(object) => {
            for (key, v) in object.iter_mut() {
                if REFERENCES.contains(&key.as_str()) || matches!(v, Value::String(_)) {
                    remap_value(v, map);
                }
                if v.is_object() || v.is_array() {
                    walk(v, map);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| walk(v, map)),
        _ => {}
    }
}

/// How many steps at the start two histories share.
fn shared(a: &[Step], b: &[Step]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x.id == y.id).count()
}

impl Document {
    pub fn active_variant(&self) -> Option<&Variant> {
        self.variants.iter().find(|v| v.id == self.variant)
    }

    /// Carries changes the active variant made to shared steps into the
    /// other variants, and keeps its steps as the new reference.
    fn sync_variants(&mut self) {
        let Some(active) = self.variants.iter().position(|v| v.id == self.variant) else {
            return;
        };
        let entered = std::mem::take(&mut self.variants[active].steps);
        let now = self.steps.clone();
        for (i, other) in self.variants.iter_mut().enumerate() {
            if i == active {
                continue;
            }
            let k = shared(&entered, &other.steps);
            if k == 0 {
                continue;
            }
            // The last shared step still in the history, and everything up
            // to it, is the shared part now: edits, insertions and
            // deletions in it all carry over.
            let end = entered[..k]
                .iter()
                .rev()
                .find_map(|s| now.iter().position(|n| n.id == s.id));
            let mut steps = end.map_or_else(Vec::new, |e| now[..=e].to_vec());
            steps.extend_from_slice(&other.steps[k..]);
            other.steps = steps;
        }
        self.variants[active].steps = now;
        self.variants[active].rollback = self.rollback;
    }

    /// Makes a variant from step `from` (the whole history when `None`),
    /// switches to it and returns its id. The first variant also names the
    /// history so far.
    pub fn create_variant(
        &mut self,
        from: Option<StepId>,
        name: &str,
        russian: bool,
    ) -> Result<u32, VariantError> {
        let end = match from {
            Some(id) => {
                self.steps
                    .iter()
                    .position(|s| s.id == id)
                    .ok_or(VariantError::NoStep(id))?
                    + 1
            }
            None => self.steps.len(),
        };
        if self.variants.is_empty() {
            self.variants.push(Variant {
                id: 1,
                name: letter(0, russian),
                steps: self.steps.clone(),
                rollback: self.rollback,
            });
            self.variant = 1;
        }
        self.sync_variants();
        let id = self.variants.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        let name = if name.trim().is_empty() {
            letter(self.variants.len(), russian)
        } else {
            name.trim().to_owned()
        };
        // The steps after `from` come along as copies of their own, with
        // new ids, so changing them in one variant leaves the other alone.
        let mut steps = self.steps[..end].to_vec();
        let mut map = std::collections::HashMap::new();
        let tail: Vec<u64> = self.steps[end..].iter().map(|s| s.id.0).collect();
        for old in tail {
            let new = self.fresh_id().0;
            map.insert(old, new);
        }
        for step in &self.steps[end..] {
            let mut copy = step.clone();
            remap(&mut copy, &map);
            steps.push(copy);
        }
        self.variants.push(Variant {
            id,
            name,
            steps,
            rollback: None,
        });
        self.switch_variant(id)?;
        Ok(id)
    }

    pub fn switch_variant(&mut self, id: u32) -> Result<(), VariantError> {
        let target = self
            .variants
            .iter()
            .position(|v| v.id == id)
            .ok_or(VariantError::NotFound(id))?;
        if id == self.variant {
            return Ok(());
        }
        self.sync_variants();
        self.steps = self.variants[target].steps.clone();
        self.rollback = self.variants[target].rollback;
        self.variant = id;
        crate::variables::refresh(self);
        Ok(())
    }

    /// The document as it would be in variant `id`.
    pub fn variant_document(&self, id: u32) -> Result<Document, VariantError> {
        let mut d = self.clone();
        d.switch_variant(id)?;
        Ok(d)
    }

    pub fn delete_variant(&mut self, id: u32) -> Result<(), VariantError> {
        if !self.variants.iter().any(|v| v.id == id) {
            return Err(VariantError::NotFound(id));
        }
        if id == self.variant {
            return Err(VariantError::InUse);
        }
        self.sync_variants();
        self.variants.retain(|v| v.id != id);
        if self.variants.len() == 1 {
            // One left: it is just the history again.
            self.variants.clear();
            self.variant = 0;
        }
        Ok(())
    }

    pub fn rename_variant(&mut self, id: u32, name: &str) -> Result<(), VariantError> {
        let v = self
            .variants
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or(VariantError::NotFound(id))?;
        if !name.trim().is_empty() {
            name.trim().clone_into(&mut v.name);
        }
        Ok(())
    }

    /// Makes variant `id` the main one: first in the list.
    pub fn make_main_variant(&mut self, id: u32) -> Result<(), VariantError> {
        let i = self
            .variants
            .iter()
            .position(|v| v.id == id)
            .ok_or(VariantError::NotFound(id))?;
        let v = self.variants.remove(i);
        self.variants.insert(0, v);
        Ok(())
    }

    /// Copies step `step` of the active variant to the end of variant
    /// `to`, as a new step. Its references to steps `to` does not have
    /// show up there as a step error, to be pointed elsewhere.
    pub fn copy_step_to_variant(&mut self, step: StepId, to: u32) -> Result<StepId, VariantError> {
        let source = self.step(step).cloned().ok_or(VariantError::NoStep(step))?;
        if !self.variants.iter().any(|v| v.id == to) {
            return Err(VariantError::NotFound(to));
        }
        if to == self.variant {
            let id = self.push_from(source.operation, source.source.clone());
            return Ok(id);
        }
        self.sync_variants();
        let id = self.fresh_id();
        let mut copy = source;
        copy.id = id;
        copy.suppressed = false;
        if let Some(v) = self.variants.iter_mut().find(|v| v.id == to) {
            v.steps.push(copy);
        }
        Ok(id)
    }
}

pub const SPECS: &[Spec] = &[
    Spec {
        name: "variant.create",
        summary: "Makes a design variant from step `from` (default: the whole history) and switches to it. Shared steps stay shared; what comes after differs.",
        args: &[
            optional("from", "step", "", "null"),
            optional("name", "text", "", "\"\""),
        ],
    },
    Spec {
        name: "variant.switch",
        summary: "Switches to variant `id`.",
        args: &[arg("id", "integer", "")],
    },
    Spec {
        name: "variant.delete",
        summary: "Deletes variant `id`; not the one in use.",
        args: &[arg("id", "integer", "")],
    },
    Spec {
        name: "variant.rename",
        summary: "Renames variant `id`.",
        args: &[arg("id", "integer", ""), arg("name", "text", "")],
    },
    Spec {
        name: "variant.main",
        summary: "Makes variant `id` the main one.",
        args: &[arg("id", "integer", "")],
    },
    Spec {
        name: "variant.copy_step",
        summary: "Copies step `step` of the variant in use to the end of variant `to`.",
        args: &[arg("step", "step", ""), arg("to", "integer", "")],
    },
];

pub fn is_variant_command(name: &str) -> bool {
    name.starts_with("variant.")
}

fn step_arg(args: &Value, key: &str) -> Option<StepId> {
    let v = args.get(key)?;
    v.as_u64()
        .or_else(|| v.as_str()?.trim_start_matches(['s', 'b']).parse().ok())
        .map(StepId)
}

/// Runs a variant command; returns the variant's id (or the copied step's).
pub fn change(document: &mut Document, name: &str, args: &Value) -> Result<u64, CommandError> {
    let wrong = |e: VariantError| CommandError::new("bad_variant", e.to_string());
    let id = || {
        args.get("id")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| CommandError::new("missing_argument", format!("{name} needs `id`")))
    };
    let text = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("");
    match name {
        "variant.create" => document
            .create_variant(step_arg(args, "from"), text("name"), false)
            .map(u64::from)
            .map_err(wrong),
        "variant.switch" => document.switch_variant(id()?).map(|()| 0).map_err(wrong),
        "variant.delete" => document.delete_variant(id()?).map(|()| 0).map_err(wrong),
        "variant.rename" => document
            .rename_variant(id()?, text("name"))
            .map(|()| 0)
            .map_err(wrong),
        "variant.main" => document.make_main_variant(id()?).map(|()| 0).map_err(wrong),
        "variant.copy_step" => {
            let step = step_arg(args, "step")
                .ok_or_else(|| CommandError::new("missing_argument", "needs `step`"))?;
            let to = args
                .get("to")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| CommandError::new("missing_argument", "needs `to`"))?;
            document
                .copy_step_to_variant(step, to)
                .map(|s| s.0)
                .map_err(wrong)
        }
        _ => Err(CommandError::new("unknown_command", name.to_owned())),
    }
}
