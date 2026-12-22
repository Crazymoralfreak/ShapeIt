//! Engineering parts as steps (plan phase 6): `part.<id>` makes a body of
//! the part [`shapeit_library::generator`] names, with its parameters and
//! a place. The step keeps the parameters as given, so its card edits them
//! and a calculation reads its loads.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::Value;
use shapeit_library::{GENERATORS, Generator, Kind};

use crate::commands::{Arg, CommandError, Spec, optional};
use crate::model::Operation;

/// Commands of the parts, one per part, in the order of the library.
pub(crate) static SPECS: LazyLock<Vec<Spec>> = LazyLock::new(|| {
    GENERATORS
        .iter()
        .map(|g| {
            let mut args: Vec<Arg> = g
                .params
                .iter()
                .map(|p| {
                    let (kind, unit) = match p.kind {
                        Kind::Length { .. } => ("number", "mm"),
                        Kind::Angle { .. } => ("number", "deg"),
                        Kind::Count { .. } => ("integer", ""),
                        Kind::Ratio { .. } => ("number", ""),
                        Kind::Choice(_) => ("text", ""),
                        Kind::Load { unit, .. } => ("number", unit),
                    };
                    optional(p.name, kind, unit, p.default)
                })
                .collect();
            args.push(optional("at", "vector", "mm", "[0,0,0]"));
            let summary = if g.standard.is_empty() {
                g.summary.to_owned()
            } else {
                format!("{} {}.", g.summary, g.standard)
            };
            Spec {
                name: Box::leak(format!("part.{}", g.id).into_boxed_str()),
                summary: Box::leak(summary.into_boxed_str()),
                args: Box::leak(args.into_boxed_slice()),
            }
        })
        .collect()
});

pub(crate) fn specs() -> impl Iterator<Item = &'static Spec> {
    SPECS.iter()
}

/// Whether `name` makes a part.
pub fn is_part_command(name: &str) -> bool {
    name.starts_with("part.") && shapeit_library::generator(name).is_some()
}

/// The choices a part's parameter takes, for the MCP listing.
pub fn choices(command: &str, param: &str) -> Option<&'static [&'static str]> {
    let p = shapeit_library::generator(command)?.param(param)?;
    match p.kind {
        Kind::Choice(options) => Some(options),
        _ => None,
    }
}

fn generator_of(name: &str) -> Result<&'static Generator, CommandError> {
    shapeit_library::generator(name).ok_or_else(|| {
        CommandError::new(
            "unknown_command",
            format!("there is no part {name}; `commands` lists them"),
        )
    })
}

/// The step `part.<id>` with `args` makes (its numbers already worked out
/// from expressions).
pub(crate) fn operation(name: &str, args: &Value) -> Result<Operation, CommandError> {
    let g = generator_of(name)?;
    let mut params = BTreeMap::new();
    let mut at = [0.0; 3];
    if let Some(object) = args.as_object() {
        for (key, value) in object {
            if key == "at" {
                let list = value.as_array().filter(|a| a.len() == 3).ok_or_else(|| {
                    CommandError::new("bad_argument", "`at` must be three numbers")
                })?;
                for (i, v) in list.iter().enumerate() {
                    at[i] = v.as_f64().ok_or_else(|| {
                        CommandError::new("bad_argument", "`at` must be three numbers")
                    })?;
                }
                continue;
            }
            params.insert(key.clone(), value.clone());
        }
    }
    g.check(&params)
        .map_err(|e| CommandError::new("bad_argument", e.detail))?;
    Ok(Operation::Part {
        part: g.id.to_owned(),
        params,
        at,
    })
}

/// The arguments that make `operation` again: its parameters and place.
pub fn arguments(params: &BTreeMap<String, Value>, at: [f64; 3]) -> Value {
    let mut object: serde_json::Map<String, Value> =
        params.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    object.insert("at".to_owned(), serde_json::json!(at));
    Value::Object(object)
}

/// A short label: the part and its size when it has one.
pub(crate) fn label(part: &str, params: &BTreeMap<String, Value>) -> String {
    let size = ["size", "designation", "section", "belt", "chain"]
        .iter()
        .find_map(|k| params.get(*k).and_then(Value::as_str));
    match size {
        Some(size) => format!("{part} {size}"),
        None => part.replace('_', " "),
    }
}
