//! The strength tool (plan phase 17): check a body under loads, optimise
//! its shape, write a CalculiX deck.

use serde_json::{Value, json};
use shapeit_document::commands::{body_id, parse_id};
use shapeit_document::strength::{analyse, deck, optimise, result_step};
use shapeit_topopt::{Stress, Study};

use crate::show::{no_document, write};
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn strength_schema() -> Value {
    schema(
        json!({
            "body": { "type": "string", "description": "The body, such as b1; may be left out when there is one." },
            "study": {
                "type": "object",
                "description": "What to change in the study kept with the document: material {young MPa, poisson, strength MPa}; cell mm (0 chooses); fixed and keep [{min:[x,y,z],max:[x,y,z]}] boxes in mm; loads [{at:{min,max}, force:[N,N,N]}]; fraction of volume to keep; symmetry and extrude axis 0|1|2; thickness in cells; iterations."
            },
            "optimise": { "type": "boolean", "description": "Make a lighter shape and add it as a new body." },
            "path": { "type": "string", "description": "Write a CalculiX .inp deck here." }
        }),
        &[],
    )
}

fn study_of(now: Study, change: Option<&Value>) -> Result<Study, String> {
    let Some(change) = change else {
        return Ok(now);
    };
    let change = change.as_object().ok_or("`study` is an object")?;
    let mut merged = serde_json::to_value(now).map_err(|e| e.to_string())?;
    let Some(object) = merged.as_object_mut() else {
        return Err("the study does not read".into());
    };
    for (key, value) in change {
        object.insert(key.clone(), value.clone());
    }
    // Unknown keys are refused by the type itself.
    serde_json::from_value(merged).map_err(|e| format!("study: {e}"))
}

fn answer(s: &Stress) -> Value {
    json!({
        "deflection_mm": s.deflection,
        "stress_mpa": s.stress,
        "safety": s.safety,
        "compliance_nmm": s.compliance,
        "volume_mm3": s.volume,
        "cells": s.cells,
    })
}

impl Server {
    pub(crate) fn tool_strength(&mut self, arguments: &Value) -> ToolResult {
        let files = self.files;
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let bodies = session.bodies();
        let id = match arguments.get("body").and_then(Value::as_str) {
            Some(text) => parse_id(text)
                .map(|(id, _)| id)
                .filter(|id| bodies.contains_key(id)),
            None if bodies.len() == 1 => bodies.keys().next().copied(),
            None => None,
        };
        let Some(id) = id else {
            return ToolResult::error("bad_argument", "give `body`: one of the bodies, as b1");
        };
        let now = session.document().study.clone().unwrap_or_default();
        let study = match study_of(now, arguments.get("study")) {
            Ok(study) => study,
            Err(message) => return ToolResult::error("bad_argument", &message),
        };
        let mut out = json!({});
        let mut added = None;
        if arguments.get("optimise").and_then(Value::as_bool) == Some(true) {
            let made = match optimise(&bodies, id, &study, &mut |_| true) {
                Ok(made) => made,
                Err(message) => return ToolResult::error("failed", &message),
            };
            out["before"] = answer(&made.before);
            out["after"] = answer(&made.after);
            out["rounds"] = json!(made.iterations);
            match result_step(&made, "optimised") {
                Ok(operation) => added = Some(operation),
                Err(message) => return ToolResult::error("failed", &message),
            }
        } else {
            match analyse(&bodies, id, &study) {
                Ok(stress) => out = answer(&stress),
                Err(message) => return ToolResult::error("failed", &message),
            }
        }
        if let Some(path) = arguments.get("path").and_then(Value::as_str) {
            let text = match deck(&bodies, id, &study) {
                Ok(text) => text,
                Err(message) => return ToolResult::error("failed", &message),
            };
            if !files {
                return ToolResult::error("files_off", "this server writes no files");
            }
            if !path.ends_with(".inp") {
                return ToolResult::error("bad_argument", "the path ends in .inp");
            }
            if let Err(result) = write(std::path::Path::new(path), text.as_bytes()) {
                return result;
            }
            out["deck"] = json!(path);
        }
        if session.document().study.as_ref() != Some(&study)
            && let Err((code, message)) = session.change_looks("Strength", |d| {
                d.study = Some(study);
                Ok(())
            })
        {
            return ToolResult::error(&code, &message);
        }
        if let Some(operation) = added {
            match session.add_imported("Optimised", vec![("optimised".to_owned(), operation)]) {
                Ok(ids) => out["body"] = json!(ids.into_iter().map(body_id).next()),
                Err((code, message)) => return ToolResult::error(&code, &message),
            }
        }
        let now = if out.get("after").is_some() {
            &out["after"]
        } else {
            &out
        };
        let value = |key: &str| now[key].as_f64().unwrap_or_default();
        let text = format!(
            "deflection {:.3} mm, stress {:.1} MPa, safety {:.1}, volume {:.0} mm3 \
             (an estimate on cubic cells)",
            value("deflection_mm"),
            value("stress_mpa"),
            value("safety"),
            value("volume_mm3"),
        );
        ToolResult::ok(text, out)
    }
}
