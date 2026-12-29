//! Commands that change a document, by name and JSON arguments: what MCP
//! `run`, `shapeit run` and the chat call. Each command becomes one step of
//! the history. The names are those of the command registry of the window
//! (`model.box`, `model.union`, …) where the window has the command too.
//!
//! Bodies are named `b<n>`, after the step `s<n>` that made them; faces
//! `b<n>.f<k>`. Plain numbers are taken for bodies as well.

use serde_json::Value;
use shapeit_core::{Boolean, Primitive};

use crate::model::{Document, Operation, StepId};

/// One argument of a command.
#[derive(Clone, Copy, Debug)]
pub struct Arg {
    pub name: &'static str,
    /// `number`, `vector` (three numbers), `body` or `bodies`.
    pub kind: &'static str,
    /// `mm`, `deg` or empty.
    pub unit: &'static str,
    /// The value when the argument is left out; `None`: it is required.
    pub default: Option<&'static str>,
}

/// A command and its arguments.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub name: &'static str,
    pub summary: &'static str,
    pub args: &'static [Arg],
}

pub(crate) const fn arg(name: &'static str, kind: &'static str, unit: &'static str) -> Arg {
    Arg {
        name,
        kind,
        unit,
        default: None,
    }
}

pub(crate) const fn optional(
    name: &'static str,
    kind: &'static str,
    unit: &'static str,
    default: &'static str,
) -> Arg {
    Arg {
        name,
        kind,
        unit,
        default: Some(default),
    }
}

const AT: Arg = optional("at", "vector", "mm", "[0,0,0]");

/// The commands, in the order they are listed.
const BODY_SPECS: &[Spec] = &[
    Spec {
        name: "model.box",
        summary: "Box from `at` along +x, +y, +z.",
        args: &[arg("size", "vector", "mm"), AT],
    },
    Spec {
        name: "model.cylinder",
        summary: "Cylinder standing on the xy plane at `at`, around +z.",
        args: &[
            arg("radius", "number", "mm"),
            arg("height", "number", "mm"),
            AT,
        ],
    },
    Spec {
        name: "model.sphere",
        summary: "Sphere centred on `at`.",
        args: &[arg("radius", "number", "mm"), AT],
    },
    Spec {
        name: "model.cone",
        summary: "Cone standing on the xy plane at `at`, apex up.",
        args: &[
            arg("radius", "number", "mm"),
            arg("height", "number", "mm"),
            AT,
        ],
    },
    Spec {
        name: "model.torus",
        summary: "Torus centred on `at`, around z.",
        args: &[
            arg("major", "number", "mm"),
            arg("minor", "number", "mm"),
            AT,
        ],
    },
    Spec {
        name: "model.union",
        summary: "Joins the tools to the target; the tools are used up.",
        args: &[arg("target", "body", ""), arg("tools", "bodies", "")],
    },
    Spec {
        name: "model.subtract",
        summary: "Cuts the tools out of the target; the tools are used up.",
        args: &[arg("target", "body", ""), arg("tools", "bodies", "")],
    },
    Spec {
        name: "model.intersect",
        summary: "Keeps what the target shares with the tools.",
        args: &[arg("target", "body", ""), arg("tools", "bodies", "")],
    },
    Spec {
        name: "model.move",
        summary: "Moves bodies by an offset.",
        args: &[arg("bodies", "bodies", ""), arg("offset", "vector", "mm")],
    },
    Spec {
        name: "model.rotate",
        summary: "Turns bodies about the line through `about` along `axis`.",
        args: &[
            arg("bodies", "bodies", ""),
            arg("degrees", "number", "deg"),
            optional("axis", "vector", "", "[0,0,1]"),
            optional("about", "vector", "mm", "[0,0,0]"),
        ],
    },
    Spec {
        name: "model.scale",
        summary: "Makes bodies `factor` times larger about `about`.",
        args: &[
            arg("bodies", "bodies", ""),
            arg("factor", "number", ""),
            optional("about", "vector", "mm", "[0,0,0]"),
            optional("axes", "vector", "", "[1,1,1]"),
        ],
    },
    Spec {
        name: "model.copy",
        summary: "A copy of a body moved by `offset`, as a new body. A linked copy follows later changes of the body's shape.",
        args: &[
            arg("body", "body", ""),
            optional("offset", "vector", "mm", "[0,0,0]"),
            optional("linked", "bool", "", "false"),
        ],
    },
    Spec {
        name: "model.split",
        summary: "Cuts a body by the plane `origin`, `normal`: it keeps the side the normal points to; the rest is a new body.",
        args: &[
            arg("body", "body", ""),
            optional("origin", "vector", "mm", "[0,0,0]"),
            optional("normal", "vector", "", "[0,0,1]"),
        ],
    },
    Spec {
        name: "edit.delete",
        summary: "Removes bodies.",
        args: &[arg("bodies", "bodies", "")],
    },
];

