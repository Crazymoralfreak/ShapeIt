//! The assembly tool (plan phase 13): the bill, the gaps and the files made
//! from them. Mates and routes are document commands.

use serde_json::{Value, json};
use shapeit_document::assembly::{bill, gap};
use shapeit_document::commands::body_id;

use crate::show::no_document;
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn assembly_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "A .csv or .xlsx for the bill, or a .pdf for the instruction. Existing files are not written over." }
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
        let mut close = Vec::new();
        for (i, (a, one)) in list.iter().enumerate() {
            for (b, two) in &list[i + 1..] {
                let ((lo1, hi1), (lo2, hi2)) = (one.bounding_box(), two.bounding_box());
                if (0..3).any(|k| lo1[k] - hi2[k] > 1.0 || lo2[k] - hi1[k] > 1.0) {
                    continue;
                }
                let apart = gap(one, two);
                if apart < 1.0 {
                    close.push(json!({ "a": body_id(**a), "b": body_id(**b), "gap_mm": apart }));
                }
            }
        }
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
        let summary = format!(
            "{} positions in the bill, {} close pairs",
            lines.len(),
            close.len()
        );
        ToolResult::ok(summary, json!({ "bill": lines, "closer_than_1mm": close }))
    }
}
