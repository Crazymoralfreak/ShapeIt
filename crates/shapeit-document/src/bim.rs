//! Building steps (plan phase 14): walls, the doors and windows cut into
//! them, floors, roofs and stairs. A storey is the height an element
//! stands on; Z is up.

use serde_json::Value;
use shapeit_core::building::{self, Gap, Meeting};
use shapeit_core::{Body, CoreError, ErrorKind};

use crate::commands::{CommandError, Spec, arg, body, number, optional, vector};
use crate::model::{Document, Operation, StepId};
use crate::regen::Bodies;
use shapeit_io::ifc;

pub static SPECS: &[Spec] = &[
    Spec {
        name: "bim.wall",
        summary: "Wall.",
        args: &[
            arg("from", "vector", "mm"),
            arg("to", "vector", "mm"),
            optional("height", "number", "mm", "2700"),
            optional("thickness", "number", "mm", "200"),
        ],
    },
    Spec {
        name: "bim.door",
        summary: "Door.",
        args: &[
            arg("wall", "body", ""),
            arg("offset", "number", "mm"),
            optional("width", "number", "mm", "900"),
            optional("height", "number", "mm", "2100"),
        ],
    },
    Spec {
        name: "bim.window",
        summary: "Window.",
        args: &[
            arg("wall", "body", ""),
            arg("offset", "number", "mm"),
            optional("width", "number", "mm", "1200"),
            optional("height", "number", "mm", "1400"),
            optional("sill", "number", "mm", "900"),
        ],
    },
    Spec {
        name: "bim.slab",
        summary: "Floor.",
        args: &[
            arg("points", "points3", "mm"),
            optional("thickness", "number", "mm", "200"),
        ],
    },
    Spec {
        name: "bim.roof",
        summary: "Gable roof.",
        args: &[
            arg("from", "vector", "mm"),
            arg("to", "vector", "mm"),
            optional("pitch", "number", "deg", "30"),
            optional("overhang", "number", "mm", "300"),
        ],
    },
    Spec {
        name: "bim.stair",
        summary: "Stairs.",
        args: &[
            arg("from", "vector", "mm"),
            arg("to", "vector", "mm"),
            optional("width", "number", "mm", "1000"),
            optional("riser", "number", "mm", "180"),
        ],
    },
];

/// How thick the leaf of a door and the pane of a window are.
pub const DOOR_LEAF: f64 = 40.0;
pub const WINDOW_PANE: f64 = 24.0;

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

/// The two ends and the thickness of the wall step `id`.
pub fn wall_line(document: &Document, id: StepId) -> Option<([f64; 3], [f64; 3], f64)> {
    match document.step(id).map(|s| &s.operation) {
        Some(Operation::Wall {
            from,
            to,
            thickness,
            ..
        }) => Some((*from, *to, *thickness)),
        _ => None,
    }
}

/// The walls each end of the wall step `id` meets: a corner where exactly
/// one other wall on the same floor ends there, a T where the end stands on
/// the line of another.
pub(crate) fn meetings(document: &Document, id: StepId) -> [Option<Meeting>; 2] {
    let built = document
        .built_until()
        .unwrap_or(document.steps.len())
        .min(document.steps.len());
    let walls: Vec<([f64; 3], [f64; 3], f64, StepId)> = document.steps[..built]
        .iter()
        .filter(|s| !s.suppressed)
        .filter_map(|s| wall_line(document, s.id).map(|(a, b, t)| (a, b, t, s.id)))
        .collect();
    let Some(&(from, to, ..)) = walls.iter().find(|w| w.3 == id) else {
        return [None, None];
    };
    let away = |a: [f64; 3], b: [f64; 3]| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let long = x.hypot(y);
        (long > 1.0).then_some([x / long, y / long])
    };
    [from, to].map(|end| {
        let near = |p: [f64; 3]| (p[0] - end[0]).hypot(p[1] - end[1]) < 1.0;
        let mut corners = Vec::new();
        let mut through = None;
        for &(a, b, thickness, other) in &walls {
            if other == id || (a[2] - end[2]).abs() > 1.0 {
                continue;
            }
            if near(a) || near(b) {
                let way = if near(a) { away(a, b) } else { away(b, a) };
                corners.extend(way.map(|way| Meeting {
                    way,
                    thickness,
                    through: false,
                }));
                continue;
            }
            let Some(way) = away(a, b) else { continue };
            let (x, y) = (end[0] - a[0], end[1] - a[1]);
            let at = x * way[0] + y * way[1];
            let off = (x * way[1] - y * way[0]).abs();
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            if off < 1.0 && at > 1.0 && at < long - 1.0 {
                through = Some(Meeting {
                    way,
                    thickness,
                    through: true,
                });
            }
        }
        match corners[..] {
            [only] => Some(only),
            [] => through,
            _ => None,
        }
    })
}

