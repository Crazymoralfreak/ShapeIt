//! The assembly tool (plan phase 13): the bill, the gaps and the files made
//! from them. Mates and routes are document commands.

use serde_json::{Value, json};
use shapeit_document::assembly::{bill, gaps_within};
use shapeit_document::commands::body_id;

use crate::show::no_document;
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn assembly_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "A .csv or .xlsx for the bill, or a .pdf for the instruction. Existing files are not written over." },
            "overlaps": { "type": "boolean", "description": "Also find the parts that run into one another, with the volume both fill (mm³), how thick it is (mm) and where. `thread` marks a screw in its thread, which is usually no mistake." }
        }),
        &[],
    )
}

impl Server {
    pub(crate) fn tool_assembly(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let bodies = session.bodies();
        let document = session.document();
        let lines = bill(document, &bodies);
        let list: Vec<_> = bodies.iter().collect();
        let shapes: Vec<_> = list.iter().map(|(_, body)| *body).collect();
        let close: Vec<_> = gaps_within(&shapes, 1.0)
            .into_iter()
            .filter(|&(_, _, apart)| apart < 1.0)
            .map(|(i, j, apart)| {
                json!({ "a": body_id(*list[i].0), "b": body_id(*list[j].0), "gap_mm": apart })
            })
            .collect();
        if let Some(path) = arguments.get("path").and_then(Value::as_str) {
            let path = std::path::Path::new(path);
            if path.exists() {
                return ToolResult::error("file_exists", "a new file name is needed");
            }
            let mut grid = vec![
                ["#", "name", "count", "material", "mass_g"]
                    .map(str::to_owned)
                    .to_vec(),
            ];
            grid.extend(lines.iter().map(|l| {
                vec![
                    l.position.to_string(),
                    l.name.clone(),
                    l.count.to_string(),
                    l.material.clone(),
                    format!("{:.1}", l.mass_g),
                ]
            }));
            let bytes = match path.extension().and_then(|e| e.to_str()) {
                Some("csv") => Ok(shapeit_table::write_csv(&grid, false).into_bytes()),
                Some("xlsx") => shapeit_table::write_xlsx(&grid).map_err(|e| e.to_string()),
                Some("pdf") => {
                    let spec = document.drawing.clone().unwrap_or_default();
                    let pages = shapeit_document::drawing::instruction(document, &bodies, &spec);
                    Ok(shapeit_drawing::pdf_pages(&pages))
                }
                _ => {
                    return ToolResult::error("bad_argument", "`path` ends in .csv, .xlsx or .pdf");
                }
            };
            if let Err(why) = bytes.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string()))
            {
                return ToolResult::error("file_error", &why);
            }
        }
        let mut overlapping = Value::Null;
        if arguments.get("overlaps").and_then(Value::as_bool) == Some(true) {
            let ids: Vec<_> = list.iter().map(|(id, _)| **id).collect();
            let checked = shapeit_core::clash::clashes(&shapes, || true);
            let joints = shapeit_document::threads::joints(document, &ids, &checked.found);
            overlapping = json!({
                "found": checked.found.iter().zip(joints).map(|(c, thread)| json!({
                    "a": body_id(ids[c.a]),
                    "b": body_id(ids[c.b]),
                    "volume_mm3": c.volume,
                    "thickness_mm": c.depth,
                    "min": c.min,
                    "max": c.max,
                    "thread": thread,
                })).collect::<Vec<_>>(),
                "not_compared": checked.unsure.iter()
                    .map(|&(a, b)| [body_id(ids[a]), body_id(ids[b])])
                    .collect::<Vec<_>>(),
            });
        }
        let summary = format!(
            "{} positions in the bill, {} close pairs",
            lines.len(),
            close.len()
        );
        ToolResult::ok(
            summary,
            json!({ "bill": lines, "closer_than_1mm": close, "overlaps": overlapping }),
        )
    }
}
