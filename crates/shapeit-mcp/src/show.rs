//! Tools of materials and showing (plan фаза 9, Д-13, Д-14, Д-38):
//! choosing materials and the scene, pictures, recordings, the HTML viewer
//! and AR files.

use base64::Engine;
use serde_json::{Value, json};
use shapeit_document::StepId;
use shapeit_document::commands::body_id;
use shapeit_render::camera::StandardView;
use shapeit_showcase::{ShownBody, anim, viewer};

use crate::session::Session;
use crate::tools::schema;
use crate::{Server, ToolResult};

pub(crate) fn no_document() -> ToolResult {
    ToolResult::error(
        "no_document",
        "no document is open; call `open` with a path first",
    )
}

/// The user's own environments, when there is a ShapeIt folder.
fn environments() -> Option<std::path::PathBuf> {
    shapeit_settings::Paths::detect()
        .ok()
        .map(|p| p.environments_dir())
}

/// The user's own materials from their folder.
fn own_materials() -> Vec<shapeit_materials::Material> {
    let Some(dir) = shapeit_settings::Paths::detect()
        .ok()
        .map(|p| p.materials_dir())
    else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("shapeit-material") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(list) = shapeit_materials::read(&text)
        {
            out.extend(list);
        }
    }
    out
}

/// The shown bodies of the session with their meshes.
pub(crate) fn shown(session: &mut Session) -> Vec<ShownBody> {
    let ids: Vec<StepId> = session.bodies().keys().copied().collect();
    let mut meshes = Vec::new();
    for id in ids {
        if let Some((mesh, mass)) = session.mesh(id) {
            meshes.push((id, mesh.clone(), mass.volume));
        }
    }
    shapeit_showcase::shown(
        session.document(),
        meshes.iter().map(|(id, m, v)| (*id, m, *v)),
    )
}

fn view_arg(arguments: &Value) -> Result<StandardView, ToolResult> {
    let name = arguments
        .get("view")
        .and_then(Value::as_str)
        .unwrap_or("isometric");
    Ok(match name {
        "isometric" | "iso" => StandardView::Isometric,
        "front" => StandardView::Front,
        "back" => StandardView::Back,
        "left" => StandardView::Left,
        "right" => StandardView::Right,
        "top" => StandardView::Top,
        "bottom" => StandardView::Bottom,
        other => {
            return Err(ToolResult::error(
                "bad_argument",
                &format!(
                    "there is no view \"{other}\"; isometric, front, back, left, right, top or bottom"
                ),
            ));
        }
    })
}

fn flag(arguments: &Value, name: &str) -> bool {
    arguments
        .get(name)
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn size(arguments: &Value, name: &str, default: u32, max: u32) -> u32 {
    arguments
        .get(name)
        .and_then(Value::as_u64)
        .map_or(default, |n| (n as u32).clamp(16, max))
}

fn path_arg<'a>(arguments: &'a Value, tool: &str) -> Result<&'a str, ToolResult> {
    arguments
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolResult::error("missing_argument", &format!("{tool} needs `path`")))
}

/// Writes `bytes` to `path` through a `.partial` file, so a half-written
/// file never takes its name.
pub(crate) fn write(path: &std::path::Path, bytes: &[u8]) -> Result<(), ToolResult> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = std::path::PathBuf::from(partial);
    std::fs::write(&partial, bytes)
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            ToolResult::error("file_error", &format!("{}: {e}", path.display()))
        })
}

fn colour_arg(value: &Value) -> Result<Option<[u8; 3]>, ToolResult> {
    if value.is_null() {
        return Ok(None);
    }
    let text = value.as_str().unwrap_or("");
    let hex = text.strip_prefix('#').unwrap_or(text);
    let ok = hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err(ToolResult::error(
            "bad_argument",
            "a colour is written #rrggbb, or null for the material's own",
        ));
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    Ok(Some([byte(0), byte(2), byte(4)]))
}

fn group_name(group: shapeit_materials::Group) -> &'static str {
    use shapeit_materials::Group;
    match group {
        Group::Metal => "metal",
        Group::Plastic => "plastic",
        Group::Wood => "wood",
        Group::Glass => "glass",
        Group::Stone => "stone",
        Group::Rubber => "rubber",
        Group::Other => "other",
    }
}