/// Every command: those on bodies, then those on sketches.
pub fn specs() -> impl Iterator<Item = &'static Spec> {
    BODY_SPECS
        .iter()
        .chain(crate::features::SPECS)
        .chain(crate::datums::SPECS)
        .chain(crate::sketching::SPECS)
        .chain(crate::variables::SPECS)
        .chain(crate::requirements::SPECS)
        .chain(crate::variants::SPECS)
        .chain(crate::parts::specs())
        .chain(crate::blanks::SPECS.iter())
        .chain(crate::scripts::SPECS.iter())
        .chain(crate::sheet::SPECS.iter())
        .chain(crate::assembly::SPECS)
        .chain(crate::bim::SPECS)
        .chain(crate::subd::SPECS)
}

/// What a command does to a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    /// `None`: a new step is added; otherwise the step whose operation is
    /// replaced (a sketch being edited).
    pub replaces: Option<StepId>,
    pub operation: Operation,
    /// What changed, for the one who ran it (ids of new sketch items, the
    /// sketch's status); `null` for body commands.
    pub details: Value,
    /// The command itself, when an argument was an expression with
    /// variables.
    pub source: Option<crate::variables::Source>,
}

/// Command `name` with `args` as a change of `document`.
pub fn command(document: &Document, name: &str, args: &Value) -> Result<Command, CommandError> {
    let spec = specs().find(|s| s.name == name).ok_or_else(|| {
        CommandError::new(
            "unknown_command",
            format!("there is no command {name}; `commands` lists them"),
        )
    })?;
    check_names(spec, args)?;
    if crate::variables::is_variable_command(name)
        || crate::requirements::is_requirement_command(name)
        || crate::variants::is_variant_command(name)
    {
        return Err(CommandError::new(
            "not_a_step",
            format!("{name} changes the document's variables or requirements, not its steps"),
        ));
    }
    if crate::sketching::is_sketch_command(name) {
        return crate::sketching::command(document, spec, args);
    }
    let original = args;
    let (resolved, bound) = crate::variables::resolve(document, spec, args)?;
    let args = &resolved;
    let source = bound.then(|| crate::variables::Source {
        command: name.to_owned(),
        args: original.clone(),
    });
    // An edit of a cage changes its step, so no variable stays bound to it.
    if crate::subd::is_subd_command(name) {
        return crate::subd::command(document, spec, args);
    }
    if crate::datums::SPECS.iter().any(|s| s.name == name) {
        let operation = crate::datums::operation(document, spec, args)?;
        return Ok(Command {
            replaces: None,
            details: serde_json::json!({ "datum": "the new step's id with d, e.g. d4" }),
            operation,
            source,
        });
    }
    if name == crate::scripts::SCRIPT {
        return Ok(Command {
            replaces: None,
            operation: crate::scripts::command(args)?,
            details: Value::Null,
            source,
        });
    }
    if name == crate::blanks::BLANK {
        return Ok(Command {
            replaces: None,
            operation: crate::blanks::command(args)?,
            details: Value::Null,
            source,
        });
    }
    if name == crate::parts::FRAME {
        return Ok(Command {
            replaces: None,
            operation: crate::parts::frame(document, args)?,
            details: Value::Null,
            source,
        });
    }
    if crate::parts::is_part_command(name) {
        return Ok(Command {
            replaces: None,
            operation: crate::parts::operation(name, args)?,
            details: Value::Null,
            source,
        });
    }
    if crate::features::SPECS.iter().any(|s| s.name == name) {
        let operation = crate::features::operation(document, spec, args)?;
        return Ok(Command {
            replaces: None,
            details: crate::features::details(&operation),
            operation,
            source,
        });
    }
    let mut operation = operation(document, name, args)?;
    // Children go along with what is moved.
    if let Some(bodies) = crate::family::carried(&mut operation) {
        *bodies = document.family(bodies);
    }
    if let Operation::Mate { bodies, mates } = &operation
        && mates.iter().any(|m| bodies.contains(&m.to))
    {
        return Err(CommandError::new(
            "bad_argument",
            "a part cannot be mated to one that moves with it",
        ));
    }
    Ok(Command {
        replaces: None,
        operation,
        details: Value::Null,
        source,
    })
}

