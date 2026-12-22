//! The tools on an open document. Answers are short (they end up in a
//! model's context): ids, names, millimetres with three decimals, at most
//! 16 points unless asked for up to 64. Never meshes.

use std::io::Cursor;

use base64::Engine;
use serde_json::{Value, json};
use shapeit_document::StepId;
use shapeit_document::commands::{self, Part, body_id, parse_id, parse_ref, step_id};

use shapeit_core::FaceInfo;

use crate::session::{self, Session, WindowState, dot, sub};
use crate::{Server, ToolResult};

/// Points an answer lists by default, and at most.
const POINTS: usize = 16;
const MAX_POINTS: usize = 64;
/// Records `list` and `topology` give by default, and at most.
const PAGE: usize = 50;
const MAX_PAGE: usize = 200;
/// Side of `viewport_image` by default, and its bounds.
const IMAGE: u32 = 256;
const MIN_IMAGE: u32 = 64;
const MAX_IMAGE: u32 = 1280;
/// Vertices of each body compared to estimate the gap between two bodies.
const GAP_SAMPLES: usize = 4000;

fn mm(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn point(p: [f64; 3]) -> [f64; 3] {
    p.map(mm)
}

fn show(p: [f64; 3]) -> String {
    let p = point(p);
    format!("({}, {}, {})", p[0], p[1], p[2])
}

/// Volume and overall size of all bodies of `session`.
fn totals(session: &mut Session) -> (f64, [f64; 3]) {
    let mut volume = 0.0;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let ids: Vec<StepId> = session.bodies().keys().copied().collect();
    for id in ids {
        if let Some((_, mass)) = session.mesh(id) {
            volume += mass.volume;
            for i in 0..3 {
                lo[i] = lo[i].min(mass.min[i]);
                hi[i] = hi[i].max(mass.max[i]);
            }
        }
    }
    (volume, [0, 1, 2].map(|i| (hi[i] - lo[i]).max(0.0)))
}

fn no_document() -> ToolResult {
    ToolResult::error(
        "no_document",
        "no document is open; call `open` with the path of a .shapeit file",
    )
}

fn corners(min: [f64; 3], max: [f64; 3]) -> Vec<[f64; 3]> {
    (0..8)
        .map(|i| {
            [
                if i & 1 == 0 { min[0] } else { max[0] },
                if i & 2 == 0 { min[1] } else { max[1] },
                if i & 4 == 0 { min[2] } else { max[2] },
            ]
        })
        .collect()
}

fn limit(arguments: &Value, name: &str, default: usize, max: usize) -> usize {
    arguments
        .get(name)
        .and_then(Value::as_u64)
        .map_or(default, |n| (n as usize).clamp(1, max))
}

/// Where a measurement starts or ends.
struct Anchor {
    label: String,
    point: [f64; 3],
    /// The normal of a flat face.
    plane: Option<[f64; 3]>,
    /// The direction of a straight edge.
    line: Option<[f64; 3]>,
    body: Option<StepId>,
}

pub fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

pub fn open_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "Path of the .shapeit file." },
            "create": { "type": "boolean", "description": "Make an empty document if there is no file. Default false." },
        }),
        &["path"],
    )
}

pub fn list_schema() -> Value {
    schema(
        json!({
            "kind": { "type": "string", "enum": ["bodies", "steps"], "description": "Default bodies." },
            "offset": { "type": "integer", "minimum": 0 },
            "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAGE, "description": "Default 50." },
        }),
        &[],
    )
}

pub fn inspect_schema() -> Value {
    schema(
        json!({
            "id": { "type": "string", "description": "A body b<n>, a face b<n>.f<k> or a step s<n>." },
            "points": { "type": "integer", "minimum": 0, "maximum": MAX_POINTS, "description": "Characteristic points to list; default 16." },
            "precision": { "type": "string", "enum": ["short", "full"], "description": "full: all digits instead of three decimals." },
        }),
        &["id"],
    )
}

pub fn topology_schema() -> Value {
    schema(
        json!({
            "body": { "type": "string", "description": "A body b<n>." },
            "part": { "type": "string", "enum": ["faces", "edges", "vertices"], "description": "What to list; default faces." },
            "offset": { "type": "integer", "minimum": 0 },
            "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAGE, "description": "Default 50." },
        }),
        &["body"],
    )
}