pub(crate) fn operation(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Operation, CommandError> {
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
    let n = |field: &str| {
        let default = spec
            .args
            .iter()
            .find(|a| a.name == field)
            .and_then(|a| a.default)
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0);
        number(spec, args, field, default)
    };
    let point = |field: &str| vector(spec, args, field, [0.0; 3]);
    let core = |e: CoreError| bad(e.detail);
    let operation = match spec.name {
        "bim.wall" => Operation::Wall {
            from: point("from")?,
            to: point("to")?,
            height: n("height")?,
            thickness: n("thickness")?,
        },
        "bim.door" | "bim.window" => {
            let wall = body(document, args.get("wall").unwrap_or(&Value::Null), "wall")?;
            if wall_line(document, wall).is_none() {
                return Err(bad("`wall` must be a body made by bim.wall"));
            }
            let door = spec.name == "bim.door";
            Operation::Opening {
                wall,
                door,
                offset: n("offset")?,
                width: n("width")?,
                height: n("height")?,
                sill: if door { 0.0 } else { n("sill")? },
            }
        }
        "bim.slab" => {
            let points: Vec<[f64; 3]> = args
                .get("points")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .ok_or_else(|| bad("`points` is a list of points"))?;
            Operation::Slab {
                points,
                thickness: n("thickness")?,
            }
        }
        "bim.roof" => Operation::Roof {
            from: point("from")?,
            to: point("to")?,
            pitch: n("pitch")?,
            overhang: n("overhang")?,
        },
        _ => Operation::Stair {
            from: point("from")?,
            to: point("to")?,
            width: n("width")?,
            riser: n("riser")?,
        },
    };
    // Refuse sizes that make nothing before the step is written.
    match &operation {
        Operation::Wall {
            from,
            to,
            height,
            thickness,
        } => drop(building::wall(*from, *to, *height, *thickness).map_err(core)?),
        Operation::Stair {
            from, to, riser, ..
        } => drop(building::flight(*from, *to, *riser).map_err(core)?),
        _ => {}
    }
    Ok(operation)
}

/// How high above its floor a plan cuts the walls.
pub const PLAN_CUT: f64 = 1200.0;

/// The height the step stands on; `None` for a step that is not a
/// building element.
fn level(document: &Document, operation: &Operation) -> Option<f64> {
    match operation {
        Operation::Wall { from, .. } | Operation::Stair { from, .. } => Some(from[2]),
        Operation::Opening { wall, .. } => wall_line(document, *wall).map(|(from, ..)| from[2]),
        Operation::Slab { points, .. } => points.first().map(|p| p[2]),
        // A roof belongs to the storey whose walls carry it.
        _ => None,
    }
}

/// The floor levels of the building, lowest first: where walls, floors and
/// stairs stand.
pub fn storeys(document: &Document) -> Vec<f64> {
    let mut out: Vec<f64> = document
        .steps
        .iter()
        .filter(|s| !s.suppressed)
        .filter_map(|s| level(document, &s.operation))
        .collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    out
}

/// The bodies of the document as a building for IFC. `storey_name` names
/// the floor of a number counted from 1.
pub fn ifc_building(
    document: &Document,
    bodies: &Bodies,
    name: &str,
    storey_name: impl Fn(usize) -> String,
) -> ifc::Building {
    let mut levels = storeys(document);
    if levels.is_empty() {
        levels.push(0.0);
    }
    let under = |z: f64| levels.iter().rposition(|l| *l <= z + 1.0).unwrap_or(0);
    let elements = bodies
        .iter()
        .map(|(id, body)| {
            let operation = document.step(*id).map(|s| &s.operation);
            let (class, opening) = match operation {
                Some(Operation::Wall { .. }) => (ifc::Class::Wall, None),
                Some(Operation::Opening {
                    door,
                    width,
                    height,
                    ..
                }) => {
                    let class = if *door {
                        ifc::Class::Door
                    } else {
                        ifc::Class::Window
                    };
                    (class, Some((*height, *width)))
                }
                Some(Operation::Slab { .. }) => (ifc::Class::Slab, None),
                Some(Operation::Roof { .. }) => (ifc::Class::Roof, None),
                Some(Operation::Stair { .. }) => (ifc::Class::Stair, None),
                _ => (ifc::Class::Other, None),
            };
            let mesh = body.mesh(0.5);
            let z = operation
                .and_then(|o| level(document, o))
                .unwrap_or_else(|| building::heights(body).0);
            ifc::Element {
                class,
                name: document.body_name(*id),
                storey: under(z),
                points: mesh.positions.iter().map(|p| p.map(f64::from)).collect(),
                triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
                opening,
            }
        })
        .collect();
    ifc::Building {
        name: name.to_owned(),
        storeys: levels
            .iter()
            .enumerate()
            .map(|(i, z)| ifc::Storey {
                name: storey_name(i + 1),
                elevation: *z,
            })
            .collect(),
        elements,
    }
}

