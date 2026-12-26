//! The machining tool (plan phase 15): toolpaths of the model, their
//! simulation, G-code and the route card.

use serde_json::{Value, json};
use shapeit_cam::{Job, Warning};
use shapeit_document::cam::{machine, route, route_grid, route_sheets};

use crate::show::{no_document, write};
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn machining_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": ".nc/.gcode/.tap: the G-code; .pdf/.csv/.xlsx: the route card. Omit to only simulate." },
            "job": {
                "type": "object",
                "description": "What to change in the job kept with the document: margin, top, safe (mm); tools [{number,kind:end_mill|drill|engraver,diameter,flute,rpm,feed,plunge,stepdown,stepover}]; operations [{kind:face|contour|pocket|drill|engrave,tool, tabs?, lines?, depth?}]; post grbl|linuxcnc|mach3|marlin_laser; origin corner|centre; manual [{name,content,equipment,minutes}] for the route card."
            }
        }),
        &[],
    )
}

fn job_of(now: Job, change: Option<&Value>) -> Result<Job, String> {
    let Some(change) = change else {
        return Ok(now);
    };
    let change = change.as_object().ok_or("`job` is an object")?;
    let mut merged = serde_json::to_value(now).map_err(|e| e.to_string())?;
    let Some(object) = merged.as_object_mut() else {
        return Err("the job does not read".into());
    };
    for (key, value) in change {
        if !object.contains_key(key) {
            return Err(format!("the job has no `{key}`"));
        }
        object.insert(key.clone(), value.clone());
    }
    serde_json::from_value(merged).map_err(|e| format!("job: {e}"))
}

fn warning_text(w: &Warning) -> String {
    match w {
        Warning::Narrow { operation } => {
            format!(
                "operation {}: somewhere the tool is too wide to reach",
                operation + 1
            )
        }
        Warning::Empty { operation } => format!("operation {}: nothing to cut", operation + 1),
        Warning::TooDeep { operation } => {
            format!(
                "operation {}: deeper than the flutes of the tool",
                operation + 1
            )
        }
        Warning::Undercut => "the part has undercuts that cannot be reached from above".into(),
    }
}

impl Server {
    pub(crate) fn tool_machining(&mut self, arguments: &Value) -> ToolResult {
        let files = self.files;
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let bodies = session.bodies();
        if bodies.is_empty() {
            return ToolResult::error("failed", "there are no bodies to machine");
        }
        let now = session.document().machining.clone().unwrap_or_default();
        let job = match job_of(now, arguments.get("job")) {
            Ok(job) => job,
            Err(message) => return ToolResult::error("bad_argument", &message),
        };
        let machined = match machine(session.document(), &bodies, &job) {
            Ok(m) => m,
            Err(message) => return ToolResult::error("failed", &message),
        };
        let warnings: Vec<String> = machined.warnings.iter().map(warning_text).collect();
        let path = arguments.get("path").and_then(Value::as_str);
        if let Some(path) = path {
            if !files {
                return ToolResult::error("files_off", "this server writes no files");
            }
            let path = std::path::Path::new(path);
            let kind = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            let bytes = match kind.as_str() {
                "nc" | "gcode" | "tap" => machined.gcode(&job).into_bytes(),
                "pdf" => shapeit_drawing::pdf_pages(&route_sheets(
                    session.document(),
                    &bodies,
                    &machined,
                    &job,
                )),
                "csv" => shapeit_table::write_csv(&route_grid(&route(&job, &machined)), true)
                    .into_bytes(),
                "xlsx" => match shapeit_table::write_xlsx(&route_grid(&route(&job, &machined))) {
                    Ok(b) => b,
                    Err(e) => return ToolResult::error("failed", &e.to_string()),
                },
                _ => {
                    return ToolResult::error(
                        "bad_argument",
                        "the path ends in .nc, .gcode, .tap, .pdf, .csv or .xlsx",
                    );
                }
            };
            if let Err(e) = write(path, &bytes) {
                return e;
            }
        }
        if arguments.get("job").is_some()
            && let Err((code, message)) = session.change_looks("Machining", |d| {
                d.machining = Some(job.clone());
                Ok(())
            })
        {
            return ToolResult::error(&code, &message);
        }
        let s = &machined.simulation;
        let mut text = format!(
            "{} toolpaths, about {:.0} min, {:.0} mm3 removed, {:.0} mm3 gouged, {} rapid collisions",
            machined.paths.len(),
            s.minutes,
            s.removed,
            s.gouged,
            s.collisions
        );
        for w in &warnings {
            text.push_str("; ");
            text.push_str(w);
        }
        if path.is_some() {
            text.push_str("; written. Check the path and the zero on the machine before cutting");
        }
        ToolResult::ok(
            text,
            json!({
                "toolpaths": machined.paths.len(),
                "minutes": s.minutes,
                "removed_mm3": s.removed,
                "gouged_mm3": s.gouged,
                "collisions": s.collisions,
                "warnings": warnings,
            }),
        )
    }
}
