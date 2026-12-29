//! Sheet metal steps (phase 8). A sheet body starts from a sketch region
//! (its base wall); flanges, hems, folds and cuts change it. The sheet's
//! state is not stored: it is worked out again from the steps of its body,
//! which keeps the file small and every step editable.

use serde_json::{Value, json};
use shapeit_core::{CoreError, ErrorKind};
use shapeit_sheetmetal::rules::{Finding, Rules};
use shapeit_sheetmetal::{Flange, Flat, Gauge, Sheet};

use crate::commands::{Arg, CommandError, Spec, arg, body_id, optional, parse_id, step_id};
use crate::model::{Document, Operation, StepId};

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

const BASE_ARGS: &[Arg] = &[
    arg("sketch", "sketch", ""),
    optional("regions", "points", "mm", "all"),
    optional("thickness", "number", "mm", "2"),
    optional("radius", "number", "mm", "thickness"),
    optional("k_factor", "number", "", "material"),
    optional("material", "text", "", "steel"),
];
const FLANGE_ARGS: &[Arg] = &[
    arg("body", "body", ""),
    arg("at", "vector", "mm"),
    arg("length", "number", "mm"),
    optional("angle", "number", "deg", "90"),
    optional("radius", "number", "mm", "sheet"),
    optional("inset", "number", "mm", "0"),
    optional("down", "bool", "", "false"),
];
const HEM_ARGS: &[Arg] = &[
    arg("body", "body", ""),
    arg("at", "vector", "mm"),
    arg("length", "number", "mm"),
    optional("gap", "number", "mm", "thickness"),
    optional("down", "bool", "", "false"),
];
const FOLD_ARGS: &[Arg] = &[
    arg("body", "body", ""),
    arg("from", "vector", "mm"),
    arg("to", "vector", "mm"),
    optional("degrees", "number", "deg", "90"),
    optional("radius", "number", "mm", "sheet"),
    optional("flip", "bool", "", "false"),
];
const CUT_ARGS: &[Arg] = &[
    arg("body", "body", ""),
    arg("sketch", "sketch", ""),
    optional("regions", "points", "mm", "all"),
];

/// The sheet metal commands.
pub const SPECS: &[Spec] = &[
    Spec {
        name: "sheet.base",
        summary: "A new sheet metal body: the base wall from regions of a sketch, `thickness` thick on the side of the sketch's normal. The k factor comes from `material` (steel, aluminium, stainless, copper) unless given.",
        args: BASE_ARGS,
    },
    Spec {
        name: "sheet.flange",
        summary: "A flange on the straight sheet edge nearest `at`: `length` beyond its bend, bent `angle` degrees toward the material's side (or away, `down`), `inset` short of each end.",
        args: FLANGE_ARGS,
    },
    Spec {
        name: "sheet.hem",
        summary: "A hem: the edge nearest `at` folded back flat on itself, `gap` between the layers.",
        args: HEM_ARGS,
    },
    Spec {
        name: "sheet.fold",
        summary: "Folds the wall the line `from` → `to` lies on along that line by `degrees`; the part on the left of the line moves (`flip`: the other).",
        args: FOLD_ARGS,
    },
    Spec {
        name: "sheet.cut",
        summary: "Cuts regions of a sketch on a wall's face through the wall, square to it.",
        args: CUT_ARGS,
    },
];

/// Whether `name` is a sheet metal command.
pub fn is_sheet_command(name: &str) -> bool {
    SPECS.iter().any(|s| s.name == name)
}

fn number(args: &Value, name: &str, default: f64) -> Result<f64, CommandError> {
    match args.get(name).filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| bad(format!("`{name}` must be a number"))),
    }
}

fn maybe_number(args: &Value, name: &str) -> Result<Option<f64>, CommandError> {
    match args.get(name).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(_) => number(args, name, 0.0).map(Some),
    }
}

