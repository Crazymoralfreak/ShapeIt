//! Scripts (plan Д-15): Rhai programs that make or change a document
//! through the same commands as MCP and the chat. A script never reaches
//! the kernel, files or the network: it can only call the functions below.
//!
//! API version 1:
//!
//! - `param(name, default)`, `param(name, default, min, max)`: a number the
//!   user sets in the step's card; the default when not set.
//! - `run(command)`, `run(command, #{ args })`: one command, as `commands`
//!   lists them; gives the new step's id (`"b3"` for a body, `"s3"` for a
//!   sketch, `"d3"` for a plane or an axis).
//! - `variable(name)`: a variable of the document, in millimetres.
//! - `print(text)`: a line in the script's output.
//! - Rhai's own arithmetic, `sin`, `cos`, `PI()`, `sqrt`, loops and
//!   functions.
//!
//! A script is a step (`Operation::Script`): it runs in an empty document
//! whose shown bodies become the step's body, so it rebuilds whenever its
//! parameters change. It can also run once on the open document as a
//! command of the user.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rhai::{Dynamic, Engine, EvalAltResult, ImmutableString, NativeCallContext, Position};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandError, Spec, arg, optional};
use crate::model::{Document, Operation};

/// The version of the functions scripts can call.
pub const API: u32 = 1;

/// The command that puts a script in as a step.
pub const SCRIPT: &str = "model.script";

pub(crate) static SPECS: &[Spec] = &[Spec {
    name: SCRIPT,
    summary: "A Rhai script as one step: it calls run(command, #{args}) with the commands listed here, reads param(name, default, min?, max?) and variable(name), and its bodies become one body. `params` sets its parameters.",
    args: &[
        arg("code", "text", ""),
        optional("name", "text", "", "Script"),
        optional("params", "values", "", "{}"),
    ],
}];

/// How many operations and how long a script may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub operations: u64,
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            operations: 20_000_000,
            time: Duration::from_secs(10),
        }
    }
}

/// A parameter a script asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamDecl {
    pub name: String,
    pub default: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// What went wrong, so the window can say what to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The text is not Rhai.
    Syntax,
    /// Too many operations or too long.
    TooLong,
    /// Stopped by the user.
    Stopped,
    /// A function the script cannot call.
    UnknownFunction,
    /// A name used before `let`.
    UnknownVariable,
    /// A command refused its arguments.
    Command,
    /// A parameter out of its range.
    Param,
    /// Calls too deep.
    TooDeep,
    /// A script for a newer API.
    NewerApi,
    /// Anything else Rhai reports.
    Other,
}

/// A script that failed: where and why.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptError {
    /// 1-based; none when the error is not at a place in the text.
    pub line: Option<usize>,
    pub kind: ErrorKind,
    pub detail: String,
}

impl ScriptError {
    /// What to do about it, in words for the chat and MCP.
    pub fn next(&self) -> &'static str {
        match self.kind {
            ErrorKind::Syntax => "check the brackets, quotes and semicolons on this line",
            ErrorKind::TooLong => "the script ran too long: check that its loops end",
            ErrorKind::Stopped => "run it again when ready",
            ErrorKind::UnknownFunction => {
                "scripts can call run, param, variable, print and Rhai's maths"
            }
            ErrorKind::UnknownVariable => "declare the name with let before using it",
            ErrorKind::Command => "check the command's arguments with the commands tool",
            ErrorKind::Param => "keep the parameter within its range",
            ErrorKind::TooDeep => "a function calls itself too many times",
            ErrorKind::NewerApi => "update ShapeIt to run this script",
            ErrorKind::Other => "fix the line and run again",
        }
    }
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}; {}", self.detail, self.next()),
            None => write!(f, "{}; {}", self.detail, self.next()),
        }
    }
}

/// What a script did.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub document: Document,
    pub params: Vec<ParamDecl>,
    pub output: Vec<String>,
}

struct State {
    document: Document,
    params: BTreeMap<String, f64>,
    declared: Vec<ParamDecl>,
    output: Vec<String>,
    /// A command's error, kept with its kind for the report.
    failure: Option<(ErrorKind, String)>,
}

/// An engine that can do nothing but compute: no modules, no `eval`, and
/// limits on size and depth.
fn engine() -> Engine {
    let mut engine = Engine::new();
    engine.disable_symbol("eval");
    engine.set_max_call_levels(64);
    engine.set_max_expr_depths(64, 32);
    engine.set_max_string_size(100_000);
    engine.set_max_array_size(100_000);
    engine.set_max_map_size(10_000);
    engine
}