pub fn materials_schema() -> Value {
    schema(
        json!({
            "group": { "type": "string", "enum": ["metal", "plastic", "wood", "glass", "stone", "rubber", "other"], "description": "Only this group." }
        }),
        &[],
    )
}

pub fn set_material_schema() -> Value {
    schema(
        json!({
            "bodies": { "type": "array", "items": { "type": "string" }, "description": "Bodies such as b3." },
            "material": { "type": "string", "description": "A material id `materials` lists; \"default\" takes it away." },
            "colour": { "type": ["string", "null"], "description": "#rrggbb over the material's colour; null for the material's own." },
            "extruder": { "type": "integer", "minimum": 0, "maximum": 16, "description": "The printer's extruder; 0 for the first." },
            "print": { "type": "string", "enum": ["part", "modifier", "support_blocker", "support_enforcer"], "description": "Printed, or only telling the slicer about what is." }
        }),
        &["bodies"],
    )
}

pub fn scene_schema() -> Value {
    schema(
        json!({
            "environment": { "type": "string", "description": "studio, outdoor, workshop, showroom, or user:<name> for the person's own .hdr." },
            "exposure": { "type": "number", "minimum": -4, "maximum": 4, "description": "Stops brighter or darker." },
            "rotation": { "type": "number", "description": "Turn of the environment round Z, degrees." }
        }),
        &[],
    )
}

pub fn image_schema() -> Value {
    schema(
        json!({
            "size": { "type": "integer", "minimum": crate::tools::MIN_IMAGE, "maximum": crate::tools::MAX_IMAGE, "description": "Side in pixels; default 256." },
            "realistic": { "type": "boolean", "description": "Materials lit by the scene's environment instead of the modelling view." },
            "view": { "type": "string", "description": "isometric (default), front, back, left, right, top or bottom." }
        }),
        &[],
    )
}

pub fn save_image_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "The .png file to write." },
            "width": { "type": "integer", "minimum": 16, "maximum": shapeit_showcase::MAX_SIDE, "description": "Default 1920." },
            "height": { "type": "integer", "minimum": 16, "maximum": shapeit_showcase::MAX_SIDE, "description": "Default 1080." },
            "realistic": { "type": "boolean", "description": "Default true." },
            "transparent": { "type": "boolean", "description": "A see-through background." },
            "view": { "type": "string", "description": "isometric (default), front, back, left, right, top or bottom." }
        }),
        &["path"],
    )
}

pub fn record_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "A .gif or .webm file; the extension chooses." },
            "motion": { "type": "string", "enum": ["orbit", "history"], "description": "The camera round the model (default), or the model built step by step." },
            "degrees": { "type": "number", "description": "How far an orbit turns; default 360." },
            "width": { "type": "integer", "minimum": 16, "maximum": 3840, "description": "Default 640." },
            "height": { "type": "integer", "minimum": 16, "maximum": 2160, "description": "Default 480." },
            "fps": { "type": "integer", "minimum": 1, "maximum": 60, "description": "Default 20 for GIF, 30 for video." },
            "seconds": { "type": "number", "minimum": 0.1, "maximum": 120, "description": "Default 4." },
            "realistic": { "type": "boolean", "description": "Default true." },
            "view": { "type": "string", "description": "Where the camera starts; isometric by default." }
        }),
        &["path"],
    )
}

pub fn viewer_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "The .html file to write." },
            "title": { "type": "string", "description": "Shown at the top; the file's name by default." },
            "ar": { "type": "boolean", "description": "Write the AR files beside it and show the AR button." }
        }),
        &["path"],
    )
}

pub fn ar_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "The .usdz file to write; a .glb of the same name goes beside it for Android." }
        }),
        &["path"],
    )
}

impl Server {
    pub(crate) fn tool_materials(&mut self, arguments: &Value) -> ToolResult {
        let group = arguments.get("group").and_then(Value::as_str);
        let document = self
            .session
            .as_ref()
            .map(|s| s.document().materials.clone());
        let mut list: Vec<shapeit_materials::Material> = shapeit_materials::library().to_vec();
        list.extend(own_materials());
        list.extend(document.unwrap_or_default());
        let mut seen = std::collections::BTreeSet::new();
        let items: Vec<Value> = list
            .into_iter()
            .filter(|m| seen.insert(m.id.clone()))
            .filter(|m| group.is_none_or(|g| g == group_name(m.group)))
            .map(|m| {
                let [r, g, b] = m.look.colour;
                json!({
                    "id": m.id,
                    "name": m.name,
                    "group": group_name(m.group),
                    "colour": format!("#{r:02x}{g:02x}{b:02x}"),
                    "density_g_cm3": m.density,
                    "price_per_kg": (m.price > 0.0).then_some(m.price),
                    "own": !m.is_builtin(),
                })
            })
            .collect();
        ToolResult::ok(
            format!("{} materials", items.len()),
            json!({ "materials": items }),
        )
    }