fn flag(args: &Value, name: &str) -> bool {
    args.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn point(args: &Value, name: &str) -> Result<[f64; 3], CommandError> {
    let list = args
        .get(name)
        .and_then(Value::as_array)
        .filter(|a| a.len() == 3)
        .ok_or_else(|| bad(format!("`{name}` must be three numbers")))?;
    let mut out = [0.0; 3];
    for (i, v) in list.iter().enumerate() {
        out[i] = v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| bad(format!("`{name}` must be three numbers")))?;
    }
    Ok(out)
}

fn regions(args: &Value) -> Result<Vec<[f64; 2]>, CommandError> {
    let list = match args.get("regions").filter(|v| !v.is_null()) {
        None => return Ok(Vec::new()),
        Some(Value::String(s)) if s.trim() == "all" => return Ok(Vec::new()),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(bad("`regions` must be a list of points such as [[5, 5]]")),
    };
    let list = if list.len() == 2 && list.iter().all(Value::is_number) {
        vec![Value::Array(list)]
    } else {
        list
    };
    list.iter()
        .map(|v| {
            let p = v.as_array().filter(|a| a.len() == 2);
            match p.map(|p| (p[0].as_f64(), p[1].as_f64())) {
                Some((Some(x), Some(y))) => Ok([x, y]),
                _ => Err(bad("`regions` must be a list of points such as [[5, 5]]")),
            }
        })
        .collect()
}

fn step_arg(args: &Value, name: &str) -> Result<StepId, CommandError> {
    let value = args
        .get(name)
        .filter(|v| !v.is_null())
        .ok_or_else(|| bad(format!("`{name}` is missing")))?;
    match value {
        Value::String(s) => parse_id(s).filter(|(_, f)| f.is_none()).map(|(id, _)| id),
        Value::Number(n) => n.as_u64().map(StepId),
        _ => None,
    }
    .ok_or_else(|| bad(format!("`{name}` must be an id such as b1 or s1")))
}

fn sheet_body(document: &Document, args: &Value) -> Result<StepId, CommandError> {
    let body = step_arg(args, "body")?;
    match document.step(body).map(|s| &s.operation) {
        Some(Operation::SheetBase { .. }) => Ok(body),
        Some(_) => Err(CommandError::new(
            "unsuitable",
            format!(
                "{} is not a sheet metal body; start one with sheet.base",
                body_id(body)
            ),
        )),
        None => Err(CommandError::new(
            "unknown_body",
            format!("there is no body {}", body_id(body)),
        )),
    }
}

fn plane_sketch(document: &Document, args: &Value) -> Result<StepId, CommandError> {
    let sketch = step_arg(args, "sketch")?;
    match document.step(sketch).map(|s| &s.operation) {
        Some(Operation::Sketch { .. }) => Ok(sketch),
        _ => Err(CommandError::new(
            "not_a_sketch",
            format!("{} is not a sketch on a plane", step_id(sketch)),
        )),
    }
}