/// Whether `code` reads as Rhai; the error with its line when not.
pub fn check(code: &str) -> Result<(), ScriptError> {
    engine().compile(code).map(|_| ()).map_err(|e| ScriptError {
        line: e.position().line(),
        kind: ErrorKind::Syntax,
        detail: e.err_type().to_string(),
    })
}

/// Runs `code` on `document` with `params` set.
pub fn run(
    code: &str,
    params: &BTreeMap<String, f64>,
    document: Document,
    limits: Limits,
    stop: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Outcome, ScriptError> {
    let state = Arc::new(Mutex::new(State {
        document,
        params: params.clone(),
        declared: Vec::new(),
        output: Vec::new(),
        failure: None,
    }));
    let mut engine = engine();
    engine.set_max_operations(limits.operations);
    let started = Instant::now();
    let time = limits.time;
    engine.on_progress(move |ops| {
        if ops % 1024 != 0 {
            return None;
        }
        if stop
            .as_ref()
            .is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed))
        {
            return Some("stopped".into());
        }
        (started.elapsed() > time).then(|| "too long".into())
    });
    {
        let state = state.clone();
        engine.on_print(move |text| {
            if let Ok(mut s) = state.lock()
                && s.output.len() < 1000
            {
                s.output.push(text.to_owned());
            }
        });
    }
    register(&mut engine, &state);
    let ast = engine.compile(code).map_err(|e| ScriptError {
        line: e.position().line(),
        kind: ErrorKind::Syntax,
        detail: e.err_type().to_string(),
    })?;
    let result = engine.run_ast(&ast);
    drop(engine);
    let state = Arc::try_unwrap(state)
        .map_err(|_| other("the script is still running"))?
        .into_inner()
        .map_err(|_| other("the script failed"))?;
    match result {
        Ok(()) => Ok(Outcome {
            document: state.document,
            params: state.declared,
            output: state.output,
        }),
        Err(e) => Err(report(&e, state.failure)),
    }
}

fn other(detail: &str) -> ScriptError {
    ScriptError {
        line: None,
        kind: ErrorKind::Other,
        detail: detail.to_owned(),
    }
}

fn report(error: &EvalAltResult, failure: Option<(ErrorKind, String)>) -> ScriptError {
    let line = error.position().line();
    let (kind, detail) = match error {
        EvalAltResult::ErrorTooManyOperations(..) => {
            (ErrorKind::TooLong, "too many operations".to_owned())
        }
        EvalAltResult::ErrorTerminated(why, ..) => {
            if why.to_string() == "stopped" {
                (ErrorKind::Stopped, "stopped".to_owned())
            } else {
                (ErrorKind::TooLong, "it ran out of time".to_owned())
            }
        }
        EvalAltResult::ErrorFunctionNotFound(name, ..) => (
            ErrorKind::UnknownFunction,
            format!("there is no function {name}"),
        ),
        EvalAltResult::ErrorVariableNotFound(name, ..) => (
            ErrorKind::UnknownVariable,
            format!("there is no variable {name}"),
        ),
        EvalAltResult::ErrorStackOverflow(..) => (ErrorKind::TooDeep, "calls too deep".to_owned()),
        EvalAltResult::ErrorInFunctionCall(_, _, inner, ..) => return report(inner, failure),
        EvalAltResult::ErrorRuntime(..) => match failure {
            Some((kind, detail)) => (kind, detail),
            None => (ErrorKind::Other, error.to_string()),
        },
        other => (ErrorKind::Other, other.to_string()),
    };
    ScriptError { line, kind, detail }
}

fn fail(state: &Mutex<State>, kind: ErrorKind, detail: String, at: Position) -> Box<EvalAltResult> {
    if let Ok(mut s) = state.lock() {
        s.failure = Some((kind, detail.clone()));
    }
    Box::new(EvalAltResult::ErrorRuntime(detail.into(), at))
}

fn number(value: &Dynamic) -> Option<f64> {
    value
        .as_float()
        .ok()
        .or_else(|| value.as_int().ok().map(|i| i as f64))
}

