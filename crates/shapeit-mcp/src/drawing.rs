//! The drawing tool (plan phase 11): the sheet of the model as SVG, DXF
//! or PDF, with the check against ЕСКД.

use serde_json::{Value, json};
use shapeit_drawing::{Format, Note, Spec, Standard, View, check, dxf, pdf, svg};

use crate::show::{no_document, write};
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn drawing_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "The .pdf, .dxf or .svg file to write." },
            "format": { "type": "string", "enum": ["A4", "A3", "A2", "A1", "A0"], "description": "Sheet; default A3." },
            "scale": { "type": "number", "exclusiveMinimum": 0, "description": "2 is 2:1; omit to fit." },
            "views": { "type": "array", "items": { "type": "string", "enum": ["front", "top", "left", "isometric"] } },
            "section": { "type": "boolean", "description": "Front view as a section through the middle." },
            "hidden": { "type": "boolean", "description": "Hidden lines; default true." },
            "dimensions": { "type": "boolean", "description": "Default true." },
            "parts_list": { "type": "boolean", "description": "Position numbers and the list of parts." },
            "floor": { "type": "integer", "minimum": 1, "description": "Floor plan of this storey of a building (1 is the lowest): cut 1.2 m above its floor, top view." },
            "explode": { "type": "number", "minimum": 0, "description": "Parts pulled apart, 0 as built, 1 twice as far." },
            "title": {
                "type": "object",
                "description": "The title block.",
                "properties": {
                    "name": { "type": "string" },
                    "designation": { "type": "string" },
                    "material": { "type": "string" },
                    "author": { "type": "string" },
                    "checker": { "type": "string" },
                    "organisation": { "type": "string" },
                    "date": { "type": "string" }
                }
            },
            "requirements": { "type": "array", "items": { "type": "string" }, "description": "Technical requirements on the sheet." },
            "standard": { "type": "string", "enum": ["eskd", "iso", "asme"], "description": "Conventions and title block; default eskd. asme is third angle." },
            "dims": { "type": "array", "description": "Dimensions by hand: [{view?, a:[x,y,z], b:[x,y,z], offset?, tolerance?: \"±0,1\"|\"H7\"}].", "items": { "type": "object" } },
            "marks": { "type": "array", "description": "[{view?, at:[x,y,z], kind: text|thread|weld|roughness|datum|tolerance}] with text; size (thread); leg, around (weld); ra (roughness); letter (datum); form flatness|roundness|parallelism|perpendicularity|position, value, datum (tolerance).", "items": { "type": "object" } },
            "details": { "type": "array", "description": "Detail views: [{view?, at:[x,y,z], radius mm, scale}].", "items": { "type": "object" } },
            "flat_pattern": { "type": "boolean", "description": "Flat pattern and bend table of a sheet-metal part." },
            "notes": {
                "type": "array",
                "description": "Remarks led from points of the model (mm).",
                "items": {
                    "type": "object",
                    "properties": {
                        "at": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                        "text": { "type": "string" }
                    },
                    "required": ["at", "text"]
                }
            }
        }),
        &["path"],
    )
}

