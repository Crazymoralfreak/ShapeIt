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
        .chain(std::iter::once(Spec {
            name: FRAME,
            summary: "Bars of a profile section along the lines of a sketch in space: mitred where two lines meet at a corner, cut short where three or more meet; one body. `inspect` on the step gives the cut list.",
            args: FRAME_ARGS,
        }))
        .collect()
});

const FRAME_ARGS: &[Arg] = &[
    crate::commands::arg("sketch", "sketch", ""),
    optional("section", "text", "", "al_2020"),
    optional("rotation", "number", "deg", "0"),
];

/// The command that makes a frame.
pub const FRAME: &str = "model.frame";

pub(crate) fn specs() -> impl Iterator<Item = &'static Spec> {
    SPECS.iter()
}

/// Whether `name` makes a part.
pub fn is_part_command(name: &str) -> bool {
    name.starts_with("part.") && shapeit_library::generator(name).is_some()
}

/// The choices a part's parameter takes, for the MCP listing.
pub fn choices(command: &str, param: &str) -> Option<&'static [&'static str]> {
    if command == FRAME && param == "section" {
        return Some(shapeit_library::standards::SECTIONS);
    }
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

/// The step `model.frame` with `args` makes.
pub(crate) fn frame(document: &crate::Document, args: &Value) -> Result<Operation, CommandError> {
    let bad = |text: String| CommandError::new("bad_argument", text);
    let sketch = match args.get("sketch") {
        Some(Value::String(s)) => s
            .trim()
            .strip_prefix('s')
            .and_then(|n| n.parse::<u64>().ok())
            .map(crate::StepId),
        Some(Value::Number(n)) => n.as_u64().map(crate::StepId),
        _ => None,
    }
    .ok_or_else(|| bad("`sketch` must be a sketch in space such as s2".into()))?;
    let Some(Operation::SpaceSketch { sketch: drawn }) =
        document.step(sketch).map(|s| &s.operation)
    else {
        return Err(CommandError::new(
            "not_a_sketch",
            format!("s{} is not a sketch in space", sketch.0),
        ));
    };
    if lines_of(drawn).is_empty() {
        return Err(bad(format!("s{} has no lines", sketch.0)));
    }
    let section = args
        .get("section")
        .and_then(Value::as_str)
        .unwrap_or("al_2020")
        .trim()
        .to_owned();
    if !shapeit_library::standards::SECTIONS.contains(&section.as_str()) {
        return Err(bad(format!(
            "there is no section {section}; `commands` with group part lists them"
        )));
    }
    let rotation = args.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
    if !rotation.is_finite() {
        return Err(bad("`rotation` must be a number".into()));
    }
    Ok(Operation::Frame {
        sketch,
        section,
        rotation,
    })
}

/// The lines of a sketch in space that are not construction, as pairs of
/// points.
pub fn lines_of(sketch: &shapeit_sketch::space::Sketch3) -> Vec<([f64; 3], [f64; 3])> {
    sketch
        .curves
        .iter()
        .filter(|c| !c.construction)
        .filter_map(|c| match c.geometry {
            shapeit_sketch::space::Geometry3::Line { a, b } => Some((sketch.at(a), sketch.at(b))),
            _ => None,
        })
        .collect()
}

/// The cut list of frame step `step`: each bar's length and end angles.
pub fn cut_list(
    document: &crate::Document,
    step: crate::StepId,
) -> Result<Vec<shapeit_library::frames::Member>, String> {
    let Some(Operation::Frame {
        sketch,
        section,
        rotation,
    }) = document.step(step).map(|s| &s.operation)
    else {
        return Err(format!("s{} is not a frame", step.0));
    };
    let Some(Operation::SpaceSketch { sketch: drawn }) =
        document.step(*sketch).map(|s| &s.operation)
    else {
        return Err(format!("the sketch s{} is gone", sketch.0));
    };
    shapeit_library::frames::frame(&lines_of(drawn), section, *rotation)
        .map(|f| f.members)
        .map_err(|e| e.detail)
}
