//! Variables of a document (plan phase 5): named expressions such as
//! `wall = 2` or `width = 40 + 2*wall`, in millimetres for lengths and
//! degrees for angles. A command argument that is a number may be written
//! as an expression with them; the step then keeps the command it came
//! from, and when a variable changes the step is made again from it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::{CommandError, Spec, arg, optional};
use crate::model::{Document, Operation};

/// One variable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    /// What it is: a number or an expression of variables above it.
    pub expression: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// The command a step was made from, kept when an argument is an
/// expression with variables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub command: String,
    pub args: Value,
}

/// Names an expression can use for something else.
const TAKEN: &[&str] = &[
    "sqrt", "abs", "sin", "cos", "tan", "round", "floor", "ceil", "min", "max", "pi",
];

/// Why a name cannot be a variable's; `None` when it can.
pub fn bad_name(name: &str) -> Option<&'static str> {
    let Some(first) = name.chars().next() else {
        return Some("a variable needs a name");
    };
    if !(first.is_alphabetic() || first == '_') {
        return Some("a name starts with a letter or _");
    }
    if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Some("a name has only letters, digits and _");
    }
    if TAKEN.contains(&name.to_lowercase().as_str()) {
        return Some("this name is a function or a constant");
    }
    // b1, s2, d3, c4 and f5 are ids of bodies, sketches, datums, items and
    // faces.
    let mut rest = name.chars();
    if rest.next().is_some_and(|c| "bsdcf".contains(c))
        && name.len() > 1
        && rest.all(|c| c.is_ascii_digit())
    {
        return Some("this looks like an id such as b1");
    }
    None
}

/// The values of the variables in order, each seeing those above it, and
/// why the ones without a value have none.
pub fn values(document: &Document) -> (BTreeMap<String, f64>, BTreeMap<String, String>) {
    let mut known = BTreeMap::new();
    let mut wrong = BTreeMap::new();
    for v in &document.variables {
        let found = known.clone();
        match shapeit_numbers::evaluate(&v.expression, &|n| found.get(n).copied()) {
            Ok(value) => {
                known.insert(v.name.clone(), value);
            }
            Err(e) => {
                wrong.insert(v.name.clone(), e.to_string());
            }
        }
    }
    (known, wrong)
}