    pub(crate) fn tool_set_material(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(names) = arguments.get("bodies").and_then(Value::as_array) else {
            return ToolResult::error("missing_argument", "set_material needs `bodies`");
        };
        let mut ids = Vec::new();
        for name in names {
            let id = name
                .as_str()
                .and_then(shapeit_document::commands::parse_id)
                .filter(|(_, f)| f.is_none())
                .map(|(id, _)| id);
            match id {
                Some(id) if session.bodies().contains_key(&id) => ids.push(id),
                _ => {
                    return ToolResult::error(
                        "unknown_body",
                        &format!("there is no body {name}; `list` names them"),
                    );
                }
            }
        }
        if ids.is_empty() {
            return ToolResult::error("missing_argument", "name at least one body");
        }
        let material = arguments.get("material").and_then(Value::as_str);
        let colour = match arguments.get("colour") {
            Some(v) => match colour_arg(v) {
                Ok(c) => Some(c),
                Err(e) => return e,
            },
            None => None,
        };
        let extruder = arguments.get("extruder").and_then(Value::as_u64);
        if extruder.is_some_and(|e| e > 16) {
            return ToolResult::error("bad_argument", "extruders are 0 to 16");
        }
        let print = match arguments.get("print") {
            Some(v) => match serde_json::from_value::<shapeit_document::PrintRole>(v.clone()) {
                Ok(role) => Some(role),
                Err(_) => {
                    return ToolResult::error(
                        "bad_argument",
                        "`print` is part, modifier, support_blocker or support_enforcer",
                    );
                }
            },
            None => None,
        };
        if material.is_none() && colour.is_none() && extruder.is_none() && print.is_none() {
            return ToolResult::error(
                "missing_argument",
                "give `material`, `colour`, `extruder` or `print`",
            );
        }
        let own = own_materials();
        let result = session.change_looks("Material", |d| {
            for &id in &ids {
                if let Some(m) = material {
                    d.set_material(id, m, &own)
                        .map_err(|e| ("unknown_material".to_string(), e))?;
                }
                if let Some(c) = colour {
                    d.look_mut(id).colour = c;
                }
                if let Some(e) = extruder {
                    d.look_mut(id).extruder = e as u8;
                }
                if let Some(p) = print {
                    d.look_mut(id).print = p;
                }
            }
            Ok(())
        });
        if let Err((code, message)) = result {
            return ToolResult::error(&code, &message);
        }
        let bodies = shown(session);
        let report: Vec<Value> = bodies
            .iter()
            .filter(|b| ids.contains(&b.id))
            .map(|b| {
                json!({
                    "body": body_id(b.id),
                    "material": b.material,
                    "mass_g": (b.mass > 0.0).then_some((b.mass * 100.0).round() / 100.0),
                })
            })
            .collect();
        ToolResult::ok(
            format!("{} bodies changed", report.len()),
            json!({ "bodies": report }),
        )
    }

    pub(crate) fn tool_scene(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let environment = arguments.get("environment").and_then(Value::as_str);
        let exposure = arguments.get("exposure").and_then(Value::as_f64);
        let rotation = arguments.get("rotation").and_then(Value::as_f64);
        if let Some(e) = environment
            && shapeit_materials::Environment::from_id(e).is_none()
            && !e.starts_with(shapeit_materials::USER)
        {
            return ToolResult::error(
                "bad_argument",
                "the environment is studio, outdoor, workshop, showroom or user:<name>",
            );
        }
        if environment.is_some() || exposure.is_some() || rotation.is_some() {
            let result = session.change_looks("Scene", |d| {
                if let Some(e) = environment {
                    d.scene.environment = e.to_string();
                }
                if let Some(x) = exposure {
                    d.scene.exposure = x.clamp(-4.0, 4.0) as f32;
                }
                if let Some(r) = rotation {
                    d.scene.rotation = r.rem_euclid(360.0) as f32;
                }
                Ok(())
            });
            if let Err((code, message)) = result {
                return ToolResult::error(&code, &message);
            }
        }
        let scene = &session.document().scene;
        let (_, note) = shapeit_showcase::lighting(scene, environments().as_deref(), true);
        let mut data = json!({
            "environment": scene.environment,
            "exposure": scene.exposure,
            "rotation": scene.rotation,
        });
        if let Some(note) = note {
            data["note"] = json!(note);
        }
        ToolResult::ok(
            format!(
                "environment {}, exposure {:+.1}, turned {:.0}°",
                scene.environment, scene.exposure, scene.rotation
            ),
            data,
        )
    }