fn register(engine: &mut Engine, state: &Arc<Mutex<State>>) {
    let s = state.clone();
    engine.register_fn(
        "param",
        move |ctx: NativeCallContext, name: ImmutableString, default: Dynamic| {
            declare(&s, &ctx, &name, &default, None, None)
        },
    );
    let s = state.clone();
    engine.register_fn(
        "param",
        move |ctx: NativeCallContext,
              name: ImmutableString,
              default: Dynamic,
              min: Dynamic,
              max: Dynamic| { declare(&s, &ctx, &name, &default, Some(&min), Some(&max)) },
    );
    let s = state.clone();
    engine.register_fn(
        "run",
        move |ctx: NativeCallContext, command: ImmutableString, args: rhai::Map| {
            apply(&s, &ctx, &command, &json_of(&Dynamic::from_map(args)))
        },
    );
    let s = state.clone();
    engine.register_fn(
        "run",
        move |ctx: NativeCallContext, command: ImmutableString| {
            apply(&s, &ctx, &command, &json!({}))
        },
    );
    let s = state.clone();
    engine.register_fn(
        "variable",
        move |ctx: NativeCallContext, name: ImmutableString| -> Result<f64, Box<EvalAltResult>> {
            let document = s
                .lock()
                .map_err(|_| {
                    fail(
                        &s,
                        ErrorKind::Other,
                        "the script failed".into(),
                        ctx.call_position(),
                    )
                })?
                .document
                .clone();
            let (known, _) = crate::variables::values(&document);
            known.get(name.as_str()).copied().ok_or_else(|| {
                fail(
                    &s,
                    ErrorKind::UnknownVariable,
                    format!("the document has no variable {name}"),
                    ctx.call_position(),
                )
            })
        },
    );
}

fn declare(
    state: &Mutex<State>,
    ctx: &NativeCallContext,
    name: &str,
    default: &Dynamic,
    min: Option<&Dynamic>,
    max: Option<&Dynamic>,
) -> Result<f64, Box<EvalAltResult>> {
    let at = ctx.call_position();
    let bad = |what: &str| {
        fail(
            state,
            ErrorKind::Param,
            format!("param {name}: {what} must be a number"),
            at,
        )
    };
    let default = number(default).ok_or_else(|| bad("the default"))?;
    let min = min
        .map(|m| number(m).ok_or_else(|| bad("the least")))
        .transpose()?;
    let max = max
        .map(|m| number(m).ok_or_else(|| bad("the most")))
        .transpose()?;
    let mut s = state
        .lock()
        .map_err(|_| Box::new(EvalAltResult::ErrorRuntime("the script failed".into(), at)))?;
    let value = s.params.get(name).copied().unwrap_or(default);
    if !s.declared.iter().any(|d| d.name == name) {
        s.declared.push(ParamDecl {
            name: name.to_owned(),
            default,
            min,
            max,
        });
    }
    drop(s);
    let out_of_range = min.is_some_and(|m| value < m) || max.is_some_and(|m| value > m);
    if !value.is_finite() || out_of_range {
        let range = match (min, max) {
            (Some(a), Some(b)) => format!(" ({a} to {b})"),
            (Some(a), None) => format!(" (at least {a})"),
            (None, Some(b)) => format!(" (at most {b})"),
            (None, None) => String::new(),
        };
        return Err(fail(
            state,
            ErrorKind::Param,
            format!("{name} = {value} is out of its range{range}"),
            at,
        ));
    }
    Ok(value)
}

fn apply(
    state: &Mutex<State>,
    ctx: &NativeCallContext,
    command: &str,
    args: &Value,
) -> Result<ImmutableString, Box<EvalAltResult>> {
    let at = ctx.call_position();
    if command == SCRIPT {
        return Err(fail(
            state,
            ErrorKind::Command,
            "a script cannot put in another script".into(),
            at,
        ));
    }
    let mut s = state
        .lock()
        .map_err(|_| Box::new(EvalAltResult::ErrorRuntime("the script failed".into(), at)))?;
    if s.document.steps.len() >= 2000 {
        drop(s);
        return Err(fail(
            state,
            ErrorKind::TooLong,
            "a script makes at most 2000 steps".into(),
            at,
        ));
    }
    let made = crate::commands::command(&s.document, command, args);
    let made = match made {
        Ok(c) => c,
        Err(CommandError { message, .. }) => {
            drop(s);
            return Err(fail(
                state,
                ErrorKind::Command,
                format!("{command}: {message}"),
                at,
            ));
        }
    };
    let step = crate::commands::apply(&mut s.document, made);
    let prefix = match s.document.step(step).map(|x| &x.operation) {
        Some(Operation::Sketch { .. } | Operation::SpaceSketch { .. }) => "s",
        Some(Operation::Plane { .. } | Operation::Axis { .. }) => "d",
        _ => "b",
    };
    Ok(format!("{prefix}{}", step.0).into())
}

/// A Rhai value as JSON for a command's arguments.
fn json_of(value: &Dynamic) -> Value {
    if value.is_unit() {
        Value::Null
    } else if let Ok(b) = value.as_bool() {
        json!(b)
    } else if let Ok(i) = value.as_int() {
        json!(i)
    } else if let Ok(f) = value.as_float() {
        json!(f)
    } else if let Some(s) = value.clone().try_cast::<ImmutableString>() {
        json!(s.as_str())
    } else if let Some(a) = value.clone().try_cast::<rhai::Array>() {
        Value::Array(a.iter().map(json_of).collect())
    } else if let Some(m) = value.clone().try_cast::<rhai::Map>() {
        Value::Object(m.iter().map(|(k, v)| (k.to_string(), json_of(v))).collect())
    } else {
        json!(value.to_string())
    }
}

