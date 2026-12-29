//! Subdivision bodies (plan phase 16, Д-25): a step holds the cage; its
//! edits change that step, so everything after it follows.

use serde_json::Value;
use shapeit_core::{Body, CoreError, ErrorKind};
use shapeit_subd::Cage;

use crate::commands::{Command, CommandError, Spec, arg, body, number, optional, vector};
use crate::model::{Document, Operation, StepId};

pub static SPECS: &[Spec] = &[
    Spec {
        name: "subd.new",
        summary: "A smooth body from a cage.",
        args: &[
            optional("shape", "string", "", "box"),
            optional("size", "vector", "mm", "[40,40,40]"),
            optional("at", "vector", "mm", "[0,0,0]"),
        ],
    },
    Spec {
        name: "subd.extrude",
        summary: "Push a face of the cage out.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("distance", "number", "mm"),
            optional("mirror", "boolean", "", "false"),
        ],
    },
    Spec {
        name: "subd.move",
        summary: "Move a face.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("offset", "vector", "mm"),
            optional("mirror", "boolean", "", "false"),
        ],
    },
    Spec {
        name: "subd.scale",
        summary: "Widen or narrow a face.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("factor", "number", ""),
            optional("mirror", "boolean", "", "false"),
        ],
    },
    Spec {
        name: "subd.move_point",
        summary: "Move the cage point nearest `at`.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("offset", "vector", "mm"),
            optional("mirror", "boolean", "", "false"),
        ],
    },
    Spec {
        name: "subd.move_edge",
        summary: "Move the cage edge nearest `at`.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("offset", "vector", "mm"),
            optional("mirror", "boolean", "", "false"),
        ],
    },
    Spec {
        name: "subd.crease_edge",
        summary: "Sharpen or smooth the cage edge nearest `at`.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            optional("sharp", "boolean", "", "true"),
            optional("mirror", "boolean", "", "false"),
        ],
    },
    Spec {
        name: "subd.bridge",
        summary: "Join two faces with walls.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("to", "vector", "mm"),
        ],
    },
    Spec {
        name: "subd.loop",
        summary: "Cut a loop through a face, across axis x, y or z.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("axis", "string", ""),
        ],
    },
    Spec {
        name: "subd.crease",
        summary: "Sharpen or smooth the rim of a face.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            optional("sharp", "boolean", "", "true"),
            optional("mirror", "boolean", "", "false"),
        ],
    },
];

pub fn is_subd_command(name: &str) -> bool {
    name.starts_with("subd.")
}

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

/// The cage of the step `id`.
pub fn cage_of(document: &Document, id: StepId) -> Option<&Cage> {
    match document.step(id).map(|s| &s.operation) {
        Some(Operation::Subd { cage }) => Some(cage),
        _ => None,
    }
}

/// The most patches kept exact; past that the kernel is too slow to mesh
/// them on every change.
const MAX_PATCHES: usize = 600;

/// The body of a cage: its surface in patches, or as a fine mesh when the
/// cage is too large or the kernel does not take the patches.
pub(crate) fn build(cage: &Cage) -> Result<Body, CoreError> {
    let invalid = |e| CoreError::new(ErrorKind::InvalidInput, e);
    let corners: usize = cage.faces.iter().map(Vec::len).sum();
    if corners <= MAX_PATCHES
        && let Ok(exact) = Body::from_patches(&cage.patches().map_err(invalid)?)
    {
        return Ok(exact);
    }
    let surface = cage.surface().map_err(invalid)?;
    Body::from_triangles(&surface.points, &surface.triangles)
}