/// What the arguments say, over what the document already has.
fn spec_of(arguments: &Value, mut spec: Spec) -> Result<Spec, String> {
    if let Some(format) = arguments.get("format").and_then(Value::as_str) {
        spec.format = Format::ALL
            .into_iter()
            .find(|f| f.name() == format)
            .ok_or_else(|| format!("there is no sheet \"{format}\""))?;
    }
    if let Some(scale) = arguments.get("scale").and_then(Value::as_f64) {
        if !(0.001..=1000.0).contains(&scale) {
            return Err("the scale goes from 0.001 to 1000".into());
        }
        spec.scale = Some(scale);
    }
    if let Some(views) = arguments.get("views") {
        spec.views = serde_json::from_value::<Vec<View>>(views.clone())
            .map_err(|e| format!("views: {e}"))?;
    }
    let flag = |name: &str, now: bool| arguments.get(name).and_then(Value::as_bool).unwrap_or(now);
    spec.section = flag("section", spec.section);
    spec.hidden = flag("hidden", spec.hidden);
    if let Some(factor) = arguments.get("explode").and_then(Value::as_f64) {
        spec.explode = factor.clamp(0.0, 10.0);
    }
    spec.dimensions = flag("dimensions", spec.dimensions);
    spec.parts_list = flag("parts_list", spec.parts_list);
    spec.flat_pattern = flag("flat_pattern", spec.flat_pattern);
    let list = |name: &str| arguments.get(name).cloned();
    if let Some(standard) = list("standard") {
        spec.standard =
            serde_json::from_value::<Standard>(standard).map_err(|e| format!("standard: {e}"))?;
    }
    if let Some(dims) = list("dims") {
        spec.dims = serde_json::from_value(dims).map_err(|e| format!("dims: {e}"))?;
    }
    if let Some(marks) = list("marks") {
        spec.marks = serde_json::from_value(marks).map_err(|e| format!("marks: {e}"))?;
    }
    if let Some(details) = list("details") {
        spec.details = serde_json::from_value(details).map_err(|e| format!("details: {e}"))?;
    }
    if let Some(title) = arguments.get("title") {
        let text = |name: &str, now: &mut String| {
            if let Some(v) = title.get(name).and_then(Value::as_str) {
                *now = v.chars().take(120).collect();
            }
        };
        let t = &mut spec.title;
        text("name", &mut t.name);
        text("designation", &mut t.designation);
        text("material", &mut t.material);
        text("author", &mut t.author);
        text("checker", &mut t.checker);
        text("organisation", &mut t.organisation);
        text("date", &mut t.date);
    }
    if let Some(list) = arguments.get("requirements") {
        spec.requirements =
            serde_json::from_value(list.clone()).map_err(|e| format!("requirements: {e}"))?;
    }
    if let Some(notes) = arguments.get("notes") {
        spec.notes = serde_json::from_value::<Vec<Note>>(notes.clone())
            .map_err(|e| format!("notes: {e}"))?;
    }
    Ok(spec)
}

impl Server {
    pub(crate) fn tool_drawing(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let path =
            std::path::PathBuf::from(arguments.get("path").and_then(Value::as_str).unwrap_or(""));
        let kind = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !matches!(kind.as_str(), "pdf" | "dxf" | "svg") {
            return ToolResult::error("bad_argument", "the path ends in .pdf, .dxf or .svg");
        }
        let bodies = session.bodies();
        if bodies.is_empty() {
            return ToolResult::error("failed", "there are no bodies to draw");
        }
        let now = session.document().drawing.clone().unwrap_or_default();
        let mut spec = match spec_of(arguments, now) {
            Ok(spec) => spec,
            Err(message) => return ToolResult::error("bad_argument", &message),
        };
        // A floor plan is one export, not how the document is drawn.
        let floor = arguments.get("floor").and_then(Value::as_u64);
        if let Some(floor) = floor {
            let levels = shapeit_document::bim::storeys(session.document());
            let Some(level) = usize::try_from(floor)
                .ok()
                .and_then(|n| levels.get(n.checked_sub(1)?))
            else {
                return ToolResult::error(
                    "bad_argument",
                    &format!("the building has {} floors", levels.len()),
                );
            };
            spec.plan_at = Some(level + shapeit_document::bim::PLAN_CUT);
            spec.views = vec![View::Top];
            spec.hidden = false;
            spec.section = false;
        }
        let (sheet, scale) = shapeit_document::drawing::sheet(session.document(), &bodies, &spec);
        let bytes = match kind.as_str() {
            "pdf" => pdf(&sheet),
            "dxf" => dxf(&sheet).into_bytes(),
            _ => svg(&sheet).into_bytes(),
        };
        if let Err(e) = write(&path, &bytes) {
            return e;
        }
        let findings: Vec<Value> = check(&spec, scale)
            .iter()
            .map(|f| json!({ "code": f.code, "standard": f.standard, "fixable": f.fixable }))
            .collect();
        if floor.is_none()
            && let Err((code, message)) = session.change_looks("Drawing", |d| {
                d.drawing = Some(spec);
                Ok(())
            })
        {
            return ToolResult::error(&code, &message);
        }
        ToolResult::ok(
            format!(
                "wrote {} at {}; {} remarks of the standards check",
                path.display(),
                shapeit_drawing::sheet::scale_name(scale),
                findings.len()
            ),
            json!({ "scale": scale, "findings": findings }),
        )
    }
}