/// Makes the change; returns the step added or replaced.
pub fn apply(document: &mut Document, command: Command) -> StepId {
    match command.replaces {
        Some(step) if document.replace(step, command.operation.clone()) => step,
        _ => document.push_from(command.operation, command.source),
    }
}

fn check_names(spec: &Spec, args: &Value) -> Result<(), CommandError> {
    if let Some(object) = args.as_object()
        && let Some(extra) = object
            .keys()
            .find(|k| !spec.args.iter().any(|a| a.name == *k))
    {
        return Err(CommandError::new(
            "bad_argument",
            format!("{} has no argument `{extra}`", spec.name),
        ));
    }
    Ok(())
}

/// Why a command was refused: a code and one sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

impl CommandError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The text id of a body: `b<n>`.
pub fn body_id(id: StepId) -> String {
    format!("b{}", id.0)
}

/// The text id of a step: `s<n>`.
pub fn step_id(id: StepId) -> String {
    format!("s{}", id.0)
}

/// A part of a body named by an id: the body, or one of its faces, edges
/// or vertices by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Body,
    Face(usize),
    Edge(usize),
    Vertex(usize),
}

/// Reads `b<n>`, `b<n>.f<k>`, `b<n>.e<k>` or `b<n>.v<k>`.
pub fn parse_ref(text: &str) -> Option<(StepId, Part)> {
    let text = text.trim();
    let (body, part) = match text.split_once('.') {
        None => (text, Part::Body),
        Some((b, p)) => {
            let (kind, index) = p.split_at_checked(1)?;
            let index: usize = index.parse().ok()?;
            let part = match kind {
                "f" => Part::Face(index),
                "e" => Part::Edge(index),
                "v" => Part::Vertex(index),
                _ => return None,
            };
            (b, part)
        }
    };
    let number = body.strip_prefix('b').unwrap_or(body);
    Some((StepId(number.parse().ok()?), part))
}

/// Reads `b<n>`, `s<n>` or a number; `b<n>.f<k>` gives the body and face.
pub fn parse_id(text: &str) -> Option<(StepId, Option<usize>)> {
    let text = text.trim();
    let (body, face) = match text.split_once('.') {
        Some((b, f)) => (b, Some(f.strip_prefix('f')?.parse().ok()?)),
        None => (text, None),
    };
    let number = body
        .strip_prefix('b')
        .or_else(|| body.strip_prefix('s'))
        .unwrap_or(body);
    Some((StepId(number.parse().ok()?), face))
}

fn find<'a>(spec: &Spec, args: &'a Value, name: &str) -> Result<Option<&'a Value>, CommandError> {
    let value = args.get(name);
    let known = spec.args.iter().find(|a| a.name == name);
    match (value, known.and_then(|a| a.default)) {
        (None | Some(Value::Null), None) => Err(CommandError::new(
            "missing_argument",
            format!("{} needs `{name}`", spec.name),
        )),
        (None | Some(Value::Null), Some(_)) => Ok(None),
        (Some(v), _) => Ok(Some(v)),
    }
}

pub(crate) fn number(
    spec: &Spec,
    args: &Value,
    name: &str,
    default: f64,
) -> Result<f64, CommandError> {
    match find(spec, args, name)? {
        None => Ok(default),
        Some(v) => v
            .as_f64()
            .or_else(|| {
                v.as_str()
                    .and_then(|s| s.trim().replace(',', ".").parse().ok())
            })
            .filter(|n| n.is_finite())
            .ok_or_else(|| CommandError::new("bad_argument", format!("`{name}` must be a number"))),
    }
}

pub(crate) fn vector(
    spec: &Spec,
    args: &Value,
    name: &str,
    default: [f64; 3],
) -> Result<[f64; 3], CommandError> {
    let Some(v) = find(spec, args, name)? else {
        return Ok(default);
    };
    let bad = || CommandError::new("bad_argument", format!("`{name}` must be three numbers"));
    let items = v.as_array().filter(|a| a.len() == 3).ok_or_else(bad)?;
    let mut out = [0.0; 3];
    for (o, item) in out.iter_mut().zip(items) {
        *o = item.as_f64().filter(|n| n.is_finite()).ok_or_else(bad)?;
    }
    Ok(out)
}