pub fn measure_schema() -> Value {
    let end = json!({
        "description": "An id (b<n>, b<n>.f<k>) or a point [x, y, z] in mm.",
        "oneOf": [
            { "type": "string" },
            { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        ],
    });
    schema(json!({ "a": end, "b": end }), &["a"])
}

pub fn run_schema() -> Value {
    schema(
        json!({
            "command": { "type": "string", "description": "A command `commands` lists under run, such as model.box." },
            "arguments": { "type": "object", "description": "Its arguments by name." },
        }),
        &["command"],
    )
}

pub fn image_schema() -> Value {
    schema(
        json!({
            "size": { "type": "integer", "minimum": MIN_IMAGE, "maximum": MAX_IMAGE, "description": "Side in pixels; default 256." },
        }),
        &[],
    )
}

impl Server {
    pub(crate) fn tool_open(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server opens no files");
        }
        let Some(path) = arguments.get("path").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "open needs `path`");
        };
        let create = arguments.get("create").and_then(Value::as_bool) == Some(true);
        match Session::open(std::path::Path::new(path), create) {
            Ok(session) => {
                self.session = Some(session);
                self.tool_summary(&json!({}))
            }
            Err(e) => ToolResult::error("file_error", &format!("{path}: {e:?}")),
        }
    }

    pub(crate) fn tool_summary(&mut self, _arguments: &Value) -> ToolResult {
        let Some(session) = &self.session else {
            return no_document();
        };
        let bodies = session.bodies();
        let document = session.document();
        let failed: Vec<String> = session
            .errors()
            .iter()
            .map(|(id, _)| step_id(*id))
            .collect();
        let names: Vec<String> = bodies
            .keys()
            .take(8)
            .map(|id| format!("{} {}", body_id(*id), document.body_name(*id)))
            .collect();
        let more = bodies.len().saturating_sub(names.len());
        let file = session
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut text = format!(
            "{file}: units mm; {} bodies ({}{}); {} steps; failed steps: {}; no selection without a window",
            bodies.len(),
            names.join(", "),
            if more > 0 {
                format!(", {more} more")
            } else {
                String::new()
            },
            document.steps.len(),
            if failed.is_empty() {
                "none".into()
            } else {
                failed.join(", ")
            },
        );
        if session.read_only {
            text.push_str("; read-only: another ShapeIt is writing it");
        }
        ToolResult::ok(
            text,
            json!({
                "file": file,
                "units": "mm",
                "bodies": bodies.len(),
                "steps": document.steps.len(),
                "failed_steps": failed,
                "read_only": session.read_only,
                "selection": [],
            }),
        )
    }

    pub(crate) fn tool_list(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &self.session else {
            return no_document();
        };
        let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let page = limit(arguments, "limit", PAGE, MAX_PAGE);
        let kind = arguments
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("bodies");
        let document = session.document();
        let (items, total): (Vec<Value>, usize) = match kind {
            "bodies" => {
                let bodies = session.bodies();
                let items = bodies
                    .iter()
                    .skip(offset)
                    .take(page)
                    .map(|(id, body)| {
                        json!({
                            "id": body_id(*id),
                            "name": document.body_name(*id),
                            "type": if body.is_exact() { "solid" } else { "mesh solid" },
                            "faces": body.face_count(),
                        })
                    })
                    .collect();
                (items, bodies.len())
            }
            "steps" => {
                let errors = session.errors();
                let items = document
                    .steps
                    .iter()
                    .skip(offset)
                    .take(page)
                    .map(|s| {
                        json!({
                            "id": step_id(s.id),
                            "type": commands::label(&s.operation),
                            "failed": errors.iter().any(|(id, _)| *id == s.id),
                        })
                    })
                    .collect();
                (items, document.steps.len())
            }
            other => {
                return ToolResult::error(
                    "bad_argument",
                    &format!("`kind` is bodies or steps, not {other}"),
                );
            }
        };
        let text = items
            .iter()
            .map(|i| {
                format!(
                    "{} {}{}",
                    i["id"].as_str().unwrap_or_default(),
                    i.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_else(|| i["type"].as_str().unwrap_or_default()),
                    if i["failed"] == json!(true) {
                        " (failed)"
                    } else {
                        ""
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let shown = items.len();
        ToolResult::ok(
            format!(
                "{kind} {}–{} of {total}: {text}",
                offset + usize::from(shown > 0),
                offset + shown
            ),
            json!({ "kind": kind, "offset": offset, "total": total, "items": items }),
        )
    }

    pub(crate) fn tool_inspect(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(text) = arguments.get("id").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "inspect needs `id`");
        };
        let points = arguments
            .get("points")
            .and_then(Value::as_u64)
            .map_or(POINTS, |n| (n as usize).min(MAX_POINTS));
        let full = arguments.get("precision").and_then(Value::as_str) == Some("full");
        let round = |p: [f64; 3]| if full { p } else { point(p) };
        let number = |v: f64| if full { v } else { mm(v) };
        let bad = || {
            ToolResult::error(
                "bad_argument",
                &format!("{text} is not an id such as b1, b1.f0, b1.e0, b1.v0 or s1"),
            )
        };
        // A step.
        if text.trim().starts_with('s') {
            let Some((id, None)) = parse_id(text) else {
                return bad();
            };
            let Some(step) = session.document().step(id).cloned() else {
                return ToolResult::error("unknown_step", &format!("there is no step {text}"));
            };
            let error = session
                .errors()
                .into_iter()
                .find(|(s, _)| *s == id)
                .map(|(_, e)| e.detail);
            let parameters = serde_json::to_value(&step.operation).unwrap_or(Value::Null);
            let label = commands::label(&step.operation);
            let state = match &step.operation {
                shapeit_document::Operation::Sketch { sketch } => {
                    shapeit_document::sketching::summary(&mut sketch.clone())
                }
                shapeit_document::Operation::Frame { .. } => {
                    match shapeit_document::parts::cut_list(session.document(), id) {
                        Ok(members) => json!({
                            "cut_list": members
                                .iter()
                                .map(|m| json!({
                                    "line": m.line + 1,
                                    "length_mm": (m.length * 10.0).round() / 10.0,
                                    "end_cuts_deg": m.cuts,
                                }))
                                .collect::<Vec<_>>(),
                            "total_mm": (members.iter().map(|m| m.length).sum::<f64>() * 10.0).round() / 10.0,
                        }),
                        Err(e) => json!({ "cut_list_error": e }),
                    }
                }
                shapeit_document::Operation::Part { part, params, .. } => {
                    match shapeit_library::generator(part).and_then(|g| g.calculate(params)) {
                        Some(Ok(outcomes)) => json!({
                            "calculation": outcomes
                                .iter()
                                .map(|o| json!({
                                    "name": o.name,
                                    "value": o.value,
                                    "unit": o.unit,
                                    "standard": o.standard,
                                    "safety_factor": o.safety,
                                }))
                                .collect::<Vec<_>>(),
                        }),
                        Some(Err(e)) => json!({ "calculation_error": e.detail }),
                        None => Value::Null,
                    }
                }
                _ => Value::Null,
            };
            let state_text = state
                .get("status")
                .and_then(Value::as_str)
                .map(|s| format!(" ({s}) "))
                .unwrap_or_default();
            return ToolResult::ok(
                format!(
                    "{} {label}{state_text}: {}{}",
                    step_id(id),
                    parameters,
                    error
                        .as_ref()
                        .map(|e| format!("; failed: {e}"))
                        .unwrap_or_default()
                ),
                json!({ "id": step_id(id), "type": label, "parameters": parameters, "error": error, "state": state }),
            );
        }
        let Some((id, part)) = parse_ref(text) else {
            return bad();
        };
        let name = session.document().body_name(id);
        let exact = session.is_exact(id);
        let made_by = made_by(session, id);
        match part {
            Part::Body => {
                let Some((mesh, mass)) = session.mesh(id) else {
                    return unknown_body(id);
                };
                let faces = mesh.faces.len();
                let mut list = vec![mass.centroid];
                list.extend(corners(mass.min, mass.max));
                list.truncate(points);
                let list: Vec<[f64; 3]> = list.into_iter().map(round).collect();
                let size = sub(mass.max, mass.min);
                ToolResult::ok(
                    format!(
                        "{} \"{name}\": {}solid made by {made_by}, {faces} faces; volume {} mm³, area {} mm²; centre {}; box {} to {} (size {})",
                        body_id(id),
                        if exact { "" } else { "mesh " },
                        number(mass.volume),
                        number(mass.area),
                        show(mass.centroid),
                        show(mass.min),
                        show(mass.max),
                        show(size),
                    ),
                    json!({
                        "id": body_id(id),
                        "type": if exact { "solid" } else { "mesh solid" },
                        "name": name,
                        "step": made_by,
                        "faces": faces,
                        "volume": number(mass.volume),
                        "area": number(mass.area),
                        "centre": round(mass.centroid),
                        "min": round(mass.min),
                        "max": round(mass.max),
                        "points": list,
                    }),
                )
            }
            Part::Edge(k) => {
                let edges = session.edges(id);
                let Some(e) = edges.iter().find(|e| e.index == k) else {
                    return missing_part(session, id, "unknown_edge", "edges", 'e', edges.len());
                };
                let kind = match (e.closed, e.line) {
                    (true, _) => "closed curve",
                    (false, Some(_)) => "line",
                    (false, None) => "curve",
                };
                let list: Vec<[f64; 3]> = [e.start, e.middle, e.end]
                    .into_iter()
                    .take(points.max(1))
                    .map(round)
                    .collect();
                let mut data = json!({
                    "id": format!("{}.e{k}", body_id(id)),
                    "type": kind,
                    "length": number(e.length),
                    "start": round(e.start),
                    "middle": round(e.middle),
                    "end": round(e.end),
                    "points": list,
                });
                if let Some(d) = e.line {
                    data["direction"] = json!(round(d));
                }
                ToolResult::ok(
                    format!(
                        "{}.e{k} of \"{name}\": {kind}, length {} mm, from {} to {}, middle {}",
                        body_id(id),
                        number(e.length),
                        show(e.start),
                        show(e.end),
                        show(e.middle),
                    ),
                    data,
                )
            }
            Part::Vertex(k) => {
                let vertices = session.vertices(id);
                let Some(v) = vertices.get(k) else {
                    return missing_part(
                        session,
                        id,
                        "unknown_vertex",
                        "vertices",
                        'v',
                        vertices.len(),
                    );
                };
                ToolResult::ok(
                    format!("{}.v{k} of \"{name}\": vertex at {}", body_id(id), show(*v)),
                    json!({ "id": format!("{}.v{k}", body_id(id)), "type": "vertex", "point": round(*v) }),
                )
            }
            Part::Face(k) => {
                let faces = session.faces(id);
                let Some(f) = faces.get(k) else {
                    return if faces.is_empty() {
                        unknown_body(id)
                    } else {
                        ToolResult::error(
                            "unknown_face",
                            &format!("{} has faces f0 to f{}", body_id(id), faces.len() - 1),
                        )
                    };
                };
                let mut list = vec![f.centre];
                list.extend(corners(f.min, f.max));
                list.truncate(points);
                let list: Vec<[f64; 3]> = list.into_iter().map(round).collect();
                let kind = if f.flat { "plane" } else { "curved" };
                ToolResult::ok(
                    format!(
                        "{}.f{k} of \"{name}\": {kind}, area {} mm², centre {}, {} {}",
                        body_id(id),
                        number(f.area),
                        show(f.centre),
                        if f.flat { "normal" } else { "mean normal" },
                        show(f.normal),
                    ),
                    json!({
                        "id": format!("{}.f{k}", body_id(id)),
                        "type": kind,
                        "area": number(f.area),
                        "centre": round(f.centre),
                        "normal": round(f.normal),
                        "min": round(f.min),
                        "max": round(f.max),
                        "points": list,
                    }),
                )
            }
        }
    }

    pub(crate) fn tool_topology(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some((id, Part::Body)) = arguments
            .get("body")
            .and_then(Value::as_str)
            .and_then(parse_ref)
        else {
            return ToolResult::error("bad_argument", "topology needs `body`, an id such as b1");
        };
        let page = limit(arguments, "limit", PAGE, MAX_PAGE);
        let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let part = arguments
            .get("part")
            .and_then(Value::as_str)
            .unwrap_or("faces");
        if session.mesh(id).is_none() {
            return unknown_body(id);
        }
        let faces = session.faces(id);
        let edges = session.edges(id);
        let vertices = session.vertices(id);
        let b = body_id(id);
        let listed: Vec<Value> = match part {
            "faces" => faces
                .iter()
                .skip(offset)
                .take(page)
                .map(|f: &FaceInfo| {
                    json!([
                        format!("{b}.f{}", f.index),
                        if f.flat { "plane" } else { "curved" },
                        mm(f.area)
                    ])
                })
                .collect(),
            "edges" => edges
                .iter()
                .skip(offset)
                .take(page)
                .map(|e| {
                    let kind = match (e.closed, e.line) {
                        (true, _) => "closed",
                        (false, Some(_)) => "line",
                        (false, None) => "curve",
                    };
                    json!([format!("{b}.e{}", e.index), kind, mm(e.length)])
                })
                .collect(),
            "vertices" => vertices
                .iter()
                .enumerate()
                .skip(offset)
                .take(page)
                .map(|(k, v)| json!([format!("{b}.v{k}"), "vertex", point(*v)]))
                .collect(),
            other => {
                return ToolResult::error(
                    "bad_argument",
                    &format!("`part` is faces, edges or vertices, not {other}"),
                );
            }
        };
        let total = match part {
            "faces" => faces.len(),
            "edges" => edges.len(),
            _ => vertices.len(),
        };
        let unit = match part {
            "faces" => "id type area mm²",
            "edges" => "id type length mm",
            _ => "id point mm",
        };
        let text = listed
            .iter()
            .map(|r| {
                r.as_array()
                    .map(|cells| {
                        cells
                            .iter()
                            .map(|c| c.as_str().map_or_else(|| c.to_string(), str::to_owned))
                            .filter(|c| c != "vertex")
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(", ");
        let more = total.saturating_sub(offset + listed.len());
        ToolResult::ok(
            format!(
                "{b}: {} faces, {} edges, {} vertices; {part} ({unit}): {text}{}",
                faces.len(),
                edges.len(),
                vertices.len(),
                if more > 0 {
                    format!(", {more} more")
                } else {
                    String::new()
                }
            ),
            json!({
                "body": b,
                "faces": faces.len(),
                "edges": edges.len(),
                "vertices": vertices.len(),
                "part": part,
                "offset": offset,
                "items": listed,
            }),
        )
    }

    pub(crate) fn tool_measure(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let mut anchor = |name: &str| -> Result<Anchor, ToolResult> {
            let value = arguments.get(name).ok_or_else(|| {
                ToolResult::error("missing_argument", &format!("measure needs `{name}`"))
            })?;
            if let Some(items) = value.as_array() {
                let p: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
                return match p[..] {
                    [x, y, z] => Ok(Anchor {
                        label: show([x, y, z]),
                        point: [x, y, z],
                        plane: None,
                        line: None,
                        body: None,
                    }),
                    _ => Err(ToolResult::error(
                        "bad_argument",
                        &format!("`{name}` must be three numbers"),
                    )),
                };
            }
            let text = value.as_str().unwrap_or_default();
            let (id, part) = parse_ref(text).ok_or_else(|| {
                ToolResult::error(
                    "bad_argument",
                    &format!("`{name}` must be an id or a point"),
                )
            })?;
            match part {
                Part::Edge(k) => {
                    let edges = session.edges(id);
                    let e = edges.iter().find(|e| e.index == k).ok_or_else(|| {
                        ToolResult::error("unknown_edge", &format!("{text} is not an edge"))
                    })?;
                    Ok(Anchor {
                        label: format!("{}.e{k}", body_id(id)),
                        point: e.middle,
                        plane: None,
                        line: e.line,
                        body: None,
                    })
                }
                Part::Vertex(k) => {
                    let vertices = session.vertices(id);
                    let v = vertices.get(k).ok_or_else(|| {
                        ToolResult::error("unknown_vertex", &format!("{text} is not a vertex"))
                    })?;
                    Ok(Anchor {
                        label: format!("{}.v{k}", body_id(id)),
                        point: *v,
                        plane: None,
                        line: None,
                        body: None,
                    })
                }
                Part::Body => {
                    let (_, mass) = session.mesh(id).ok_or_else(|| unknown_body(id))?;
                    Ok(Anchor {
                        label: body_id(id),
                        point: mass.centroid,
                        plane: None,
                        line: None,
                        body: Some(id),
                    })
                }
                Part::Face(k) => {
                    let faces = session.faces(id);
                    let f = faces.get(k).ok_or_else(|| {
                        ToolResult::error("unknown_face", &format!("{text} is not a face"))
                    })?;
                    Ok(Anchor {
                        label: format!("{}.f{k}", body_id(id)),
                        point: f.centre,
                        plane: f.flat.then_some(f.normal),
                        line: None,
                        body: None,
                    })
                }
            }
        };
        // One part alone: its exact sizes, as the window labels it.
        if arguments.get("b").is_none() {
            let text = arguments
                .get("a")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let element = match parse_ref(text) {
                Some((id, Part::Face(k))) => Some((id, shapeit_core::measure::Element::Face(k))),
                Some((id, Part::Edge(k))) => Some((id, shapeit_core::measure::Element::Edge(k))),
                Some((id, Part::Vertex(k))) => {
                    Some((id, shapeit_core::measure::Element::Vertex(k)))
                }
                _ => None,
            };
            let Some((id, element)) = element else {
                return ToolResult::error(
                    "missing_argument",
                    "measure needs `b`, unless `a` is a face, an edge or a vertex",
                );
            };
            let Some(body) = session.bodies().remove(&id) else {
                return unknown_body(id);
            };
            return match body.measure(element) {
                Ok(measured) => {
                    let data = serde_json::to_value(&measured).unwrap_or_default();
                    ToolResult::ok(format!("{text}: {data}"), data)
                }
                Err(e) => ToolResult::error("measure_failed", &e.to_string()),
            };
        }
        let a = match anchor("a") {
            Ok(a) => a,
            Err(e) => return e,
        };
        let b = match anchor("b") {
            Ok(b) => b,
            Err(e) => return e,
        };
        let d = sub(b.point, a.point);
        let distance = dot(d, d).sqrt();
        let mut text = format!(
            "{} to {}: distance between their centres {} mm, delta {}",
            a.label,
            b.label,
            mm(distance),
            show(d)
        );
        let mut data =
            json!({ "a": a.label, "b": b.label, "distance": mm(distance), "delta": point(d) });
        if let (Some(na), Some(nb)) = (a.plane, b.plane) {
            let angle = dot(na, nb).clamp(-1.0, 1.0).acos().to_degrees();
            text.push_str(&format!("; angle between faces {} deg", mm(angle)));
            data["angle"] = json!(mm(angle));
            if angle < 0.01 || angle > 179.99 {
                let gap = dot(d, na).abs();
                text.push_str(&format!("; parallel, {} mm apart", mm(gap)));
                data["plane_distance"] = json!(mm(gap));
            }
        }
        // Angles with straight edges: edge to edge, edge to flat face.
        let angle_of = |u: [f64; 3], v: [f64; 3]| dot(u, v).clamp(-1.0, 1.0).acos().to_degrees();
        if let (Some(la), Some(lb)) = (a.line, b.line) {
            let angle = angle_of(la, lb);
            let angle = angle.min(180.0 - angle);
            text.push_str(&format!("; angle between edges {} deg", mm(angle)));
            data["angle"] = json!(mm(angle));
        }
        for (line, plane) in [(a.line, b.plane), (b.line, a.plane)] {
            if let (Some(l), Some(n)) = (line, plane) {
                let angle = (90.0 - angle_of(l, n)).abs();
                text.push_str(&format!("; angle between edge and face {} deg", mm(angle)));
                data["angle"] = json!(mm(angle));
            }
        }
        if let (Some(x), Some(y)) = (a.body, b.body) {
            let sample = |id: StepId, s: &mut Session| -> Vec<[f64; 3]> {
                s.mesh(id)
                    .map(|(m, _)| {
                        let step = (m.positions.len() / GAP_SAMPLES).max(1);
                        m.positions
                            .iter()
                            .step_by(step)
                            .map(|p| p.map(f64::from))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let (px, py) = (sample(x, session), sample(y, session));
            let gap = px
                .iter()
                .flat_map(|p| py.iter().map(move |q| dot(sub(*p, *q), sub(*p, *q))))
                .fold(f64::INFINITY, f64::min)
                .sqrt();
            if gap.is_finite() {
                text.push_str(&format!("; nearest points about {} mm apart", mm(gap)));
                data["gap_estimate"] = json!(mm(gap));
            }
        }
        ToolResult::ok(text, data)
    }

    pub(crate) fn tool_selection(&mut self, _arguments: &Value) -> ToolResult {
        let Some(session) = &self.session else {
            return no_document();
        };
        let Some(selection) = session.selection() else {
            return ToolResult::ok(
                "nothing is selected: a file opened without a window has no selection; name bodies and faces by id".into(),
                json!({ "selection": [], "more": 0 }),
            );
        };
        const SHOWN: usize = 16;
        let shown: Vec<&String> = selection.iter().take(SHOWN).collect();
        let more = selection.len().saturating_sub(SHOWN);
        let text = if shown.is_empty() {
            "nothing is selected in the window".to_owned()
        } else {
            format!(
                "selected: {}{}",
                shown
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                if more > 0 {
                    format!(", {more} more")
                } else {
                    String::new()
                }
            )
        };
        ToolResult::ok(text, json!({ "selection": shown, "more": more }))
    }

    pub(crate) fn tool_proposal(&mut self, _arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(window) = &session.window else {
            return ToolResult::ok(
                "no proposal: without a window `run` writes the file at once".into(),
                json!({ "proposal": null }),
            );
        };
        let Some(proposal) = window.state.proposal.clone() else {
            return ToolResult::ok("no open proposal".into(), json!({ "proposal": null }));
        };
        let stale = proposal.is_stale(&window.state.document);
        let who = match &proposal.author {
            shapeit_document::proposal::Author::Chat => "the chat".to_owned(),
            shapeit_document::proposal::Author::External(name) => name.clone(),
            shapeit_document::proposal::Author::Variant(name) => format!("variant {name}"),
        };
        // Volume and size of all bodies, before and after.
        let mut base = Session::for_window(
            WindowState {
                proposal: None,
                ..window.state.clone()
            },
            shapeit_document::proposal::Author::Chat,
        );
        let before = totals(&mut base);
        let after = totals(session);
        let size = |s: [f64; 3]| format!("{}×{}×{}", mm(s[0]), mm(s[1]), mm(s[2]));
        let text = format!(
            "proposal from {who}: {}; volume {} → {} mm³; size {} → {} mm{}",
            proposal.summary(),
            mm(before.0),
            mm(after.0),
            size(before.1),
            size(after.1),
            if stale {
                "; out of date: the document changed, the person plays it again or rejects it"
            } else {
                ""
            }
        );
        ToolResult::ok(
            text,
            json!({
                "author": who,
                "changes": proposal.changes.iter().map(|c| c.command.clone()).collect::<Vec<_>>(),
                "volume": [before.0, after.0],
                "size": [before.1, after.1],
                "stale": stale,
            }),
        )
    }

    pub(crate) fn tool_accept(&mut self, _arguments: &Value) -> ToolResult {
        let Some(window) = self.session.as_mut().and_then(|s| s.window.as_mut()) else {
            return ToolResult::error(
                "no_proposal",
                "without a window there is no proposal: `run` writes the file at once",
            );
        };
        if window.state.proposal.is_none() {
            return ToolResult::error("no_proposal", "there is no open proposal");
        }
        if !window.state.accept_allowed {
            return ToolResult::error(
                "accept_by_person",
                "the person accepts or rejects the proposal in the window; Settings can let clients accept",
            );
        }
        if window.state.read_only {
            return ToolResult::error("read_only", "the window's file is open read-only");
        }
        if window
            .state
            .proposal
            .as_ref()
            .is_some_and(|p| p.is_stale(&window.state.document))
        {
            return ToolResult::error(
                "stale_proposal",
                "the document changed after the proposal; the person plays it again in the window",
            );
        }
        window.outcome = Some(session::Outcome::Accept);
        ToolResult::ok(
            "accepted: the window adds it as one step".into(),
            json!({ "accepted": true }),
        )
    }

    pub(crate) fn tool_reject(&mut self, _arguments: &Value) -> ToolResult {
        let Some(window) = self.session.as_mut().and_then(|s| s.window.as_mut()) else {
            return ToolResult::error("no_proposal", "without a window there is no proposal");
        };
        if window.state.proposal.is_none() {
            return ToolResult::error("no_proposal", "there is no open proposal");
        }
        window.outcome = Some(session::Outcome::Reject);
        window.state.proposal = None;
        ToolResult::ok(
            "rejected: the document stays as it is".into(),
            json!({ "rejected": true }),
        )
    }

    pub(crate) fn tool_run(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(command) = arguments.get("command").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "run needs `command`");
        };
        let args = arguments.get("arguments").cloned().unwrap_or(json!({}));
        match session.run(command, &args) {
            Ok(done) => {
                let ids = |list: &[StepId]| list.iter().map(|i| body_id(*i)).collect::<Vec<_>>();
                let mut parts = Vec::new();
                for (word, list) in [
                    ("made", &done.created),
                    ("changed", &done.changed),
                    ("used up", &done.deleted),
                ] {
                    if !list.is_empty() {
                        parts.push(format!("{word} {}", ids(list).join(", ")));
                    }
                }
                let volume: Vec<String> = done
                    .created
                    .iter()
                    .chain(&done.changed)
                    .filter_map(|id| {
                        session
                            .mesh(*id)
                            .map(|(_, m)| format!("{} volume {} mm³", body_id(*id), mm(m.volume)))
                    })
                    .collect();
                let where_ = if session.window.is_some() {
                    "in the proposal; the person accepts it in the window"
                } else {
                    "saved"
                };
                if let Some(status) = done.details.get("status").and_then(Value::as_str) {
                    let freedom = done
                        .details
                        .get("degrees_of_freedom")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    parts.push(format!(
                        "sketch {status}, {freedom} degrees of freedom left"
                    ));
                    if let Some(added) = done.details.get("added").and_then(Value::as_object) {
                        let new: Vec<String> = added
                            .values()
                            .filter_map(Value::as_array)
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect();
                        if !new.is_empty() {
                            parts.push(format!("added {}", new.join(", ")));
                        }
                    }
                }
                ToolResult::ok(
                    format!(
                        "{} {command}: {}{}; {where_}",
                        step_id(done.step),
                        parts.join("; "),
                        if volume.is_empty() {
                            String::new()
                        } else {
                            format!("; {}", volume.join(", "))
                        }
                    ),
                    {
                        let mut out = json!({
                            "step": step_id(done.step),
                            "created": ids(&done.created),
                            "changed": ids(&done.changed),
                            "deleted": ids(&done.deleted),
                        });
                        if let (Some(map), Some(details)) =
                            (out.as_object_mut(), done.details.as_object())
                        {
                            map.extend(details.clone());
                        }
                        out
                    },
                )
            }
            Err((code, message)) => ToolResult::error(&code, &message),
        }
    }

    pub(crate) fn tool_undo(&mut self, _arguments: &Value) -> ToolResult {
        self.undo_or_redo(false)
    }

    pub(crate) fn tool_redo(&mut self, _arguments: &Value) -> ToolResult {
        self.undo_or_redo(true)
    }

    fn undo_or_redo(&mut self, redo: bool) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let word = if redo { "redid" } else { "undid" };
        match session.undo(redo) {
            Ok(Some(label)) => {
                let where_ = if session.window.is_some() {
                    "in the proposal"
                } else {
                    "saved"
                };
                ToolResult::ok(format!("{word} {label}; {where_}"), json!({ word: label }))
            }
            Ok(None) => ToolResult::ok(
                format!("nothing to {}", if redo { "redo" } else { "undo" }),
                json!({ word: null }),
            ),
            Err((code, message)) => ToolResult::error(&code, &message),
        }
    }

    pub(crate) fn tool_viewport_image(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let size = arguments
            .get("size")
            .and_then(Value::as_u64)
            .map_or(IMAGE, |n| (n as u32).clamp(MIN_IMAGE, MAX_IMAGE));
        match image(session, size) {
            Ok(png) => {
                let mut result = ToolResult::ok(
                    format!("{size}×{size} view of all bodies, from the front right above"),
                    json!({ "size": size }),
                );
                result.image = Some(base64::engine::general_purpose::STANDARD.encode(png));
                result
            }
            Err(e) => ToolResult::error("no_image", &e),
        }
    }
}

/// An index past the end: the range there is, or no body at all.
fn missing_part(
    session: &mut Session,
    id: StepId,
    code: &str,
    what: &str,
    letter: char,
    count: usize,
) -> ToolResult {
    if session.mesh(id).is_none() {
        return unknown_body(id);
    }
    let range = if count == 0 {
        format!("{} has no {what}", body_id(id))
    } else {
        format!(
            "{} has {what} {letter}0 to {letter}{}",
            body_id(id),
            count - 1
        )
    };
    ToolResult::error(code, &range)
}

fn unknown_body(id: StepId) -> ToolResult {
    ToolResult::error(
        "unknown_body",
        &format!("there is no body {} now; `list` names them", body_id(id)),
    )
}

/// The step that made a body last: the latest that created or changed it.
fn made_by(session: &Session, id: StepId) -> String {
    session
        .document()
        .steps
        .iter()
        .rev()
        .filter(|s| !s.suppressed)
        .find(|s| {
            let (created, changed, _) = commands::effect(&s.operation, s.id);
            created.contains(&id) || changed.contains(&id)
        })
        .map_or_else(|| step_id(id), |s| step_id(s.id))
}

/// A picture of the bodies as PNG.
fn image(session: &mut Session, size: u32) -> Result<Vec<u8>, String> {
    use shapeit_render::camera::{Camera, StandardView};
    use shapeit_render::glam::DVec3;
    use shapeit_render::viewport::{Headless, MeshData, Scene, Style, Vertex, linear_colour};

    let palette = shapeit_ui_kit::builtin_themes()
        .iter()
        .find(|t| t.id == "light")
        .and_then(|t| shapeit_ui_kit::Palette::resolve(t, "blue"))
        .ok_or_else(|| "the built-in light theme is missing".to_owned())?;
    let v = palette.viewport;
    let ids: Vec<StepId> = session.bodies().keys().copied().collect();
    let hidden = |id: &StepId| session.document().looks.get(id).is_some_and(|l| l.hidden);
    let ids: Vec<StepId> = ids.into_iter().filter(|id| !hidden(id)).collect();
    let mut meshes = Vec::new();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for id in ids {
        let Some((mesh, mass)) = session.mesh(id) else {
            continue;
        };
        for i in 0..3 {
            lo[i] = lo[i].min(mass.min[i]);
            hi[i] = hi[i].max(mass.max[i]);
        }
        let face = linear_colour(v.faces);
        let edge = linear_colour(v.edges);
        let mut data = MeshData::default();
        for &i in &mesh.indices {
            data.indices.push(data.vertices.len() as u32);
            data.vertices.push(Vertex {
                position: mesh.positions[i as usize],
                normal: mesh.normals[i as usize],
                colour: face,
            });
        }
        for line in &mesh.edges {
            for pair in line.windows(2) {
                for &position in pair {
                    data.edges.push(Vertex {
                        position,
                        normal: [0.0; 3],
                        colour: edge,
                    });
                }
            }
        }
        meshes.push(data);
    }
    let mut camera = Camera::default();
    camera.set_view(StandardView::Isometric);
    if lo[0].is_finite() {
        let centre = DVec3::from(
            (0..3)
                .map(|i| (lo[i] + hi[i]) / 2.0)
                .collect::<Vec<_>>()
                .try_into()
                .unwrap_or([0.0; 3]),
        );
        let radius = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt() / 2.0;
        camera.frame(centre, radius.max(1.0));
    }
    let mut gpu = Headless::new().map_err(|e| format!("no graphics adapter: {e}"))?;
    gpu.set_meshes(&meshes);
    let scene = Scene {
        camera,
        style: Style {
            background_top: v.background_top,
            background_bottom: v.background_bottom,
            grid_minor: v.grid_minor,
            grid_major: v.grid_major,
            axis_x: v.axis_x,
            axis_y: v.axis_y,
            axis_z: v.axis_z,
            high_contrast: palette.high_contrast,
        },
        width: size,
        height: size,
        pixels_per_point: 1.0,
        content: 1,
    };
    let pixels = gpu.image(&scene).map_err(|e| e.to_string())?;
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut png), size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| e.to_string())?;
    }
    Ok(png)
}

pub fn import_schema() -> Value {
    schema(
        json!({
            "path": {"type": "string", "description": "STEP, STL, 3MF, OBJ, glTF/GLB, PLY or E57 file to bring in"},
            "recognise": {"type": "boolean", "description": "meshes: find planes, cylinders, spheres and cones (default true)"}
        }),
        &["path"],
    )
}

pub fn export_schema() -> Value {
    schema(
        json!({
            "path": {"type": "string", "description": "where to write; the format follows the extension: .step .stl .3mf .obj .glb .ply for bodies, .dxf .svg for sketches"},
            "tolerance": {"type": "number", "description": "chord tolerance of meshes, mm (default 0.01)"}
        }),
        &["path"],
    )
}

pub fn compare_schema() -> Value {
    schema(
        json!({
            "before": {"type": "string", "description": "the file as it was: .shapeit, STEP or a mesh"},
            "after": {"type": "string", "description": "the file as it is; left out: the open document"}
        }),
        &["before"],
    )
}

impl Server {
    pub(crate) fn tool_import(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server opens no files");
        }
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(path) = arguments.get("path").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "import_file needs `path`");
        };
        let path = std::path::Path::new(path);
        let Some(format) = shapeit_io::Format::of_path(path) else {
            return ToolResult::error("unknown_format", "ShapeIt does not read files of this type");
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return ToolResult::error("file_error", &format!("{}: {e}", path.display())),
        };
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (steps, skipped) = if format.holds() == shapeit_io::Holds::Scans {
            match shapeit_document::import::scan_step(&name, format, &bytes) {
                Ok(op) => (vec![(name.clone(), op)], Vec::new()),
                Err(e) => return ToolResult::error("file_error", &e.detail),
            }
        } else {
            let options = shapeit_document::import::MeshOptions {
                recognise: arguments.get("recognise").and_then(Value::as_bool) != Some(false),
                ..shapeit_document::import::MeshOptions::default()
            };
            let dir = path.parent().map(std::path::Path::to_path_buf);
            let resolve =
                move |rel: &str| dir.as_ref().and_then(|d| std::fs::read(d.join(rel)).ok());
            match shapeit_document::import::read(format, &bytes, &resolve, &options) {
                Ok(read) => (
                    {
                        // One body: the file's name says what it is.
                        let one = read.bodies.len() == 1;
                        read.bodies
                            .into_iter()
                            .map(|b| (if one { name.clone() } else { b.name }, b.operation))
                            .collect::<Vec<_>>()
                    },
                    read.skipped,
                ),
                Err(e) => return ToolResult::error("file_error", &e.detail),
            }
        };
        if steps.is_empty() {
            return ToolResult::error("nothing_read", "the file holds no bodies ShapeIt reads");
        }
        let label = format!("import {name}");
        match session.add_imported(&label, steps) {
            Ok(ids) => {
                let list: Vec<String> = ids.iter().map(|i| body_id(*i)).collect();
                ToolResult::ok(
                    format!(
                        "brought in {}{}",
                        list.join(", "),
                        if skipped.is_empty() {
                            String::new()
                        } else {
                            format!("; left out: {}", skipped.join(", "))
                        }
                    ),
                    json!({ "created": list, "skipped": skipped }),
                )
            }
            Err((code, message)) => ToolResult::error(&code, &message),
        }
    }

    pub(crate) fn tool_export(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server writes no files");
        }
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(path) = arguments.get("path").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "export needs `path`");
        };
        let out = std::path::Path::new(path);
        let tolerance = arguments
            .get("tolerance")
            .and_then(Value::as_f64)
            .unwrap_or(crate::files::EXPORT_TOLERANCE)
            .max(0.001);
        let Some(format) = shapeit_io::Format::of_path(out) else {
            return ToolResult::error("unknown_format", "give the file a known extension");
        };
        let bytes = if shapeit_io::Format::SKETCH_EXPORT.contains(&format) {
            shapeit_document::import::export_sketches(session.document(), format).map(|(b, _)| b)
        } else if shapeit_io::Format::EXPORT.contains(&format) {
            let shown = session.shown_bodies();
            if shown.is_empty() {
                return ToolResult::error("nothing_to_export", "no body is shown");
            }
            shapeit_core::isolate::run(
                shapeit_core::isolate::DEFAULT_LIMIT * 4,
                &shapeit_core::Cancel::new(),
                move || {
                    let list: Vec<(String, &shapeit_core::Body)> =
                        shown.iter().map(|(n, b)| (n.clone(), b)).collect();
                    shapeit_document::import::export(format, &list, tolerance)
                },
            )
        } else {
            return ToolResult::error("unknown_format", "ShapeIt does not write this format");
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => return ToolResult::error("export_failed", &e.detail),
        };
        let mut partial = out.as_os_str().to_owned();
        partial.push(".partial");
        let partial = std::path::PathBuf::from(partial);
        if let Err(e) =
            std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, out))
        {
            let _ = std::fs::remove_file(&partial);
            return ToolResult::error("file_error", &format!("{path}: {e}"));
        }
        ToolResult::ok(
            format!("wrote {path}, {} bytes", bytes.len()),
            json!({ "path": path, "bytes": bytes.len() }),
        )
    }

    pub(crate) fn tool_compare(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server opens no files");
        }
        let Some(before) = arguments.get("before").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "compare_files needs `before`");
        };
        let a = match crate::diff::bodies_of(std::path::Path::new(before)) {
            Ok(a) => a,
            Err(reason) => return ToolResult::error("file_error", &reason),
        };
        let b = match arguments.get("after").and_then(Value::as_str) {
            Some(after) => match crate::diff::bodies_of(std::path::Path::new(after)) {
                Ok(b) => b,
                Err(reason) => return ToolResult::error("file_error", &reason),
            },
            None => match &self.session {
                Some(session) => session.shown_bodies(),
                None => return no_document(),
            },
        };
        let rows = crate::diff::diff_bodies(&a, &b);
        let differ = rows
            .iter()
            .filter(|r| r.change != crate::diff::Change::Same)
            .count();
        ToolResult::ok(
            format!("{} bodies compared, {differ} differ", rows.len()),
            serde_json::to_value(&rows).unwrap_or_default(),
        )
    }
}