/// The step a sheet metal command makes.
pub fn operation(document: &Document, name: &str, args: &Value) -> Result<Operation, CommandError> {
    match name {
        "sheet.base" => {
            let thickness = number(args, "thickness", 2.0)?;
            let radius = number(args, "radius", thickness)?;
            let material = args
                .get("material")
                .and_then(Value::as_str)
                .map(|m| m.trim().to_lowercase())
                .filter(|m| !m.is_empty());
            let k_factor = match maybe_number(args, "k_factor")? {
                Some(k) => k,
                None => shapeit_sheetmetal::k_factor(
                    material.as_deref().unwrap_or("steel"),
                    thickness,
                    radius,
                ),
            };
            let gauge = Gauge {
                thickness,
                radius,
                k_factor,
            };
            gauge.check().map_err(|e| bad(e.detail))?;
            Ok(Operation::SheetBase {
                sketch: plane_sketch(document, args)?,
                regions: regions(args)?,
                gauge,
                material,
            })
        }
        "sheet.flange" | "sheet.hem" => {
            let body = sheet_body(document, args)?;
            let hem = name == "sheet.hem";
            let flange = if hem {
                let thickness = gauge_of(document, body).map_or(1.0, |g| g.thickness);
                let gap = number(args, "gap", thickness)?;
                if !(0.0..=100.0).contains(&gap) {
                    return Err(bad("`gap` must be 0–100 mm"));
                }
                Flange {
                    angle: 180.0,
                    length: number(args, "length", 0.0)?,
                    // The inner radius of a hem is half the gap; a closed
                    // hem keeps a hair of a radius so the bend has a body.
                    radius: Some((gap / 2.0).max(0.05)),
                    inset: 0.0,
                    down: flag(args, "down"),
                }
            } else {
                Flange {
                    angle: number(args, "angle", 90.0)?,
                    length: number(args, "length", 0.0)?,
                    radius: maybe_number(args, "radius")?,
                    inset: number(args, "inset", 0.0)?,
                    down: flag(args, "down"),
                }
            };
            Ok(Operation::Flange {
                body,
                at: point(args, "at")?,
                flange,
            })
        }
        "sheet.fold" => Ok(Operation::Fold {
            body: sheet_body(document, args)?,
            from: point(args, "from")?,
            to: point(args, "to")?,
            degrees: number(args, "degrees", 90.0)?,
            radius: maybe_number(args, "radius")?,
            flip: flag(args, "flip"),
        }),
        "sheet.cut" => Ok(Operation::SheetCut {
            body: sheet_body(document, args)?,
            sketch: plane_sketch(document, args)?,
            regions: regions(args)?,
        }),
        _ => Err(CommandError::new("unknown_command", name)),
    }
}

fn gauge_of(document: &Document, body: StepId) -> Option<Gauge> {
    match document.step(body).map(|s| &s.operation) {
        Some(Operation::SheetBase { gauge, .. }) => Some(*gauge),
        _ => None,
    }
}

fn profiles_of(
    document: &Document,
    sketch: StepId,
    regions: &[[f64; 2]],
) -> Result<Vec<shapeit_core::profile::Profile>, CoreError> {
    let Some(Operation::Sketch { sketch: drawn }) = document.step(sketch).map(|s| &s.operation)
    else {
        return Err(invalid(format!("the sketch s{} is gone", sketch.0)));
    };
    crate::features::profiles(drawn, regions)
}

/// Whether `operation` is a sheet metal step on `body`.
fn on_body(operation: &Operation, body: StepId) -> bool {
    matches!(
        operation,
        Operation::Flange { body: b, .. } | Operation::Fold { body: b, .. } | Operation::SheetCut { body: b, .. }
            if *b == body
    )
}