pub(crate) fn body(document: &Document, value: &Value, name: &str) -> Result<StepId, CommandError> {
    let id = match value {
        Value::String(s) => parse_id(s)
            .filter(|(_, face)| face.is_none())
            .map(|(id, _)| id),
        Value::Number(n) => n.as_u64().map(StepId),
        _ => None,
    }
    .ok_or_else(|| {
        CommandError::new(
            "bad_argument",
            format!("`{name}` must be a body id such as b1"),
        )
    })?;
    if document.step(id).is_none() {
        return Err(CommandError::new(
            "unknown_body",
            format!("there is no body {}; `list` names them", body_id(id)),
        ));
    }
    Ok(id)
}

fn bodies(
    document: &Document,
    spec: &Spec,
    args: &Value,
    name: &str,
) -> Result<Vec<StepId>, CommandError> {
    let value = find(spec, args, name)?.cloned().unwrap_or(Value::Null);
    let list = match value {
        Value::Array(items) => items,
        one => vec![one],
    };
    if list.is_empty() {
        return Err(CommandError::new(
            "bad_argument",
            format!("`{name}` is empty"),
        ));
    }
    list.iter().map(|v| body(document, v, name)).collect()
}

/// The step `name` with `args` makes; nothing changes yet.
/// A command on bodies as the step it adds; sketch commands go through
/// [`command`].
pub fn operation(document: &Document, name: &str, args: &Value) -> Result<Operation, CommandError> {
    if crate::parts::is_part_command(name) {
        return crate::parts::operation(name, args);
    }
    if name == crate::parts::FRAME {
        return crate::parts::frame(document, args);
    }
    if name == crate::blanks::BLANK {
        return crate::blanks::command(args);
    }
    if crate::sheet::is_sheet_command(name) {
        check_names(
            crate::sheet::SPECS
                .iter()
                .find(|s| s.name == name)
                .ok_or_else(|| CommandError::new("unknown_command", name))?,
            args,
        )?;
        return crate::sheet::operation(document, name, args);
    }
    if name == crate::scripts::SCRIPT {
        return crate::scripts::command(args);
    }
    if let Some(spec) = crate::assembly::SPECS.iter().find(|s| s.name == name) {
        check_names(spec, args)?;
        return crate::assembly::operation(document, name, args);
    }
    if let Some(spec) = crate::bim::SPECS.iter().find(|s| s.name == name) {
        check_names(spec, args)?;
        return crate::bim::operation(document, spec, args);
    }
    if let Some(spec) = crate::features::SPECS.iter().find(|s| s.name == name) {
        check_names(spec, args)?;
        return crate::features::operation(document, spec, args);
    }
    let spec = BODY_SPECS.iter().find(|s| s.name == name).ok_or_else(|| {
        CommandError::new(
            "unknown_command",
            format!("there is no command {name}; `commands` lists them"),
        )
    })?;
    check_names(spec, args)?;
    let n = |field: &str| number(spec, args, field, 0.0);
    let primitive = |primitive: Primitive| -> Result<Operation, CommandError> {
        primitive
            .check()
            .map_err(|e| CommandError::new("bad_argument", e.detail))?;
        Ok(Operation::Primitive {
            primitive,
            at: vector(spec, args, "at", [0.0; 3])?,
        })
    };
    let boolean = |operation: Boolean| -> Result<Operation, CommandError> {
        let target = body(
            document,
            find(spec, args, "target")?.unwrap_or(&Value::Null),
            "target",
        )?;
        let tools = bodies(document, spec, args, "tools")?;
        if tools.contains(&target) {
            return Err(CommandError::new(
                "bad_argument",
                "a body cannot be its own tool",
            ));
        }
        Ok(Operation::Boolean {
            operation,
            target,
            tools,
            keep_tools: false,
        })
    };
    match name {
        "model.box" => primitive(Primitive::Box {
            size: vector(spec, args, "size", [0.0; 3])?,
        }),
        "model.cylinder" => primitive(Primitive::Cylinder {
            radius: n("radius")?,
            height: n("height")?,
        }),
        "model.sphere" => primitive(Primitive::Sphere {
            radius: n("radius")?,
        }),
        "model.cone" => primitive(Primitive::Cone {
            radius: n("radius")?,
            height: n("height")?,
        }),
        "model.torus" => primitive(Primitive::Torus {
            major: n("major")?,
            minor: n("minor")?,
        }),
        "model.union" => boolean(Boolean::Union),
        "model.subtract" => boolean(Boolean::Difference),
        "model.intersect" => boolean(Boolean::Intersection),
        "model.move" => Ok(Operation::Move {
            bodies: bodies(document, spec, args, "bodies")?,
            offset: vector(spec, args, "offset", [0.0; 3])?,
        }),
        "model.rotate" => Ok(Operation::Rotate {
            bodies: bodies(document, spec, args, "bodies")?,
            degrees: n("degrees")?,
            axis: vector(spec, args, "axis", [0.0, 0.0, 1.0])?,
            about: vector(spec, args, "about", [0.0; 3])?,
        }),
        "model.scale" => {
            let axes = vector(spec, args, "axes", [1.0; 3])?.map(|v| v != 0.0);
            if axes == [false; 3] {
                return Err(CommandError::new("bad_argument", "no axis to scale along"));
            }
            Ok(Operation::Scale {
                bodies: bodies(document, spec, args, "bodies")?,
                factor: n("factor")?,
                about: vector(spec, args, "about", [0.0; 3])?,
                axes,
            })
        }
        "model.copy" => Ok(Operation::Copy {
            body: body(document, args.get("body").unwrap_or(&Value::Null), "body")?,
            offset: vector(spec, args, "offset", [0.0; 3])?,
            linked: args.get("linked").and_then(Value::as_bool).unwrap_or(false),
        }),
        "model.split" => Ok(Operation::Split {
            body: body(document, args.get("body").unwrap_or(&Value::Null), "body")?,
            origin: vector(spec, args, "origin", [0.0; 3])?,
            normal: vector(spec, args, "normal", [0.0, 0.0, 1.0])?,
        }),
        "edit.delete" => Ok(Operation::Delete {
            bodies: bodies(document, spec, args, "bodies")?,
        }),
        _ => Err(CommandError::new("unknown_command", name)),
    }
}