pub fn flat_schema() -> Value {
    schema(
        json!({
            "body": {"type": "string", "description": "a sheet metal body, such as b3"},
            "path": {"type": "string", "description": "where to save it: .dxf or .svg; left out: not saved"}
        }),
        &["body"],
    )
}

pub fn nesting_schema() -> Value {
    schema(
        json!({
            "parts": {
                "type": "array",
                "description": "sheet metal bodies and how many of each",
                "items": {
                    "type": "object",
                    "properties": {
                        "body": {"type": "string"},
                        "count": {"type": "integer", "minimum": 1}
                    },
                    "required": ["body"]
                }
            },
            "width": {"type": "number", "description": "mm, default 1250"},
            "height": {"type": "number", "description": "mm, default 2500"},
            "gap": {"type": "number", "description": "mm between parts and from the edges, default 5"},
            "turn_step": {"type": "number", "description": "degrees between the turns tried: 90 (default), 45, or 0 to keep parts as drawn"},
            "grain": {"type": "boolean", "description": "parts turn only by 180° to follow the grain"},
            "path": {"type": "string", "description": "where to save the layout as .dxf"}
        }),
        &["parts"],
    )
}

fn body_arg(value: Option<&Value>) -> Option<shapeit_document::StepId> {
    let text = value?.as_str()?;
    shapeit_document::commands::parse_id(text)
        .filter(|(_, f)| f.is_none())
        .map(|(id, _)| id)
}