/// One sheet step applied to the sheet.
fn apply_step(
    document: &Document,
    sheet: &mut Sheet,
    operation: &Operation,
) -> Result<(), CoreError> {
    match operation {
        Operation::Flange { at, flange, .. } => sheet.flange(*at, flange).map(|_| ()),
        Operation::Fold {
            from,
            to,
            degrees,
            radius,
            flip,
            ..
        } => sheet.fold(*from, *to, *degrees, *radius, *flip).map(|_| ()),
        Operation::SheetCut {
            sketch, regions, ..
        } => {
            for profile in profiles_of(document, *sketch, regions)? {
                sheet.cut(&profile)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The sheet of `body` as it is after step `upto` (that step included).
/// Steps before it that fail are skipped, as the rebuild skips them; the
/// step `upto` itself must work.
pub fn sheet_at(document: &Document, body: StepId, upto: StepId) -> Result<Sheet, CoreError> {
    let Some(Operation::SheetBase {
        sketch,
        regions,
        gauge,
        ..
    }) = document.step(body).map(|s| &s.operation)
    else {
        return Err(invalid(format!("b{} is not a sheet metal body", body.0)));
    };
    let profiles = profiles_of(document, *sketch, regions)?;
    let [profile] = profiles.as_slice() else {
        return Err(invalid(format!(
            "the base wall must be one region; s{} gives {}",
            sketch.0,
            profiles.len()
        )));
    };
    let mut sheet = Sheet::base(profile, *gauge)?;
    let start = document
        .steps
        .iter()
        .position(|s| s.id == body)
        .ok_or_else(|| invalid("the sheet's first step is gone"))?;
    for step in &document.steps[start + 1..] {
        let last = step.id == upto;
        if !step.suppressed && step.binding_error.is_none() {
            if on_body(&step.operation, body) {
                let mut next = sheet.clone();
                match apply_step(document, &mut next, &step.operation) {
                    Ok(()) => sheet = next,
                    Err(e) if last => return Err(e),
                    Err(_) => {}
                }
            } else if crate::commands::effect(&step.operation, step.id)
                .1
                .contains(&body)
                && !last
            {
                // Something else changed the body: the sheet no longer
                // knows where its walls are.
                if document
                    .steps
                    .iter()
                    .skip_while(|s| s.id != step.id)
                    .any(|s| s.id == upto)
                {
                    return Err(invalid(format!(
                        "s{} changes b{} in a way sheet metal does not follow; put the sheet steps before it",
                        step.id.0, body.0
                    )));
                }
            }
        }
        if last {
            break;
        }
    }
    Ok(sheet)
}

/// The sheet after a sheet step, with the flat pattern checked for walls
/// lying on each other; its body is built apart, isolated.
pub fn checked(document: &Document, body: StepId, upto: StepId) -> Result<Sheet, CoreError> {
    let sheet = sheet_at(document, body, upto)?;
    let flat = sheet.flat();
    if let Some((a, b)) = flat.overlaps.first() {
        return Err(invalid(format!(
            "the flat pattern overlaps: {a} lies on {b}; shorten or inset the flanges"
        )));
    }
    Ok(sheet)
}

/// The last step of the document that changes sheet body `body`.
pub fn last_step(document: &Document, body: StepId) -> StepId {
    document
        .steps
        .iter()
        .filter(|s| s.id == body || on_body(&s.operation, body))
        .filter(|s| !s.suppressed)
        .map(|s| s.id)
        .next_back()
        .unwrap_or(body)
}

/// Whether `body` is a sheet metal body.
pub fn is_sheet(document: &Document, body: StepId) -> bool {
    gauge_of(document, body).is_some()
}

/// The sheet of `body` as it is now, its flat pattern and what breaks the
/// making rules.
pub fn flat_of(document: &Document, body: StepId) -> Result<(Sheet, Flat, Vec<Finding>), String> {
    let sheet = sheet_at(document, body, last_step(document, body)).map_err(|e| e.detail)?;
    let flat = sheet.flat();
    let findings = Rules::default().check(&sheet);
    Ok((sheet, flat, findings))
}

/// A finding in words, for the card and MCP.
pub fn finding_text(f: &Finding) -> String {
    match f {
        Finding::ShortFlange {
            wall,
            length,
            limit,
        } => {
            format!("wall {wall} is {length:.2} mm beyond its bend; the brake needs {limit:.2} mm")
        }
        Finding::HoleNearBend {
            wall,
            bend,
            distance,
            limit,
        } => {
            format!("a cut in wall {wall} is {distance:.2} mm from bend {bend}; keep {limit:.2} mm")
        }
        Finding::TightBend {
            bend,
            radius,
            limit,
        } => {
            format!(
                "bend {bend} has an inner radius of {radius:.2} mm; the sheet needs {limit:.2} mm"
            )
        }
    }
}

/// The flat pattern as JSON, for MCP.
pub fn flat_json(sheet: &Sheet, flat: &Flat, findings: &[Finding]) -> Value {
    json!({
        "thickness": sheet.gauge.thickness,
        "k_factor": sheet.gauge.k_factor,
        "size": flat.size(),
        "bends": flat.table,
        "cuts": flat.cuts.len(),
        "overlaps": flat.overlaps,
        "rules": findings.iter().map(finding_text).collect::<Vec<_>>(),
    })
}