    pub(crate) fn tool_viewport_image(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let side = size(
            arguments,
            "size",
            crate::tools::IMAGE,
            crate::tools::MAX_IMAGE,
        )
        .max(crate::tools::MIN_IMAGE);
        let view = match view_arg(arguments) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let realistic = flag(arguments, "realistic");
        match picture(session, view, side, side, realistic, false) {
            Ok(png) => {
                let mut result = ToolResult::ok(
                    format!("{side}×{side} view of all bodies"),
                    json!({ "size": side }),
                );
                result.image = Some(base64::engine::general_purpose::STANDARD.encode(png));
                result
            }
            Err(e) => ToolResult::error("no_image", &e),
        }
    }

    pub(crate) fn tool_save_image(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server writes no files");
        }
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let path = match path_arg(arguments, "save_image") {
            Ok(p) => p.to_string(),
            Err(e) => return e,
        };
        let view = match view_arg(arguments) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let width = size(arguments, "width", 1920, shapeit_showcase::MAX_SIDE);
        let height = size(arguments, "height", 1080, shapeit_showcase::MAX_SIDE);
        let realistic = arguments
            .get("realistic")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let png = match picture(
            session,
            view,
            width,
            height,
            realistic,
            flag(arguments, "transparent"),
        ) {
            Ok(png) => png,
            Err(e) => return ToolResult::error("no_image", &e),
        };
        if let Err(e) = write(std::path::Path::new(&path), &png) {
            return e;
        }
        ToolResult::ok(
            format!("wrote {path}, {width}×{height}"),
            json!({ "path": path, "width": width, "height": height, "bytes": png.len() }),
        )
    }

    pub(crate) fn tool_record(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server writes no files");
        }
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let path = match path_arg(arguments, "record") {
            Ok(p) => p.to_string(),
            Err(e) => return e,
        };
        let format = match std::path::Path::new(&path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("gif") => anim::Format::Gif,
            Some("webm") => anim::Format::Webm,
            _ => return ToolResult::error("unknown_format", "a recording is a .gif or .webm file"),
        };
        let view = match view_arg(arguments) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let history = arguments.get("motion").and_then(Value::as_str) == Some("history");
        let stages = if history {
            anim::history_stages(session.document(), 40)
        } else {
            vec![shown(session)]
        };
        if stages.iter().all(Vec::is_empty) {
            return ToolResult::error("nothing_to_record", "no body is shown");
        }
        let camera = match stages.last() {
            Some(last) => shapeit_showcase::framed(last, view),
            None => shapeit_showcase::framed(&[], view),
        };
        let recording = anim::Recording {
            motion: if history {
                anim::Motion::History
            } else {
                anim::Motion::Orbit {
                    degrees: arguments
                        .get("degrees")
                        .and_then(Value::as_f64)
                        .unwrap_or(360.0),
                }
            },
            format,
            width: size(arguments, "width", 640, 3840),
            height: size(arguments, "height", 480, 2160),
            fps: arguments
                .get("fps")
                .and_then(Value::as_u64)
                .map_or(if format == anim::Format::Gif { 20 } else { 30 }, |n| {
                    (n as u32).clamp(1, 60)
                }),
            seconds: arguments
                .get("seconds")
                .and_then(Value::as_f64)
                .map_or(4.0, |s| s.clamp(0.1, 120.0) as f32),
            transparent: false,
            camera,
        };
        let realistic = arguments
            .get("realistic")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let (lighting, _) = shapeit_showcase::lighting(
            &session.document().scene,
            environments().as_deref(),
            realistic,
        );
        let palette = match shapeit_showcase::default_palette() {
            Ok(p) => p,
            Err(e) => return ToolResult::error("no_image", &e),
        };
        let progress = anim::Progress::default();
        let bytes = match anim::record(&stages, &recording, &palette, &lighting, &progress) {
            Ok(b) => b,
            Err(e) => return ToolResult::error("record_failed", &e),
        };
        if let Err(e) = write(std::path::Path::new(&path), &bytes) {
            return e;
        }
        ToolResult::ok(
            format!(
                "wrote {path}: {} frames, {}×{}",
                recording.frames(),
                recording.width,
                recording.height
            ),
            json!({ "path": path, "frames": recording.frames(), "bytes": bytes.len() }),
        )
    }

    pub(crate) fn tool_export_viewer(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server writes no files");
        }
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let path = match path_arg(arguments, "export_viewer") {
            Ok(p) => std::path::PathBuf::from(p),
            Err(e) => return e,
        };
        let bodies = shown(session);
        if bodies.is_empty() {
            return ToolResult::error("nothing_to_export", "no body is shown");
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("model")
            .to_string();
        let mut text = viewer::Text {
            title: arguments
                .get("title")
                .and_then(Value::as_str)
                .map_or_else(|| stem.clone(), str::to_string),
            ..viewer::Text::default()
        };
        text.subtitle = format!("{} parts", bodies.len());
        text.notes = shapeit_document::drawing::pmi(session.document())
            .into_iter()
            .map(|(at, text)| viewer::Label { at, text })
            .collect();
        let unit = session.document().units;
        let units = viewer::Units {
            name: unit.name().to_string(),
            per_unit: unit.millimetres(),
            decimals: 2,
            comma: false,
        };
        let mut written = vec![path.display().to_string()];
        let ar = if flag(arguments, "ar") {
            let usdz = path.with_extension("usdz");
            let glb = path.with_extension("glb");
            if let Err(e) = write(&usdz, &shapeit_showcase::usdz::write(&bodies)) {
                return e;
            }
            if let Err(e) = write(&glb, &shapeit_showcase::glb::write(&bodies, false)) {
                return e;
            }
            written.push(usdz.display().to_string());
            written.push(glb.display().to_string());
            let name = |p: &std::path::Path| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string()
            };
            Some(viewer::Ar {
                usdz: name(&usdz),
                glb: name(&glb),
            })
        } else {
            None
        };
        let html = viewer::html(&bodies, &text, &units, "en", ar.as_ref());
        if let Err(e) = write(&path, html.as_bytes()) {
            return e;
        }
        ToolResult::ok(
            format!("wrote {}", written.join(", ")),
            json!({ "files": written, "bytes": html.len() }),
        )
    }

    pub(crate) fn tool_export_ar(&mut self, arguments: &Value) -> ToolResult {
        if !self.files {
            return ToolResult::error("files_off", "this server writes no files");
        }
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let path = match path_arg(arguments, "export_ar") {
            Ok(p) => std::path::PathBuf::from(p).with_extension("usdz"),
            Err(e) => return e,
        };
        let bodies = shown(session);
        if bodies.is_empty() {
            return ToolResult::error("nothing_to_export", "no body is shown");
        }
        let glb = path.with_extension("glb");
        if let Err(e) = write(&path, &shapeit_showcase::usdz::write(&bodies)) {
            return e;
        }
        if let Err(e) = write(&glb, &shapeit_showcase::glb::write(&bodies, false)) {
            return e;
        }
        ToolResult::ok(
            format!("wrote {} and {}", path.display(), glb.display()),
            json!({ "files": [path.display().to_string(), glb.display().to_string()] }),
        )
    }
}

/// A picture of the shown bodies as PNG.
fn picture(
    session: &mut Session,
    view: StandardView,
    width: u32,
    height: u32,
    realistic: bool,
    transparent: bool,
) -> Result<Vec<u8>, String> {
    let bodies = shown(session);
    let palette = shapeit_showcase::default_palette()?;
    let (lighting, _) = shapeit_showcase::lighting(
        &session.document().scene,
        environments().as_deref(),
        realistic,
    );
    let picture = shapeit_showcase::Picture {
        camera: shapeit_showcase::framed(&bodies, view),
        width,
        height,
        lighting,
        transparent,
    };
    shapeit_showcase::picture_png(&bodies, &picture, &palette)
}