impl Server {
    fn save_file(&self, path: &str, bytes: &[u8]) -> Result<(), ToolResult> {
        if !self.files {
            return Err(ToolResult::error(
                "files_off",
                "this server writes no files",
            ));
        }
        let path = std::path::Path::new(path);
        let partial = path.with_extension("partial");
        std::fs::write(&partial, bytes)
            .and_then(|()| std::fs::rename(&partial, path))
            .map_err(|e| ToolResult::error("file_error", &e.to_string()))
    }

    pub(crate) fn tool_flat(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &self.session else {
            return no_document();
        };
        let Some(body) = body_arg(arguments.get("body")) else {
            return ToolResult::error("missing_argument", "flat_pattern needs `body`, such as b3");
        };
        let document = session.document();
        if !shapeit_document::sheet::is_sheet(document, body) {
            return ToolResult::error(
                "unsuitable",
                &format!("b{} is not a sheet metal body", body.0),
            );
        }
        let (sheet, flat, findings) = match shapeit_document::sheet::flat_of(document, body) {
            Ok(x) => x,
            Err(why) => return ToolResult::error("sheet_error", &why),
        };
        let mut data = shapeit_document::sheet::flat_json(&sheet, &flat, &findings);
        if let Some(path) = arguments.get("path").and_then(Value::as_str) {
            let bytes = if path.to_lowercase().ends_with(".svg") {
                flat.svg()
            } else if path.to_lowercase().ends_with(".dxf") {
                flat.dxf()
            } else {
                return ToolResult::error("bad_argument", "`path` must end in .dxf or .svg");
            };
            if let Err(e) = self.save_file(path, &bytes) {
                return e;
            }
            data["saved"] = json!(path);
        }
        let size = flat.size();
        ToolResult::ok(
            format!(
                "flat {:.2} × {:.2} mm, {} bends, {} rule notes",
                size[0],
                size[1],
                flat.table.len(),
                findings.len()
            ),
            data,
        )
    }

