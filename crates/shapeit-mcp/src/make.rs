//! Tools of phase 10: printing analysis, moulds and 3MF for slicers.
//! Printers are not reachable from here: sending is the person's button.

use serde_json::{Value, json};
use shapeit_analysis::{Material, Profile, estimate, orient};
use shapeit_core::{Body, MoldOptions};
use shapeit_document::commands::{body_id, parse_id};
use shapeit_document::import::Imported;
use shapeit_document::{Operation, PrintRole, StepId};
use shapeit_io::slicer::{Flavour, Item, Role, Volume};
use shapeit_mesh::Soup;

use crate::show::{no_document, write};
use crate::tools::schema;
use crate::{Server, ToolResult};

pub fn analysis_schema() -> Value {
    schema(
        json!({
            "body": { "type": "string", "description": "A body such as b3." },
            "price": { "type": "number", "minimum": 0, "description": "Per kilogram; default 20." },
            "infill": { "type": "number", "minimum": 0, "maximum": 1, "description": "Default 0.2." },
            "layer": { "type": "number", "minimum": 0.05, "maximum": 1, "description": "Layer height, mm; default 0.2." }
        }),
        &["body"],
    )
}

pub fn mold_schema() -> Value {
    schema(
        json!({
            "body": { "type": "string", "description": "A body such as b3." },
            "margin": { "type": "number", "minimum": 2, "maximum": 50, "description": "Mould wall, mm; default 8." },
            "shrinkage": { "type": "number", "minimum": 0, "maximum": 20, "description": "Percent; default 0.5." },
            "pour": { "type": "number", "minimum": 0, "maximum": 20, "description": "Pouring channel diameter, mm; 0 for none." },
            "pins": { "type": "boolean", "description": "Alignment pins; default true." }
        }),
        &["body"],
    )
}

pub fn slicer_schema() -> Value {
    schema(
        json!({
            "path": { "type": "string", "description": "The .3mf file to write." },
            "slicer": { "type": "string", "enum": ["orca", "prusa"], "description": "orca (also Bambu Studio; default) or prusa." }
        }),
        &["path"],
    )
}

fn soup(body: &Body) -> Option<Soup> {
    let (lo, hi) = body.bounding_box();
    let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max);
    let (points, triangles, _) = body.triangles((size * 2e-3).max(2e-3)).ok()?;
    Some(Soup { points, triangles })
}