/// The wall with the opening cut, and what fills it.
pub(crate) fn open(
    wall: Body,
    line: ([f64; 3], [f64; 3], f64),
    door: bool,
    gap: Gap,
) -> Result<(Body, Body), CoreError> {
    let (from, to, thickness) = line;
    let leaf = if door { DOOR_LEAF } else { WINDOW_PANE };
    let volume = |b: &Body| b.mass_properties(1.0).volume;
    let before = volume(&wall);
    let (cut, leaf) = building::open_wall(&wall, from, to, thickness, gap, Some(leaf))?;
    let miss = CoreError::new(
        ErrorKind::InvalidInput,
        "the opening misses the wall: has the wall been moved?",
    );
    if before - volume(&cut) < 1.0 {
        return Err(miss);
    }
    Ok((cut, leaf.ok_or(miss)?))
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
        document.push(command.operation)
    }

    fn volume(body: &Body) -> f64 {
        body.mass_properties(1.0).volume
    }

    #[test]
    fn a_house_is_built_from_its_steps() {
        let mut d = Document::default();
        let wall = run(
            &mut d,
            "bim.wall",
            json!({"from": [0, 0, 0], "to": [4000, 0, 0]}),
        );
        let door = run(
            &mut d,
            "bim.door",
            json!({"wall": body_id(wall), "offset": 500}),
        );
        let window = run(
            &mut d,
            "bim.window",
            json!({"wall": body_id(wall), "offset": 2000}),
        );
        let floor = run(
            &mut d,
            "bim.slab",
            json!({"points": [[0, 0, 0], [4000, 0, 0], [4000, 3000, 0], [0, 3000, 0]]}),
        );
        let roof = run(
            &mut d,
            "bim.roof",
            json!({"from": [0, 0, 2700], "to": [4000, 3000, 2700]}),
        );
        let stair = run(
            &mut d,
            "bim.stair",
            json!({"from": [500, 1500, 0], "to": [3500, 1500, 2700]}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        let states = model.states();
        let errors: Vec<_> = states.iter().filter_map(|s| s.error.as_ref()).collect();
        assert!(errors.is_empty(), "{errors:?}");
        let bodies = model.bodies();
        let solid = 4000.0 * 200.0 * 2700.0;
        let holes = (900.0 * 2100.0 + 1200.0 * 1400.0) * 200.0;
        assert!((volume(&bodies[&wall]) - (solid - holes)).abs() < 1e5);
        assert!((volume(&bodies[&door]) - 900.0 * 2100.0 * DOOR_LEAF).abs() < 1e4);
        assert!((volume(&bodies[&window]) - 1200.0 * 1400.0 * WINDOW_PANE).abs() < 1e4);
        assert!((volume(&bodies[&floor]) - 4000.0 * 3000.0 * 200.0).abs() < 1e6);
        assert!(volume(&bodies[&roof]) > 0.0 && volume(&bodies[&stair]) > 0.0);
        assert_eq!(crate::proposal::alive(&d).len(), 6);

        // One floor: the roof stands on the walls, not on a floor of its own.
        assert_eq!(storeys(&d), [0.0]);
        let house = ifc_building(&d, &bodies, "House", |n| format!("Floor {n}"));
        let of = |class| house.elements.iter().filter(|e| e.class == class).count();
        assert_eq!(of(ifc::Class::Wall), 1);
        assert_eq!(of(ifc::Class::Door), 1);
        assert_eq!(of(ifc::Class::Window), 1);
        assert!(house.elements.iter().all(|e| e.storey == 0));
        let spec = shapeit_drawing::Spec {
            plan_at: Some(PLAN_CUT),
            views: vec![shapeit_drawing::View::Top],
            ..shapeit_drawing::Spec::default()
        };
        let (plan, _) = crate::drawing::sheet(&d, &bodies, &spec);
        let whole = shapeit_drawing::Spec {
            plan_at: None,
            ..spec
        };
        // Without the cut the roof hides the walls.
        let full = crate::drawing::sheet(&d, &bodies, &whole).0;
        assert_ne!(format!("{plan:?}"), format!("{full:?}"));
    }

    #[test]
    fn what_cannot_be_built_is_refused_or_reported() {
        let mut d = Document::default();
        let refused = |d: &Document, name: &str, args: Value| {
            crate::commands::command(d, name, &args).unwrap_err().code
        };
        let short = json!({"from": [0, 0, 0], "to": [0, 0, 0]});
        assert_eq!(refused(&d, "bim.wall", short), "bad_argument");
        assert_eq!(
            refused(&d, "bim.wall", json!({"from": [0, 0, 0]})),
            "missing_argument"
        );
        let cube = run(&mut d, "model.box", json!({"size": [10, 10, 10]}));
        let into_a_box = json!({"wall": body_id(cube), "offset": 1});
        assert_eq!(refused(&d, "bim.door", into_a_box), "bad_argument");

        let wall = run(
            &mut d,
            "bim.wall",
            json!({"from": [0, 100, 0], "to": [2000, 100, 0]}),
        );
        run(
            &mut d,
            "bim.window",
            json!({"wall": body_id(wall), "offset": 1500}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        let states = model.states();
        let last = states.last().unwrap();
        assert!(last.error.as_ref().unwrap().detail.contains("does not fit"));
    }
}