/// Bodies a step makes, changes and removes, given the id it gets.
pub fn effect(operation: &Operation, step: StepId) -> (Vec<StepId>, Vec<StepId>, Vec<StepId>) {
    match operation {
        Operation::Primitive { .. } => (vec![step], vec![], vec![]),
        Operation::Boolean {
            target,
            tools,
            keep_tools,
            ..
        } => (
            vec![],
            vec![*target],
            if *keep_tools { vec![] } else { tools.clone() },
        ),
        Operation::Move { bodies, .. }
        | Operation::Rotate { bodies, .. }
        | Operation::Scale { bodies, .. } => (vec![], bodies.clone(), vec![]),
        Operation::Copy { .. } => (vec![step], vec![], vec![]),
        Operation::Split { body, .. } => (vec![step], vec![*body], vec![]),
        Operation::Delete { bodies } => (vec![], vec![], bodies.clone()),
        Operation::Sketch { .. }
        | Operation::SpaceSketch { .. }
        | Operation::Plane { .. }
        | Operation::Axis { .. }
        | Operation::Scan { .. } => (vec![], vec![], vec![]),
        Operation::Extrude {
            combine, target, ..
        }
        | Operation::Revolve {
            combine, target, ..
        }
        | Operation::Sweep {
            combine, target, ..
        }
        | Operation::Loft {
            combine, target, ..
        } => match crate::features::changes_target(*combine, *target) {
            Some(target) => (vec![], vec![target], vec![]),
            None => (vec![step], vec![], vec![]),
        },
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
        | Operation::Pattern { body, .. }
        | Operation::Flange { body, .. }
        | Operation::Fold { body, .. }
        | Operation::SheetCut { body, .. }
        | Operation::Mirror {
            body,
            separate: false,
            ..
        } => (vec![], vec![*body], vec![]),
        Operation::Mate { bodies, .. } => (vec![], bodies.clone(), vec![]),
        Operation::Opening { wall, .. } => (vec![step], vec![*wall], vec![]),
        Operation::Mirror { separate: true, .. }
        | Operation::Part { .. }
        | Operation::Frame { .. }
        | Operation::Import { .. }
        | Operation::Fixed { .. }
        | Operation::Enclosure { .. }
        | Operation::SheetBase { .. }
        | Operation::Blank { .. }
        | Operation::Script { .. }
        | Operation::Route { .. }
        | Operation::Wall { .. }
        | Operation::Subd { .. }
        | Operation::Slab { .. }
        | Operation::Roof { .. }
        | Operation::Stair { .. } => (vec![step], vec![], vec![]),
    }
}

