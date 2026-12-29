//! The part-from-a-drawing tool (plan phase 12). Without `create` it only
//! says what it read and what it assumed.

use serde_json::{Value, json};
use shapeit_document::Document;
use shapeit_document::commands::body_id;
use shapeit_reconstruct::{Fact, Failed, Options, build, read_file};

use crate::show::no_document;
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn from_drawing_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "A .dxf or vector .pdf of one part." },
            "view": { "type": "integer", "minimum": 0, "description": "The main view by number, over the proposed one." },
            "depth": { "type": "number", "exclusiveMinimum": 0, "description": "Depth in mm, over what the sheet says." },
            "create": { "type": "boolean", "description": "Write the history; default false." }
        }),
        &["path"],
    )
}

fn facts(list: &[Fact]) -> Vec<Value> {
    list.iter()
        .map(|f| json!({ "what": f.code, "value": f.value }))
        .collect()
}

impl Server {
    pub(crate) fn tool_from_drawing(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let path = arguments.get("path").and_then(Value::as_str).unwrap_or("");
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => return ToolResult::error("file_error", &format!("{path}: {e}")),
        };
        let options = Options {
            front: arguments
                .get("view")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok()),
            depth: arguments.get("depth").and_then(Value::as_f64),
        };
        let proposed = read_file(&bytes).and_then(|reading| {
            build(&reading, &options)
                .map(|part| (reading, part))
                .map_err(Failed::Refused)
        });
        let (reading, part) = match proposed {
            Ok(found) => found,
            Err(Failed::File(why)) => return ToolResult::error("file_error", &why),
            Err(Failed::Refused(r)) => return ToolResult::error(r.code(), r.explain()),
        };
        let mut data = json!({
            "views": reading.views.len(),
            "main_view": options.front.unwrap_or(reading.front),
            "kind": if part.is_turned() { "turned" } else { "extruded" },
            "read": facts(&part.read),
            "assumed": facts(&part.guessed),
        });
        if arguments.get("create").and_then(Value::as_bool) != Some(true) {
            return ToolResult::ok(
                format!(
                    "read {} views; {} things are assumed. Call again with create: true",
                    reading.views.len(),
                    part.guessed.len()
                ),
                data,
            );
        }
        let ids = match session.add_steps("Part from a drawing", |d: &mut Document| part.apply(d)) {
            Ok(ids) => ids,
            Err((code, message)) => return ToolResult::error(&code, &message),
        };
        let bodies: Vec<String> = session.bodies().keys().map(|id| body_id(*id)).collect();
        data["steps"] = json!(ids.len());
        data["bodies"] = json!(bodies);
        ToolResult::ok("the part is made".to_owned(), data)
    }
}