/// `args` with every number written as text worked out with the
/// variables, and whether any was. Plain numbers in text ("12,5") are
/// left for the command to read.
pub fn resolve(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<(Value, bool), CommandError> {
    let (known, wrong) = values(document);
    let mut out = args.clone();
    let mut bound = false;
    let Some(object) = out.as_object_mut() else {
        return Ok((out, false));
    };
    let mut work = |name: &str, value: &mut Value| -> Result<(), CommandError> {
        let Some(text) = value.as_str() else {
            return Ok(());
        };
        // A plain number or arithmetic without names: just its value.
        if let Ok(number) = shapeit_numbers::evaluate_plain(text) {
            *value = serde_json::json!(number);
            return Ok(());
        }
        match shapeit_numbers::evaluate(text, &|n| known.get(n).copied()) {
            Ok(number) => {
                *value = serde_json::json!(number);
                bound = true;
                Ok(())
            }
            Err(e) => {
                let why = match &e {
                    shapeit_numbers::ExpressionError::Unknown(n) => match wrong.get(n) {
                        Some(inner) => format!("variable {n} has no value: {inner}"),
                        None => format!("there is no variable {n}"),
                    },
                    other => other.to_string(),
                };
                Err(CommandError::new(
                    "bad_expression",
                    format!("`{name}`: {text}: {why}"),
                ))
            }
        }
    };
    for arg in spec.args {
        let Some(value) = object.get_mut(arg.name) else {
            continue;
        };
        match arg.kind {
            "number" => work(arg.name, value)?,
            "integer" => {
                work(arg.name, value)?;
                // A count from an expression: the nearest whole number.
                if let Some(n) = value.as_f64()
                    && n.fract() != 0.0
                    && (n.round() - n).abs() < 1e-9
                {
                    *value = serde_json::json!(n.round());
                }
                if let Some(n) = value.as_f64()
                    && n.fract() == 0.0
                    && (0.0..9.0e15).contains(&n)
                {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let whole = n as u64;
                    *value = serde_json::json!(whole);
                }
            }
            "vector" => {
                if let Some(items) = value.as_array_mut() {
                    for item in items {
                        work(arg.name, item)?;
                    }
                }
            }
            "values" => {
                if let Some(items) = value.as_object_mut() {
                    for item in items.values_mut() {
                        work(arg.name, item)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok((out, bound))
}

/// Makes each step that keeps its command again from it, with the
/// variables as they are now. A step whose command no longer works keeps
/// its operation and says why in `binding_error`.
pub fn refresh(document: &mut Document) {
    refresh_sketches(document);
    let snapshot = document.clone();
    for step in &mut document.steps {
        let Some(source) = &step.source else {
            // A sketch keeps its own expressions, seen to above.
            if !matches!(step.operation, Operation::Sketch { .. }) {
                step.binding_error = None;
            }
            continue;
        };
        // A blank is made again from the copy the step keeps, not from the
        // user's folder: the file may be gone, or be this very document.
        if source.command == crate::blanks::BLANK {
            match crate::blanks::refreshed(&snapshot, &step.operation, &source.args) {
                Ok(operation) => {
                    step.operation = operation;
                    step.binding_error = None;
                }
                Err(e) => step.binding_error = Some(e.message),
            }
            continue;
        }
        match crate::commands::command(&snapshot, &source.command, &source.args) {
            Ok(mut c) => {
                // The step takes along what it took when it was made, not
                // what has been linked since.
                if let Some(now) = crate::family::carried(&mut c.operation)
                    && let Some(then) = crate::family::carried(&mut step.operation)
                {
                    now.clone_from(then);
                }
                step.operation = c.operation;
                step.binding_error = None;
            }
            Err(e) => step.binding_error = Some(e.message),
        }
    }
}

/// How a variable change can go wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VariableError {
    BadName(String, &'static str),
    /// Another variable has this name.
    Taken(String),
    NotFound(String),
    /// The expression has no value now.
    NoValue(String, String),
}

impl std::fmt::Display for VariableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VariableError::BadName(n, why) => write!(f, "{n}: {why}"),
            VariableError::Taken(n) => write!(f, "there is already a variable {n}"),
            VariableError::NotFound(n) => write!(f, "there is no variable {n}"),
            VariableError::NoValue(n, why) => write!(f, "{n}: {why}"),
        }
    }
}

impl Document {
    /// Sets variable `name` to `expression`, adding it at the end when
    /// there is none, and remakes the steps that use variables.
    pub fn set_variable(
        &mut self,
        name: &str,
        expression: &str,
        comment: Option<&str>,
    ) -> Result<(), VariableError> {
        let name = name.trim();
        if let Some(why) = bad_name(name) {
            return Err(VariableError::BadName(name.to_owned(), why));
        }
        let mut next = self.clone();
        match next.variables.iter_mut().find(|v| v.name == name) {
            Some(v) => {
                v.expression = expression.trim().to_owned();
                if let Some(c) = comment {
                    v.comment = c.to_owned();
                }
            }
            None => next.variables.push(Variable {
                name: name.to_owned(),
                expression: expression.trim().to_owned(),
                comment: comment.unwrap_or_default().to_owned(),
            }),
        }
        if let Some(why) = values(&next).1.get(name) {
            return Err(VariableError::NoValue(name.to_owned(), why.clone()));
        }
        refresh(&mut next);
        *self = next;
        Ok(())
    }

    /// Renames a variable, and the name in other variables and in the
    /// steps that use it.
    pub fn rename_variable(&mut self, old: &str, new: &str) -> Result<(), VariableError> {
        let new = new.trim();
        if let Some(why) = bad_name(new) {
            return Err(VariableError::BadName(new.to_owned(), why));
        }
        if old != new && self.variables.iter().any(|v| v.name == new) {
            return Err(VariableError::Taken(new.to_owned()));
        }
        if !self.variables.iter().any(|v| v.name == old) {
            return Err(VariableError::NotFound(old.to_owned()));
        }
        for v in &mut self.variables {
            if v.name == old {
                v.name = new.to_owned();
            }
            v.expression = rename_in(&v.expression, old, new);
        }
        for step in &mut self.steps {
            if let Some(source) = &mut step.source {
                rename_value(&mut source.args, old, new);
            }
            if let Operation::Sketch { sketch } = &mut step.operation {
                for dimension in &mut sketch.dimensions {
                    if let Some(text) = &mut dimension.expression {
                        *text = rename_in(text, old, new);
                    }
                }
            }
        }
        refresh(self);
        Ok(())
    }

    /// Removes a variable; steps that used it say so as their error.
    pub fn delete_variable(&mut self, name: &str) -> Result<(), VariableError> {
        let before = self.variables.len();
        self.variables.retain(|v| v.name != name);
        if self.variables.len() == before {
            return Err(VariableError::NotFound(name.to_owned()));
        }
        refresh(self);
        Ok(())
    }

    /// Moves a variable up or down; one that then sees a later name has
    /// no value until moved back.
    pub fn move_variable(&mut self, name: &str, up: bool) -> Result<(), VariableError> {
        let i = self
            .variables
            .iter()
            .position(|v| v.name == name)
            .ok_or_else(|| VariableError::NotFound(name.to_owned()))?;
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        if let Some(j) = j.filter(|j| *j < self.variables.len()) {
            self.variables.swap(i, j);
            refresh(self);
        }
        Ok(())
    }

    /// Steps whose command uses variable `name`.
    pub fn uses_of(&self, name: &str) -> Vec<crate::model::StepId> {
        self.steps
            .iter()
            .filter(|s| {
                s.source
                    .as_ref()
                    .is_some_and(|src| mentions(&src.args, name))
                    || matches!(&s.operation, Operation::Sketch { sketch }
                    if sketch.dimensions.iter().any(|d| {
                        d.expression.as_deref().is_some_and(|text| {
                            words(text).into_iter().any(|(a, b)| &text[a..b] == name)
                        })
                    }))
            })
            .map(|s| s.id)
            .collect()
    }
}

fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let word = c.is_alphanumeric() || c == '_';
        match (word, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

/// Sketch dimensions written with variables, worked out again and solved.
fn refresh_sketches(document: &mut Document) {
    let known = values(document).0;
    for step in &mut document.steps {
        let Operation::Sketch { sketch } = &mut step.operation else {
            continue;
        };
        let mut next = sketch.clone();
        match next.reevaluate(&|name| known.get(name).copied()) {
            Ok(false) => step.binding_error = None,
            Ok(true) => {
                if next.solve().status == shapeit_sketch::Status::Conflict {
                    step.binding_error =
                        Some("the dimensions contradict each other with these values".into());
                } else {
                    *sketch = next;
                    step.binding_error = None;
                }
            }
            Err(e) => step.binding_error = Some(e.to_string()),
        }
    }
}

fn rename_in(text: &str, old: &str, new: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (s, e) in words(text) {
        if &text[s..e] == old {
            out.push_str(&text[last..s]);
            out.push_str(new);
            last = e;
        }
    }
    out.push_str(&text[last..]);
    out
}

fn rename_value(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::String(s) => *s = rename_in(s, old, new),
        Value::Array(items) => items.iter_mut().for_each(|v| rename_value(v, old, new)),
        Value::Object(map) => map.values_mut().for_each(|v| rename_value(v, old, new)),
        _ => {}
    }
}

fn mentions(value: &Value, name: &str) -> bool {
    match value {
        Value::String(s) => words(s).iter().any(|&(a, b)| &s[a..b] == name),
        Value::Array(items) => items.iter().any(|v| mentions(v, name)),
        Value::Object(map) => map.values().any(|v| mentions(v, name)),
        _ => false,
    }
}

/// Commands that change the variables rather than add a step.
pub const SPECS: &[Spec] = &[
    Spec {
        name: "var.configuration",
        summary: "Applies configuration `row` of the design table (its name, or its number from 1): sets the variables of its columns to its values.",
        args: &[arg("row", "text", "")],
    },
    Spec {
        name: "var.set",
        summary: "Sets variable `name` to `expression` (a number or an expression of variables above it; mm for lengths, degrees for angles), adding it if new. Number arguments of other commands may then be expressions such as \"2*wall\": the step follows the variable.",
        args: &[
            arg("name", "text", ""),
            arg("expression", "text", ""),
            optional("comment", "text", "", "\"\""),
        ],
    },
    Spec {
        name: "var.rename",
        summary: "Renames variable `name` to `to`, also where it is used.",
        args: &[arg("name", "text", ""), arg("to", "text", "")],
    },
    Spec {
        name: "var.delete",
        summary: "Removes variable `name`; steps that used it fail until it is back.",
        args: &[arg("name", "text", "")],
    },
];

/// Whether `name` is one of [`SPECS`].
pub fn is_variable_command(name: &str) -> bool {
    name.starts_with("var.")
}

/// Runs a variable command; returns the steps made again.
pub fn change(
    document: &mut Document,
    name: &str,
    args: &Value,
) -> Result<Vec<crate::model::StepId>, CommandError> {
    let text = |key: &str| -> Result<String, CommandError> {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                CommandError::new("missing_argument", format!("{name} needs `{key}` as text"))
            })
    };
    let wrong = |e: VariableError| CommandError::new("bad_variable", e.to_string());
    if name == "var.configuration" {
        let wanted = args.get("row").cloned().unwrap_or(Value::Null);
        let table = document
            .table
            .clone()
            .ok_or_else(|| CommandError::new("bad_variable", "the document has no design table"))?;
        let index = match &wanted {
            Value::Number(n) => n
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|n| n.checked_sub(1)),
            Value::String(s) => table.rows.iter().position(|r| r.name == s.trim()),
            _ => None,
        }
        .ok_or_else(|| CommandError::new("bad_argument", format!("no configuration {wanted}")))?;
        let before: Vec<_> = document.steps.clone();
        document
            .apply_table_row(index)
            .map_err(|e| CommandError::new("bad_variable", e.to_string()))?;
        return Ok(document
            .steps
            .iter()
            .filter(|s| !before.contains(s))
            .map(|s| s.id)
            .collect());
    }
    let target = text("name")?;
    match name {
        "var.set" => {
            let comment = args.get("comment").and_then(Value::as_str);
            document
                .set_variable(&target, &text("expression")?, comment)
                .map_err(wrong)?;
            Ok(document.uses_of(target.trim()))
        }
        "var.rename" => {
            let to = text("to")?;
            document.rename_variable(&target, &to).map_err(wrong)?;
            Ok(document.uses_of(to.trim()))
        }
        "var.delete" => {
            let used = document.uses_of(&target);
            document.delete_variable(&target).map_err(wrong)?;
            Ok(used)
        }
        _ => Err(CommandError::new(
            "unknown_command",
            format!("there is no command {name}"),
        )),
    }
}