    pub(crate) fn tool_nesting(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &self.session else {
            return no_document();
        };
        let document = session.document();
        let Some(list) = arguments.get("parts").and_then(Value::as_array) else {
            return ToolResult::error("missing_argument", "nesting needs `parts`");
        };
        let mut parts = Vec::new();
        for item in list {
            let Some(body) = body_arg(item.get("body")) else {
                return ToolResult::error("bad_argument", "each part needs a `body`, such as b3");
            };
            let count = item.get("count").and_then(Value::as_u64).unwrap_or(1) as usize;
            let flat = match shapeit_document::sheet::flat_of(document, body) {
                Ok((_, f, _)) => f,
                Err(why) => return ToolResult::error("sheet_error", &why),
            };
            let Some(part) = flat.nest_part(&format!("b{}", body.0), count) else {
                return ToolResult::error(
                    "sheet_error",
                    &format!("the flat pattern of b{} does not close", body.0),
                );
            };
            parts.push(part);
        }
        let number = |name: &str, default: f64| {
            arguments
                .get(name)
                .and_then(Value::as_f64)
                .unwrap_or(default)
        };
        let stock = shapeit_sheetmetal::nest::Stock {
            width: number("width", 1250.0),
            height: number("height", 2500.0),
            gap: number("gap", 5.0),
            step: number("turn_step", 90.0),
            grain: arguments
                .get("grain")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        };
        let layout = match shapeit_sheetmetal::nest::nest(&parts, &stock) {
            Ok(l) => l,
            Err(e) => return ToolResult::error("bad_argument", &e.detail),
        };
        let mut data = json!({
            "sheets": layout.sheets,
            "usage": layout.usage,
            "placed": layout.placed.iter().map(|p| json!({
                "part": parts[p.part].name,
                "sheet": p.sheet + 1,
                "angle": p.angle,
                "at": p.at,
            })).collect::<Vec<_>>(),
        });
        if let Some(path) = arguments.get("path").and_then(Value::as_str) {
            if !path.to_lowercase().ends_with(".dxf") {
                return ToolResult::error("bad_argument", "`path` must end in .dxf");
            }
            if let Err(e) = self.save_file(path, &layout.dxf(&stock)) {
                return e;
            }
            data["saved"] = json!(path);
        }
        ToolResult::ok(
            format!(
                "{} parts on {} sheets, {:.0}% used",
                layout.placed.len(),
                layout.sheets,
                layout.usage * 100.0
            ),
            data,
        )
    }
}