pub(crate) fn command(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Command, CommandError> {
    let missing = spec
        .args
        .iter()
        .find(|a| a.default.is_none() && args.get(a.name).is_none_or(Value::is_null));
    if let Some(a) = missing {
        return Err(CommandError::new(
            "missing_argument",
            format!("{} needs `{}`", spec.name, a.name),
        ));
    }
    let done = |replaces, cage, details| Command {
        replaces,
        operation: Operation::Subd { cage },
        details,
        source: None,
    };
    if spec.name == "subd.new" {
        let shape = args.get("shape").and_then(Value::as_str).unwrap_or("box");
        let size = vector(spec, args, "size", [40.0; 3])?;
        let at = vector(spec, args, "at", [0.0; 3])?;
        let cage = match shape {
            "box" => Cage::cuboid(size, at),
            "cylinder" => Cage::cylinder(size[0] / 2.0, size[2], at),
            _ => return Err(bad("`shape` is box or cylinder")),
        }
        .map_err(bad)?;
        return Ok(done(None, cage, Value::Null));
    }
    let id = body(document, args.get("body").unwrap_or(&Value::Null), "body")?;
    let mut cage = cage_of(document, id)
        .cloned()
        .ok_or_else(|| bad("`body` must be a body made by subd.new"))?;
    let at = vector(spec, args, "at", [0.0; 3])?;
    let flag =
        |name: &str, default: bool| args.get(name).and_then(Value::as_bool).unwrap_or(default);
    if matches!(
        spec.name,
        "subd.move_point" | "subd.move_edge" | "subd.crease_edge"
    ) {
        let mirror = flag("mirror", false);
        if spec.name == "subd.crease_edge" {
            let edge = cage.edge_near(at).map_err(bad)?;
            let sharp = flag("sharp", true);
            cage.crease_edge(edge, sharp);
            if mirror {
                let twin = |i| {
                    cage.mirrored_point(i)
                        .ok_or_else(|| bad("there is no edge mirrored over x = 0"))
                };
                let other = (twin(edge.0)?, twin(edge.1)?);
                cage.crease_edge(other, sharp);
            }
        } else {
            let picked = if spec.name == "subd.move_point" {
                vec![cage.point_near(at).map_err(bad)?]
            } else {
                let edge = cage.edge_near(at).map_err(bad)?;
                vec![edge.0, edge.1]
            };
            let offset = vector(spec, args, "offset", [0.0; 3])?;
            cage.move_points(&picked, offset, mirror).map_err(bad)?;
        }
        cage.check().map_err(bad)?;
        let faces = cage.faces.len();
        return Ok(done(Some(id), cage, serde_json::json!({ "faces": faces })));
    }
    let face = cage.face_at(at).map_err(bad)?;
    let mirrored = if flag("mirror", false) {
        let other = cage
            .mirrored_face(face)
            .ok_or_else(|| bad("there is no face mirrored over x = 0"))?;
        (other != face).then_some(other)
    } else {
        None
    };
    let offset = match spec.name {
        "subd.move" => vector(spec, args, "offset", [0.0; 3])?,
        _ => [0.0; 3],
    };
    let faces = [(face, offset)]
        .into_iter()
        .chain(mirrored.map(|f| (f, [-offset[0], offset[1], offset[2]])));
    let faces = faces.into_iter().filter(|_| spec.name != "subd.bridge");
    for (face, offset) in faces {
        match spec.name {
            "subd.extrude" => cage.extrude(face, number(spec, args, "distance", 0.0)?),
            "subd.move" => cage.move_face(face, offset),
            "subd.scale" => cage.scale_face(face, number(spec, args, "factor", 1.0)?),
            "subd.crease" => cage.crease_face(face, flag("sharp", true)),
            "subd.loop" => {
                let axis = match args.get("axis").and_then(Value::as_str) {
                    Some("x") => 0,
                    Some("y") => 1,
                    Some("z") => 2,
                    _ => return Err(bad("`axis` is x, y or z")),
                };
                cage.loop_cut(face, axis)
            }
            _ => return Err(CommandError::new("unknown_command", spec.name)),
        }
        .map_err(bad)?;
    }
    if spec.name == "subd.bridge" {
        let to = cage
            .face_at(vector(spec, args, "to", [0.0; 3])?)
            .map_err(bad)?;
        cage.bridge(face, to).map_err(bad)?;
    }
    cage.check().map_err(bad)?;
    let faces = cage.faces.len();
    Ok(done(Some(id), cage, serde_json::json!({ "faces": faces })))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::commands::body_id;
    use crate::regen::Model;
    use serde_json::json;

    fn run(document: &mut Document, name: &str, args: Value) -> StepId {
        let command = crate::commands::command(document, name, &args).unwrap();
        match command.replaces {
            Some(id) => {
                let step = document.steps.iter_mut().find(|s| s.id == id).unwrap();
                step.operation = command.operation;
                id
            }
            None => document.push(command.operation),
        }
    }

    fn volume(model: &Model, id: StepId) -> f64 {
        model.bodies()[&id].mass_properties(0.1).volume
    }

    #[test]
    fn a_cage_is_edited_and_what_follows_is_rebuilt() {
        let mut d = Document::default();
        let id = run(
            &mut d,
            "subd.new",
            json!({"size": [40, 40, 40], "at": [-20, -20, 0]}),
        );
        // A hole drilled through it afterwards stays through it.
        run(
            &mut d,
            "model.cylinder",
            json!({"radius": 4, "height": 100, "at": [0, 0, -20]}),
        );
        let drill = d.steps.last().unwrap().id;
        run(
            &mut d,
            "model.subtract",
            json!({"target": body_id(id), "tools": [body_id(drill)]}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert!(model.states().iter().all(|s| s.error.is_none()));
        let before = volume(&model, id);

        let edit = json!({"body": body_id(id), "at": [15, 0, 20], "distance": 15, "mirror": true});
        run(&mut d, "subd.extrude", edit);
        assert_eq!(d.steps.len(), 3, "an edit changes the step, it adds none");
        assert_eq!(cage_of(&d, id).unwrap().faces.len(), 14);
        model.rebuild_all(&d);
        assert!(model.states().iter().all(|s| s.error.is_none()));
        assert!(volume(&model, id) > before);
    }

    #[test]
    fn a_smooth_body_has_exact_surfaces() {
        let cuboid = Cage::cuboid([20.0; 3], [-10.0; 3]).unwrap();
        let mut bridged = cuboid.clone();
        for face in [1, 0] {
            bridged.extrude(face, 4.0).unwrap();
            bridged.scale_face(face, 0.5).unwrap();
        }
        bridged.bridge(1, 0).unwrap();
        let cylinder = Cage::cylinder(10.0, 20.0, [0.0; 3]).unwrap();
        for (name, cage) in [("box", cuboid), ("hole", bridged), ("cylinder", cylinder)] {
            let body = build(&cage).unwrap();
            assert!(
                body.is_exact(),
                "{name}: {:?}",
                Body::from_patches(&cage.patches().unwrap()).err()
            );
            // As large as the fine mesh of the same surface.
            let surface = cage.surface().unwrap();
            let mesh = Body::from_triangles(&surface.points, &surface.triangles).unwrap();
            let (exact, fine) = (
                body.mass_properties(0.02).volume,
                mesh.mass_properties(0.02).volume,
            );
            assert!(
                (exact - fine).abs() < fine * 0.03,
                "{name}: {exact} against {fine}"
            );
            // And it leaves as surfaces, not as triangles.
            let text = shapeit_core::exchange::write_step(&[&body], name).unwrap();
            assert!(text.contains("B_SPLINE_SURFACE"), "{name}");
            let back = shapeit_core::exchange::read_step(text.as_bytes()).unwrap();
            let again = back.bodies[0].mass_properties(0.02).volume;
            assert!(
                (again - exact).abs() < exact * 0.01,
                "{name}: {again} after STEP, {exact} before"
            );
        }
    }

    #[test]
    fn wrong_edits_are_refused() {
        let mut d = Document::default();
        let id = run(&mut d, "subd.new", json!({"shape": "cylinder"}));
        let code = |d: &Document, name: &str, args: Value| {
            crate::commands::command(d, name, &args).unwrap_err().code
        };
        let at = json!([0, 0, 40]);
        let body = body_id(id);
        assert_eq!(
            code(
                &d,
                "subd.scale",
                json!({"body": body, "at": at, "factor": 0})
            ),
            "bad_argument"
        );
        assert_eq!(
            code(
                &d,
                "subd.loop",
                json!({"body": body, "at": at, "axis": "w"})
            ),
            "bad_argument"
        );
        assert_eq!(
            code(&d, "subd.extrude", json!({"body": body, "at": at})),
            "missing_argument"
        );
        assert_eq!(
            code(&d, "subd.new", json!({"shape": "torus"})),
            "bad_argument"
        );
        let cube = run(&mut d, "model.box", json!({"size": [5, 5, 5]}));
        let not_a_cage = json!({"body": body_id(cube), "at": at, "factor": 2});
        assert_eq!(code(&d, "subd.scale", not_a_cage), "bad_argument");
    }
}