/// The step `model.script` with resolved `args` makes: the script is run
/// once to find its parameters, which keep their defaults unless set.
pub(crate) fn command(args: &Value) -> Result<Operation, CommandError> {
    let code = args
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Script")
        .trim()
        .to_owned();
    let mut params = BTreeMap::new();
    if let Some(object) = args.get("params").and_then(Value::as_object) {
        for (k, v) in object {
            let n = v.as_f64().ok_or_else(|| {
                CommandError::new("bad_argument", format!("parameter {k} must be a number"))
            })?;
            params.insert(k.clone(), n);
        }
    }
    let outcome = run(&code, &params, Document::new(), Limits::default(), None)
        .map_err(|e| CommandError::new("script_failed", e.to_string()))?;
    for name in params.keys() {
        if !outcome.params.iter().any(|p| &p.name == name) {
            return Err(CommandError::new(
                "bad_argument",
                format!("the script has no parameter {name}"),
            ));
        }
    }
    let params = outcome
        .params
        .iter()
        .map(|p| {
            (
                p.name.clone(),
                params.get(&p.name).copied().unwrap_or(p.default),
            )
        })
        .collect();
    Ok(Operation::Script {
        name: if name.is_empty() {
            "Script".into()
        } else {
            name
        },
        code,
        params,
        declared: outcome.params,
        api: API,
    })
}

/// The body of script step `code` with `params`: every shown body it
/// makes, joined.
pub fn build(
    code: &str,
    params: &BTreeMap<String, f64>,
    api: u32,
    limit: Duration,
) -> Result<shapeit_core::Body, shapeit_core::CoreError> {
    use shapeit_core::{CoreError, ErrorKind as Core};
    if api > API {
        return Err(CoreError::new(
            Core::InvalidInput,
            ScriptError {
                line: None,
                kind: ErrorKind::NewerApi,
                detail: format!("the script is for API {api}; this ShapeIt knows API {API}"),
            }
            .to_string(),
        ));
    }
    let limits = Limits {
        time: limit.min(Limits::default().time),
        ..Limits::default()
    };
    let outcome = run(code, params, Document::new(), limits, None)
        .map_err(|e| CoreError::new(Core::InvalidInput, e.to_string()))?;
    crate::blanks::joined(&outcome.document)
}

/// The step script step `operation` becomes with `params`.
pub fn with_params(
    operation: &Operation,
    params: BTreeMap<String, f64>,
) -> Result<Operation, String> {
    let Operation::Script {
        name,
        code,
        declared,
        api,
        ..
    } = operation
    else {
        return Err("not a script".into());
    };
    for p in declared {
        let Some(v) = params.get(&p.name) else {
            continue;
        };
        if p.min.is_some_and(|m| *v < m) || p.max.is_some_and(|m| *v > m) || !v.is_finite() {
            return Err(format!("{} = {v} is out of its range", p.name));
        }
    }
    Ok(Operation::Script {
        name: name.clone(),
        code: code.clone(),
        params,
        declared: declared.clone(),
        api: *api,
    })
}

/// Scripts that come with ShapeIt: a name key for the window and the code.
pub const EXAMPLES: &[(&str, &str)] = &[("script-example-hex-shelf", HEX_SHELF)];

/// The example of plan Д-15: a hexagonal wall shelf, a honeycomb cell.
pub const HEX_SHELF: &str = r#"// Hexagonal wall shelf: a honeycomb cell standing on the wall.
// Change the parameters in the step's card.
let side = param("side", 120.0, 40.0, 400.0);   // corner to centre, mm
let depth = param("depth", 150.0, 40.0, 400.0); // from the wall, mm
let wall = param("wall", 12.0, 4.0, 40.0);      // board thickness, mm

// The inner hexagon is smaller by the board thickness measured square
// to its sides: a side of a regular hexagon is cos(30°) of its corner.
let inner = side - wall / cos(PI() / 6.0);
if inner <= 0.0 {
    throw "the wall is too thick for this side";
}

let s = run("sketch.new", #{ plane: "xz" });
run("sketch.polygon", #{ sketch: s, center: [0, 0], corner: [side, 0], sides: 6 });
run("sketch.polygon", #{ sketch: s, center: [0, 0], corner: [inner, 0], sides: 6 });
// The ring between the two hexagons, pulled out from the wall.
run("model.extrude", #{ sketch: s, distance: depth, regions: [[(side + inner) / 2.0, 0.0]] });
print(`shelf ${2.0 * side} mm wide, ${depth} mm deep`);
"#;