fn body_arg(
    arguments: &Value,
    bodies: &std::collections::BTreeMap<StepId, Body>,
) -> Result<(StepId, Body), ToolResult> {
    let name = arguments.get("body").and_then(Value::as_str).unwrap_or("");
    parse_id(name)
        .filter(|(_, face)| face.is_none())
        .and_then(|(id, _)| bodies.get(&id).map(|b| (id, b.clone())))
        .ok_or_else(|| {
            ToolResult::error(
                "unknown_body",
                &format!("there is no body \"{name}\"; `list` names them"),
            )
        })
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Server {
    pub(crate) fn tool_print_analysis(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let (_, body) = match body_arg(arguments, &session.bodies()) {
            Ok(found) => found,
            Err(e) => return e,
        };
        let number = |name: &str, default: f64| {
            arguments
                .get(name)
                .and_then(Value::as_f64)
                .unwrap_or(default)
        };
        let Some(soup) = soup(&body) else {
            return ToolResult::error("failed", "the body cannot be turned into a mesh");
        };
        let found = match orient(&soup, 45.0, 5) {
            Ok(found) => found,
            Err(e) => return ToolResult::error("failed", &format!("{e:?}")),
        };
        let mass = body.mass_properties(0.05);
        let mut profile = Profile::default();
        profile.infill = number("infill", profile.infill).clamp(0.0, 1.0);
        profile.layer_height = number("layer", profile.layer_height).clamp(0.05, 1.0);
        let material = Material {
            density: 1.24,
            price: number("price", 20.0).max(0.0),
        };
        let print = match estimate(
            mass.volume,
            mass.area,
            (mass.max[2] - mass.min[2]).max(0.1),
            &profile,
            material,
        ) {
            Ok(e) => e,
            Err(e) => return ToolResult::error("failed", &format!("{e:?}")),
        };
        let orientations: Vec<Value> = found
            .iter()
            .map(|o| {
                json!({
                    "down": o.down.map(round),
                    "overhang_mm2": round(o.overhang),
                    "contact_mm2": round(o.contact),
                    "height_mm": round(o.height),
                })
            })
            .collect();
        ToolResult::ok(
            format!(
                "{:.1} g, cost {:.2}, about {:.0} min",
                print.mass,
                print.cost,
                print.time / 60.0
            ),
            json!({
                "orientations": orientations,
                "mass_g": round(print.mass),
                "cost": round(print.cost),
                "minutes": round(print.time / 60.0),
            }),
        )
    }

    pub(crate) fn tool_make_mold(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let (part, body) = match body_arg(arguments, &session.bodies()) {
            Ok(found) => found,
            Err(e) => return e,
        };
        let mut options = MoldOptions::default();
        let number = |name: &str| arguments.get(name).and_then(Value::as_f64);
        options.margin = number("margin").unwrap_or(options.margin);
        options.shrinkage = number("shrinkage").unwrap_or(options.shrinkage);
        options.pour = number("pour").unwrap_or(options.pour);
        if let Some(pins) = arguments.get("pins").and_then(Value::as_bool) {
            options.pins = pins;
        }
        let mold = match body.mold(&options) {
            Ok(mold) => mold,
            Err(e) => return ToolResult::error("failed", &e.to_string()),
        };
        let mut steps = Vec::new();
        for (name, half) in [("Mould, lower", &mold.lower), ("Mould, upper", &mold.upper)] {
            let Ok((points, triangles, faces)) = half.triangles(0.05) else {
                return ToolResult::error("failed", "a half cannot be turned into a mesh");
            };
            let data = Imported::mesh(&Soup { points, triangles }, &faces);
            steps.push((
                name.to_owned(),
                Operation::Import {
                    name: name.to_owned(),
                    data,
                },
            ));
        }
        let ids = match session.add_imported("Mould", steps) {
            Ok(ids) => ids,
            Err((code, message)) => return ToolResult::error(&code, &message),
        };
        if let Err((code, message)) = session.change_looks("Mould", |d| {
            d.look_mut(part).hidden = true;
            Ok(())
        }) {
            return ToolResult::error(&code, &message);
        }
        let names: Vec<String> = ids.into_iter().map(body_id).collect();
        ToolResult::ok(
            format!("the mould is {} and {}", names[0], names[1]),
            json!({ "bodies": names, "undercut_mm2": round(mold.undercut) }),
        )
    }

    pub(crate) fn tool_export_slicer(&mut self, arguments: &Value) -> ToolResult {
        let Some(session) = &mut self.session else {
            return no_document();
        };
        let Some(path) = arguments.get("path").and_then(Value::as_str) else {
            return ToolResult::error("missing_argument", "export_slicer needs `path`");
        };
        let flavour = match arguments.get("slicer").and_then(Value::as_str) {
            None | Some("orca") => Flavour::Orca,
            Some("prusa") => Flavour::Prusa,
            Some(other) => {
                return ToolResult::error(
                    "bad_argument",
                    &format!("there is no slicer \"{other}\"; orca or prusa"),
                );
            }
        };
        let bodies = session.bodies();
        let document = session.document();
        let mut volumes = Vec::new();
        for (id, body) in &bodies {
            let look = document.looks.get(id);
            if look.is_some_and(|l| l.hidden) {
                continue;
            }
            let Some(soup) = soup(body) else { continue };
            volumes.push(Volume {
                name: document.body_name(*id),
                soup,
                role: match look.map(|l| l.print).unwrap_or_default() {
                    PrintRole::Part => Role::Part,
                    PrintRole::Modifier => Role::Modifier,
                    PrintRole::SupportBlocker => Role::SupportBlocker,
                    PrintRole::SupportEnforcer => Role::SupportEnforcer,
                },
                extruder: look.map_or(0, |l| l.extruder),
                ..Volume::default()
            });
        }
        let count = volumes.len();
        let items: Vec<Item> = if volumes.iter().any(|v| v.role != Role::Part) {
            vec![Item {
                name: "Model".into(),
                volumes,
            }]
        } else {
            volumes
                .into_iter()
                .map(|v| Item {
                    name: v.name.clone(),
                    volumes: vec![v],
                })
                .collect()
        };
        let bytes = match shapeit_io::slicer::write(flavour, &items) {
            Ok(bytes) => bytes,
            Err(e) => return ToolResult::error("failed", &e.0),
        };
        if let Err(e) = write(std::path::Path::new(path), &bytes) {
            return e;
        }
        ToolResult::ok(
            format!("wrote {count} bodies to {path}"),
            json!({ "path": path, "bodies": count }),
        )
    }
}