/// A short label of a step for the history and the undo menu.
pub fn label(operation: &Operation) -> String {
    match operation {
        Operation::Primitive { primitive, .. } => match primitive {
            Primitive::Box { .. } => "box",
            Primitive::Cylinder { .. } => "cylinder",
            Primitive::Sphere { .. } => "sphere",
            Primitive::Cone { .. } => "cone",
            Primitive::Torus { .. } => "torus",
        }
        .to_owned(),
        Operation::Boolean { operation, .. } => match operation {
            Boolean::Union => "union",
            Boolean::Difference => "subtract",
            Boolean::Intersection => "intersect",
        }
        .to_owned(),
        Operation::Move { .. } => "move".to_owned(),
        Operation::Rotate { .. } => "rotate".to_owned(),
        Operation::Scale { factor, .. } => format!("scale ×{factor}"),
        Operation::Copy { .. } => "copy".to_owned(),
        Operation::Split { .. } => "split".to_owned(),
        Operation::Delete { .. } => "delete".to_owned(),
        Operation::Sketch { .. } | Operation::SpaceSketch { .. } => "sketch".to_owned(),
        Operation::Plane { .. } => "plane".to_owned(),
        Operation::Axis { .. } => "axis".to_owned(),
        Operation::Extrude { .. } => "extrude".to_owned(),
        Operation::Revolve { .. } => "revolve".to_owned(),
        Operation::Sweep { .. } => "sweep".to_owned(),
        Operation::Loft { .. } => "loft".to_owned(),
        Operation::Fillet { chamfer: false, .. } => "fillet".to_owned(),
        Operation::Fillet { chamfer: true, .. } => "chamfer".to_owned(),
        Operation::Shell { .. } => "shell".to_owned(),
        Operation::Process { process, .. } => match process {
            crate::process::Process::Lattice { .. } => "lattice".to_owned(),
            crate::process::Process::Relief { .. } => "relief".to_owned(),
        },
        Operation::PushPull { .. } => "push/pull".to_owned(),
        Operation::OffsetFaces { .. } => "offset faces".to_owned(),
        Operation::DeleteFaces { .. } => "delete faces".to_owned(),
        Operation::MoveHole { .. } => "move hole".to_owned(),
        Operation::MoveElement { element, .. } => format!("move {element:?}").to_lowercase(),
        Operation::Draft { .. } => "draft".to_owned(),
        Operation::Thread {
            diameter, pitch, ..
        } => format!("thread M{diameter}×{pitch}"),
        Operation::Hole { hole, .. } => format!("hole ⌀{}", hole.diameter),
        Operation::Mirror { .. } => "mirror".to_owned(),
        Operation::Mate { .. } => "mate".to_owned(),
        Operation::Route { .. } => "route".to_owned(),
        Operation::Wall { .. } => "wall".to_owned(),
        Operation::Subd { .. } => "smooth body".to_owned(),
        Operation::Opening { door: true, .. } => "door".to_owned(),
        Operation::Opening { door: false, .. } => "window".to_owned(),
        Operation::Slab { .. } => "floor".to_owned(),
        Operation::Roof { .. } => "roof".to_owned(),
        Operation::Stair { .. } => "stairs".to_owned(),
        Operation::Pattern { .. } => "pattern".to_owned(),
        Operation::Part { part, params, .. } => crate::parts::label(part, params),
        Operation::Frame { section, .. } => format!("frame {section}"),
        Operation::Import { name, .. } => format!("import {name}"),
        Operation::Fixed { .. } => "fixed".to_owned(),
        Operation::Enclosure { lid: false, .. } => "enclosure".to_owned(),
        Operation::Enclosure { lid: true, .. } => "enclosure lid".to_owned(),
        Operation::Scan { name, .. } => format!("scan {name}"),
        Operation::SheetBase { gauge, .. } => format!("sheet {} mm", gauge.thickness),
        Operation::Flange { flange, .. } if flange.angle >= 180.0 => "hem".to_owned(),
        Operation::Flange { flange, .. } => format!("flange {}°", flange.angle),
        Operation::Fold { degrees, .. } => format!("fold {degrees}°"),
        Operation::SheetCut { .. } => "sheet cut".to_owned(),
        Operation::Script { name, params, .. } => {
            let values: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!("script {name} {}", values.join(" "))
        }
        Operation::Blank { name, params, .. } => {
            let values: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!("blank {name} {}", values.join(" "))
        }
    }
}
