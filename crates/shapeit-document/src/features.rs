//! Bodies from sketches: extrusion and revolution (FR 4.2.1, 4.2.2).
//!
//! A step names its sketch and the regions it sweeps by a point inside
//! each, so the step follows the sketch when it changes. With no regions
//! named it sweeps all of them, an outline inside an outline being a hole
//! (sketches kept from before that rule sweep every region). Regions inside the holes of other chosen
//! regions are swept as one with them: the kernel cannot join bodies along
//! shared faces exactly.
//!
//! The step makes a new body, or changes a target body: joins to it, cuts
//! from it or keeps what it shares. `auto` joins what is pulled out of a
//! face of the target and cuts what is pushed into it.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shapeit_core::profile::{Extent, Profile, Segment};
use shapeit_core::{Body, Boolean, Cancel, CoreError, ErrorKind, isolate};
use shapeit_sketch::regions::{self, Region};
use shapeit_sketch::{Geometry, PlaneSource, Sketch};

use crate::commands::{Arg, CommandError, Spec, body_id, parse_id, step_id};
use crate::model::{Document, Operation, StepId};
use crate::regen::Bodies;

/// What a swept body does with the target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Combine {
    /// Joins when pulled out of the target's face, cuts when pushed in; a
    /// new body without a target.
    #[default]
    Auto,
    New,
    Join,
    Cut,
    Intersect,
}

impl Combine {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "auto" => Self::Auto,
            "new" => Self::New,
            "join" => Self::Join,
            "cut" => Self::Cut,
            "intersect" => Self::Intersect,
            _ => return None,
        })
    }
}

/// The line a revolution turns about, in the sketch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Axis {
    /// The sketch's own x axis.
    X,
    /// The sketch's own y axis.
    Y,
    /// A line of the sketch (often a construction line), by its id; it
    /// follows the line when the sketch changes.
    Line { line: String },
}

/// Whether the step changes `target` or makes a new body.
pub fn changes_target(combine: Combine, target: Option<StepId>) -> Option<StepId> {
    match combine {
        Combine::New => None,
        _ => target,
    }
}

const fn arg(name: &'static str, kind: &'static str, unit: &'static str) -> Arg {
    Arg {
        name,
        kind,
        unit,
        default: None,
    }
}

const fn optional(
    name: &'static str,
    kind: &'static str,
    unit: &'static str,
    default: &'static str,
) -> Arg {
    Arg {
        name,
        kind,
        unit,
        default: Some(default),
    }
}

const REGIONS: Arg = optional("regions", "points", "mm", "all");
const COMBINE: Arg = optional("combine", "auto|new|join|cut|intersect", "", "auto");
const TARGET: Arg = optional("target", "body", "", "the face's body");

/// Whether command `name` is a feature (made from a sketch or an existing
/// body's edges and faces) rather than a primitive or a boolean.
pub fn is_feature(name: &str) -> bool {
    SPECS.iter().any(|s| s.name == name)
}

pub(crate) const SPECS: &[Spec] = &[
    Spec {
        name: "model.extrude",
        summary: "Pulls sketch regions (a point inside each, sketch coordinates) along the normal into a body; `through_all` goes through every body against the normal (`through_all_forward` along it) and needs no distance.",
        args: &[
            arg("sketch", "sketch", ""),
            arg("distance", "number", "mm"),
            REGIONS,
            optional(
                "direction",
                "one|symmetric|two_sides|through_all|through_all_forward",
                "",
                "one",
            ),
            optional("backward", "number", "mm", "0"),
            optional("offset", "number", "mm", "0"),
            COMBINE,
            TARGET,
        ],
    },
    Spec {
        name: "model.sweep",
        summary: "Carries sketch regions along `path`: a sketch (on a plane or in space) whose curves make one open chain; corners are mitred, arcs followed closely.",
        args: &[
            arg("sketch", "sketch", ""),
            arg("path", "sketch", ""),
            REGIONS,
            COMBINE,
            TARGET,
        ],
    },
    Spec {
        name: "model.tube",
        summary: "A round tube along `path` (a sketch whose curves make one chain: lines, arcs, splines): `diameter` outside, `wall` thick (0: a rod).",
        args: &[
            arg("path", "sketch", ""),
            arg("diameter", "number", "mm"),
            optional("wall", "number", "mm", "0"),
            COMBINE,
            TARGET,
        ],
    },
    Spec {
        name: "model.loft",
        summary: "Joins a region of `sketch` through one region of each sketch in `sections`, in order; each profile one loop without holes.",
        args: &[
            arg("sketch", "sketch", ""),
            arg("sections", "sketches", ""),
            REGIONS,
            COMBINE,
            TARGET,
        ],
    },
    Spec {
        name: "model.revolve",
        summary: "Turns sketch regions about x, y or a sketch line.",
        args: &[
            arg("sketch", "sketch", ""),
            arg("axis", "x|y|line", ""),
            optional("degrees", "number", "deg", "360"),
            REGIONS,
            COMBINE,
            TARGET,
        ],
    },
    Spec {
        name: "model.fillet",
        summary: "Rounds edges, each named by a point on it.",
        args: &[
            arg("body", "body", ""),
            arg("edges", "points3", "mm"),
            arg("radius", "number", "mm"),
        ],
    },
    Spec {
        name: "model.shell",
        summary: "Hollows a body inward; faces at the `open` points are removed. Gives a mesh.",
        args: &[
            arg("body", "body", ""),
            arg("thickness", "number", "mm"),
            optional("open", "points3", "mm", "none"),
        ],
    },
    Spec {
        name: "model.lattice",
        summary: "Fills a body with a lattice for light printing: `pattern` gyroid, schwarz_p, honeycomb or struts; `shell` is the solid skin, 0 for none. Gives a mesh.",
        args: &[
            arg("body", "body", ""),
            optional("pattern", "string", "", "gyroid"),
            optional("cell", "number", "mm", "8"),
            optional("thickness", "number", "mm", "0.8"),
            optional("shell", "number", "mm", "1"),
        ],
    },
    Spec {
        name: "model.push_pull",
        summary: "Moves the flat face at `at` along its normal: + pulls out, - pushes in.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("distance", "number", "mm"),
        ],
    },
    Spec {
        name: "model.offset_faces",
        summary: "Moves faces (points on them) along their normals; a round face changes radius.",
        args: &[
            arg("body", "body", ""),
            arg("faces", "points3", "mm"),
            arg("distance", "number", "mm"),
        ],
    },
    Spec {
        name: "model.thread",
        summary: "A metric thread on the round wall at `face`: `diameter` nominal, `pitch`; `real` cuts the turns, else it is only noted; `gap` is play across real turns for printing.",
        args: &[
            arg("body", "body", ""),
            arg("face", "vector", "mm"),
            arg("diameter", "number", "mm"),
            arg("pitch", "number", "mm"),
            arg("length", "number", "mm"),
            arg("flip", "boolean", ""),
            arg("real", "boolean", ""),
            arg("gap", "number", "mm"),
        ],
    },
    Spec {
        name: "model.delete_faces",
        summary: "Takes faces away, each by a point on it: a round hole is filled, a flat face (a chamfer) goes and its neighbours run on until they meet.",
        args: &[arg("body", "body", ""), arg("faces", "points3", "mm")],
    },
    Spec {
        name: "model.move_element",
        summary: "Moves a face, an edge or a corner of a body by itself; what touches it follows.",
        args: &[
            arg("body", "body", ""),
            arg("element", "string", ""),
            arg("at", "point3", "mm"),
            arg("by", "point3", "mm"),
        ],
    },
    Spec {
        name: "model.move_hole",
        summary: "Moves a round hole, named by a point on its wall, across its axis.",
        args: &[
            arg("body", "body", ""),
            arg("face", "point3", "mm"),
            arg("by", "point3", "mm"),
        ],
    },
    Spec {
        name: "model.draft",
        summary: "Tilts flat faces standing along `pull` inwards by `degrees` about their lowest edge (`top`: highest).",
        args: &[
            arg("body", "body", ""),
            arg("faces", "points3", "mm"),
            arg("degrees", "number", "deg"),
            optional("pull", "vector", "", "[0,0,1]"),
            optional("top", "bool", "", "false"),
        ],
    },
    Spec {
        name: "model.hole",
        summary: "Drills square into the flat face at `at`: through unless `depth`; a blind hole ends in a 118° drill point unless `flat`; optional counterbore or countersink.",
        args: &[
            arg("body", "body", ""),
            arg("at", "vector", "mm"),
            arg("diameter", "number", "mm"),
            optional("depth", "number", "mm", "through"),
            optional("flat", "bool", "", "false"),
            optional("counterbore_diameter", "number", "mm", "none"),
            optional("counterbore_depth", "number", "mm", "none"),
            optional("countersink_diameter", "number", "mm", "none"),
            optional("countersink_angle", "number", "deg", "90"),
        ],
    },
    Spec {
        name: "model.mirror",
        summary: "Reflects a body in a plane; joined, or new with `separate`.",
        args: &[
            arg("body", "body", ""),
            arg("normal", "vector", ""),
            optional("origin", "vector", "mm", "[0, 0, 0]"),
            optional("separate", "bool", "", "false"),
        ],
    },
    Spec {
        name: "model.pattern_linear",
        summary: "`count` copies (body included), `spacing` apart, joined.",
        args: &[
            arg("body", "body", ""),
            arg("direction", "vector", ""),
            arg("count", "integer", ""),
            arg("spacing", "number", "mm"),
        ],
    },
    Spec {
        name: "model.pattern_circular",
        summary: "`count` copies (body included) over `degrees` about an axis, joined.",
        args: &[
            arg("body", "body", ""),
            arg("axis", "vector", ""),
            arg("count", "integer", ""),
            optional("origin", "vector", "mm", "[0, 0, 0]"),
            optional("degrees", "number", "deg", "360"),
        ],
    },
    Spec {
        name: "model.pattern_path",
        summary: "`count` copies (body included) along the sketch `path`, turned with it; each rolled `turn` degrees more than the last (90 for a chain).",
        args: &[
            arg("body", "body", ""),
            arg("path", "sketch", ""),
            arg("count", "integer", ""),
            optional("spacing", "number", "mm", "0"),
            optional("turn", "number", "deg", "0"),
        ],
    },
    Spec {
        name: "model.chamfer",
        summary: "Bevels edges by `distance` along each face.",
        args: &[
            arg("body", "body", ""),
            arg("edges", "points3", "mm"),
            arg("distance", "number", "mm"),
        ],
    },
];

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

fn missing(spec: &Spec, name: &str) -> CommandError {
    CommandError::new("missing_argument", format!("{} needs `{name}`", spec.name))
}

fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => shapeit_numbers::evaluate_plain(s).ok(),
        _ => None,
    }
    .filter(|v| v.is_finite())
}

fn number(
    spec: &Spec,
    args: &Value,
    name: &str,
    default: Option<f64>,
) -> Result<f64, CommandError> {
    match args.get(name).filter(|v| !v.is_null()) {
        None => default.ok_or_else(|| missing(spec, name)),
        Some(v) => number_of(v).ok_or_else(|| bad(format!("`{name}` must be a number"))),
    }
}

fn text<'a>(args: &'a Value, name: &str) -> Result<Option<&'a str>, CommandError> {
    match args.get(name).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim())),
        Some(_) => Err(bad(format!("`{name}` must be text"))),
    }
}

/// The sketch a feature sweeps.
/// A step id given as `s3` or 3.
fn step_value(value: &Value) -> Option<StepId> {
    match value {
        Value::String(s) => parse_id(s).filter(|(_, f)| f.is_none()).map(|(id, _)| id),
        Value::Number(n) => n.as_u64().map(StepId),
        _ => None,
    }
}

/// The sketch step (on a plane or in space) named by argument `name`.
fn step_arg(
    document: &Document,
    spec: &Spec,
    args: &Value,
    name: &str,
) -> Result<StepId, CommandError> {
    let value = args
        .get(name)
        .filter(|v| !v.is_null())
        .ok_or_else(|| missing(spec, name))?;
    let id =
        step_value(value).ok_or_else(|| bad(format!("`{name}` must be a sketch id such as s2")))?;
    match document.step(id).map(|s| &s.operation) {
        Some(Operation::Sketch { .. } | Operation::SpaceSketch { .. }) => Ok(id),
        _ => Err(CommandError::new(
            "not_a_sketch",
            format!("{} is not a sketch", step_id(id)),
        )),
    }
}

fn sketch_of<'a>(
    document: &'a Document,
    spec: &Spec,
    args: &Value,
) -> Result<(StepId, &'a Sketch), CommandError> {
    let value = args
        .get("sketch")
        .filter(|v| !v.is_null())
        .ok_or_else(|| missing(spec, "sketch"))?;
    let step = match value {
        Value::String(s) => parse_id(s).filter(|(_, f)| f.is_none()).map(|(id, _)| id),
        Value::Number(n) => n.as_u64().map(StepId),
        _ => None,
    }
    .ok_or_else(|| bad("`sketch` must be a sketch id such as s1"))?;
    match document.step(step).map(|s| &s.operation) {
        Some(Operation::Sketch { sketch }) => Ok((step, sketch)),
        Some(Operation::SpaceSketch { .. }) => Err(CommandError::new(
            "unsuitable",
            format!(
                "{} is a sketch in space; only a sketch on a plane has regions",
                step_id(step)
            ),
        )),
        Some(_) => Err(CommandError::new(
            "not_a_sketch",
            format!("{} is not a sketch", step_id(step)),
        )),
        None => Err(CommandError::new(
            "unknown_sketch",
            format!("there is no sketch {}", step_id(step)),
        )),
    }
}

fn region_points(args: &Value, sketch: &Sketch) -> Result<Vec<[f64; 2]>, CommandError> {
    let list = match args.get("regions").filter(|v| !v.is_null()) {
        None => return Ok(Vec::new()),
        Some(Value::String(s)) if s.trim() == "all" => return Ok(Vec::new()),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(bad("`regions` must be a list of points such as [[5, 5]]")),
    };
    // A single point given as [x, y] rather than [[x, y]].
    let list = if list.len() == 2 && list.iter().all(|v| v.is_number()) {
        vec![Value::Array(list)]
    } else {
        list
    };
    let found = regions::regions(sketch);
    let mut out = Vec::new();
    for item in &list {
        let p = item
            .as_array()
            .filter(|a| a.len() == 2)
            .and_then(|a| Some([number_of(&a[0])?, number_of(&a[1])?]))
            .ok_or_else(|| bad("`regions` must be a list of points such as [[5, 5]]"))?;
        if regions::region_at(&found, p).is_none() {
            return Err(CommandError::new(
                "no_region",
                format!(
                    "no closed region of the sketch contains ({}; {})",
                    p[0], p[1]
                ),
            ));
        }
        out.push(p);
    }
    Ok(out)
}

/// The body whose face the sketch lies on.
fn face_body(sketch: &Sketch) -> Option<StepId> {
    match &sketch.plane.source {
        PlaneSource::Face { face, .. } => parse_id(face).map(|(id, _)| id),
        _ => None,
    }
}

fn combine_and_target(
    document: &Document,
    args: &Value,
    sketch: &Sketch,
) -> Result<(Combine, Option<StepId>), CommandError> {
    let combine = match text(args, "combine")? {
        None => Combine::Auto,
        Some(t) => Combine::parse(t)
            .ok_or_else(|| bad("`combine` is auto, new, join, cut or intersect"))?,
    };
    let target = match args.get("target").filter(|v| !v.is_null()) {
        None => face_body(sketch),
        Some(value) => {
            let id = match value {
                Value::String(s) => parse_id(s).filter(|(_, f)| f.is_none()).map(|(id, _)| id),
                Value::Number(n) => n.as_u64().map(StepId),
                _ => None,
            }
            .ok_or_else(|| bad("`target` must be a body id such as b1"))?;
            Some(id)
        }
    };
    if let Some(id) = target
        && !crate::proposal::alive(document).contains(&id)
    {
        return Err(CommandError::new(
            "unknown_body",
            format!("there is no body {}", body_id(id)),
        ));
    }
    if matches!(combine, Combine::Join | Combine::Cut | Combine::Intersect) && target.is_none() {
        return Err(bad(
            "join, cut and intersect need a `target` body (or a sketch on its face)",
        ));
    }
    Ok((combine, target))
}

/// A tube is a sweep that needs no profile drawn: the path alone.
fn tube_operation(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Operation, CommandError> {
    let path = step_arg(document, spec, args, "path")?;
    let diameter = number(spec, args, "diameter", None)?;
    let wall = number(spec, args, "wall", Some(0.0))?;
    if !(diameter >= 0.1 && wall >= 0.0 && wall * 2.0 < diameter) {
        return Err(bad(
            "a tube needs a diameter, and a wall thinner than half of it",
        ));
    }
    let (combine, target) = combine_and_target(
        document,
        args,
        &Sketch::new(shapeit_sketch::SketchPlane::xy()),
    )?;
    Ok(Operation::Sweep {
        sketch: path,
        regions: Vec::new(),
        path,
        diameter,
        wall,
        // Auto would cut a body the path starts on; a tube is a part.
        combine: match combine {
            Combine::Auto => Combine::New,
            chosen => chosen,
        },
        target,
    })
}

/// Command `spec.name` as the step it adds.
pub(crate) fn operation(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Operation, CommandError> {
    if matches!(spec.name, "model.fillet" | "model.chamfer") {
        return edge_operation(document, spec, args);
    }
    if spec.name == "model.tube" {
        return tube_operation(document, spec, args);
    }
    if matches!(
        spec.name,
        "model.shell"
            | "model.lattice"
            | "model.push_pull"
            | "model.offset_faces"
            | "model.delete_faces"
            | "model.thread"
            | "model.move_hole"
            | "model.move_element"
            | "model.draft"
            | "model.hole"
            | "model.mirror"
            | "model.pattern_linear"
            | "model.pattern_circular"
            | "model.pattern_path"
    ) {
        return body_operation(document, spec, args);
    }
    let (sketch_step, sketch) = sketch_of(document, spec, args)?;
    let regions = region_points(args, sketch)?;
    if regions.is_empty() && regions::regions(sketch).is_empty() {
        return Err(CommandError::new(
            "no_region",
            format!("{} has no closed region to sweep", step_id(sketch_step)),
        ));
    }
    let (combine, target) = combine_and_target(document, args, sketch)?;
    match spec.name {
        "model.extrude" => {
            let direction = text(args, "direction")?.unwrap_or("one");
            let through = direction.starts_with("through_all");
            let distance = number(spec, args, "distance", through.then_some(0.0))?;
            let extent = match direction {
                "one" => Extent::Distance { distance },
                "symmetric" => Extent::Symmetric { distance },
                "through_all" => Extent::ThroughAll { forward: false },
                "through_all_forward" => Extent::ThroughAll { forward: true },
                "two_sides" => Extent::TwoSides {
                    forward: distance,
                    backward: number(spec, args, "backward", Some(0.0))?,
                },
                _ => {
                    return Err(bad(
                        "`direction` is one, symmetric, two_sides, through_all or through_all_forward",
                    ));
                }
            };
            Ok(Operation::Extrude {
                sketch: sketch_step,
                regions,
                extent,
                offset: number(spec, args, "offset", Some(0.0))?,
                combine,
                target,
            })
        }
        "model.sweep" => Ok(Operation::Sweep {
            sketch: sketch_step,
            regions,
            path: step_arg(document, spec, args, "path")?,
            diameter: 0.0,
            wall: 0.0,
            combine,
            target,
        }),
        "model.loft" => {
            let list = args
                .get("sections")
                .and_then(Value::as_array)
                .ok_or_else(|| missing(spec, "sections"))?;
            let mut sections = Vec::new();
            for value in list {
                let id = step_value(value)
                    .ok_or_else(|| bad("`sections` lists sketch ids such as s2"))?;
                match document.step(id).map(|s| &s.operation) {
                    Some(Operation::Sketch { .. }) => sections.push(id),
                    _ => {
                        return Err(CommandError::new(
                            "not_a_sketch",
                            format!("{} is not a sketch on a plane", step_id(id)),
                        ));
                    }
                }
            }
            if sections.is_empty() {
                return Err(bad("`sections` needs at least one more sketch"));
            }
            Ok(Operation::Loft {
                sketch: sketch_step,
                regions,
                sections,
                combine,
                target,
            })
        }
        "model.revolve" => {
            let axis = match text(args, "axis")?.ok_or_else(|| missing(spec, "axis"))? {
                "x" => Axis::X,
                "y" => Axis::Y,
                line => {
                    let found = sketch.curves.iter().find(|c| c.id.to_string() == line);
                    match found.map(|c| &c.geometry) {
                        Some(Geometry::Line { .. }) => Axis::Line {
                            line: line.to_owned(),
                        },
                        Some(_) => {
                            return Err(CommandError::new(
                                "unsuitable",
                                format!("{line} is not a line"),
                            ));
                        }
                        None => {
                            return Err(CommandError::new(
                                "unknown_item",
                                format!("{line} is not in the sketch"),
                            ));
                        }
                    }
                }
            };
            Ok(Operation::Revolve {
                sketch: sketch_step,
                regions,
                axis,
                degrees: number(spec, args, "degrees", Some(360.0))?,
                combine,
                target,
            })
        }
        other => Err(CommandError::new("unknown_command", other)),
    }
}

/// How copies of a body are laid out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Pattern {
    /// `count` copies in all, `spacing` apart along `direction`.
    Linear {
        direction: [f64; 3],
        count: u32,
        spacing: f64,
    },
    /// `count` copies in all over `degrees` about an axis; 360 spaces
    /// them evenly round the full turn.
    Circular {
        origin: [f64; 3],
        axis: [f64; 3],
        count: u32,
        degrees: f64,
    },
    /// `count` copies in all along the curves of the sketch `path`, turned
    /// with it; `spacing` 0 spreads them over its length, and each is
    /// rolled `turn` degrees more than the one before.
    Path {
        path: StepId,
        count: u32,
        #[serde(default)]
        spacing: f64,
        #[serde(default)]
        turn: f64,
    },
}

/// The most copies a pattern makes.
const MAX_COPIES: u64 = 500;

/// The live body named by argument `name`.
fn live_body(
    document: &Document,
    spec: &Spec,
    args: &Value,
    name: &str,
) -> Result<StepId, CommandError> {
    let body = match args.get(name).filter(|v| !v.is_null()) {
        None => return Err(missing(spec, name)),
        Some(Value::String(s)) => parse_id(s).filter(|(_, f)| f.is_none()).map(|(id, _)| id),
        Some(Value::Number(n)) => n.as_u64().map(StepId),
        Some(_) => None,
    }
    .ok_or_else(|| bad(format!("`{name}` must be a body id such as b1")))?;
    if !crate::proposal::alive(document).contains(&body) {
        return Err(CommandError::new(
            "unknown_body",
            format!("there is no body {}", body_id(body)),
        ));
    }
    Ok(body)
}

/// A list of points in space, `[]` when absent and not `required`.
fn points3(
    spec: &Spec,
    args: &Value,
    name: &str,
    required: bool,
) -> Result<Vec<[f64; 3]>, CommandError> {
    let shape = || {
        bad(format!(
            "`{name}` must be a list of points such as [[10, 0, 10]]"
        ))
    };
    let list = match args.get(name).filter(|v| !v.is_null()) {
        None if required => return Err(missing(spec, name)),
        None => return Ok(Vec::new()),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(shape()),
    };
    // One point given as [x, y, z] rather than [[x, y, z]].
    let list = if list.len() == 3 && list.iter().all(|v| v.is_number()) {
        vec![Value::Array(list)]
    } else {
        list
    };
    list.iter()
        .map(|item| {
            item.as_array()
                .filter(|a| a.len() == 3)
                .and_then(|a| Some([number_of(&a[0])?, number_of(&a[1])?, number_of(&a[2])?]))
                .ok_or_else(shape)
        })
        .collect()
}

fn direction(spec: &Spec, args: &Value, name: &str) -> Result<[f64; 3], CommandError> {
    if args.get(name).is_none_or(Value::is_null) {
        return Err(missing(spec, name));
    }
    let v = crate::commands::vector(spec, args, name, [0.0; 3])?;
    if v.iter().map(|x| x * x).sum::<f64>().sqrt() <= 1e-12 {
        return Err(bad(format!("`{name}` must not be zero")));
    }
    Ok(v)
}

fn count(spec: &Spec, args: &Value) -> Result<u32, CommandError> {
    let n = match args.get("count").filter(|v| !v.is_null()) {
        None => return Err(missing(spec, "count")),
        Some(v) => v.as_u64().or_else(|| {
            number_of(v)
                .filter(|x| x.fract() == 0.0 && *x >= 0.0)
                .map(|x| x as u64)
        }),
    }
    .ok_or_else(|| bad("`count` must be a whole number"))?;
    if !(2..=MAX_COPIES).contains(&n) {
        return Err(bad(format!(
            "`count` is from 2 to {MAX_COPIES}, the body included"
        )));
    }
    Ok(n as u32)
}

/// The `faces` a command names: at least one point.
fn needed_points(spec: &Spec, args: &Value) -> Result<Vec<[f64; 3]>, CommandError> {
    let list = points3(spec, args, "faces", false)?;
    if list.is_empty() {
        return Err(bad("`faces` needs at least one point on a face"));
    }
    Ok(list)
}

/// A shell, mirror or pattern command as its step.
fn body_operation(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Operation, CommandError> {
    let body = live_body(document, spec, args, "body")?;
    match spec.name {
        "model.shell" => {
            let thickness = number(spec, args, "thickness", None)?;
            if thickness <= 0.0 {
                return Err(bad("`thickness` must be more than 0"));
            }
            Ok(Operation::Shell {
                body,
                open: points3(spec, args, "open", false)?,
                thickness,
            })
        }
        "model.lattice" => {
            let pattern = match text(args, "pattern")?.unwrap_or("gyroid") {
                "gyroid" => crate::process::LatticePattern::Gyroid,
                "schwarz_p" => crate::process::LatticePattern::SchwarzP,
                "honeycomb" => crate::process::LatticePattern::Honeycomb,
                "struts" => crate::process::LatticePattern::Struts,
                other => return Err(bad(format!("there is no pattern {other}"))),
            };
            let cell = number(spec, args, "cell", Some(8.0))?;
            let thickness = number(spec, args, "thickness", Some(0.8))?;
            let shell = number(spec, args, "shell", Some(1.0))?;
            Ok(Operation::Process {
                body,
                process: crate::process::Process::Lattice {
                    pattern,
                    cell,
                    thickness,
                    shell,
                    step: (thickness / 2.5).clamp(0.2, 2.0),
                },
            })
        }
        "model.push_pull" => {
            let distance = number(spec, args, "distance", None)?;
            if distance == 0.0 {
                return Err(bad("`distance` must not be 0"));
            }
            Ok(Operation::PushPull {
                body,
                at: crate::commands::vector(spec, args, "at", [0.0; 3])?,
                distance,
            })
        }
        "model.offset_faces" => {
            let distance = number(spec, args, "distance", None)?;
            if distance == 0.0 {
                return Err(bad("`distance` must not be 0"));
            }
            Ok(Operation::OffsetFaces {
                body,
                faces: needed_points(spec, args)?,
                distance,
            })
        }
        "model.thread" => {
            let flag = |key: &str| match args.get(key).filter(|v| !v.is_null()) {
                None => Ok(false),
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| bad(format!("`{key}` must be true or false"))),
            };
            Ok(Operation::Thread {
                body,
                face: crate::commands::vector(spec, args, "face", [f64::NAN; 3])?,
                diameter: number(spec, args, "diameter", None)?,
                pitch: number(spec, args, "pitch", None)?,
                length: match args.get("length").filter(|v| !v.is_null()) {
                    None => None,
                    Some(_) => Some(number(spec, args, "length", None)?),
                },
                flip: flag("flip")?,
                real: flag("real")?,
                gap: number(spec, args, "gap", Some(0.0))?,
            })
        }
        "model.delete_faces" => Ok(Operation::DeleteFaces {
            body,
            faces: needed_points(spec, args)?,
        }),
        "model.move_hole" => Ok(Operation::MoveHole {
            body,
            face: crate::commands::vector(spec, args, "face", [f64::NAN; 3])?,
            by: crate::commands::vector(spec, args, "by", [0.0; 3])?,
        }),
        "model.move_element" => {
            use shapeit_core::reshape::Element;
            let element = match text(args, "element")? {
                Some("face") => Element::Face,
                Some("edge") => Element::Edge,
                Some("vertex") => Element::Vertex,
                _ => {
                    return Err(CommandError::new(
                        "bad_argument",
                        "`element` is face, edge or vertex",
                    ));
                }
            };
            Ok(Operation::MoveElement {
                body,
                element,
                at: crate::commands::vector(spec, args, "at", [f64::NAN; 3])?,
                by: crate::commands::vector(spec, args, "by", [0.0; 3])?,
            })
        }
        "model.draft" => {
            let degrees = number(spec, args, "degrees", None)?;
            if !(degrees != 0.0 && degrees.abs() <= 45.0) {
                return Err(bad(
                    "`degrees` is from -45 to 45 and not 0; negative tilts outwards",
                ));
            }
            let top = match args.get("top") {
                None | Some(Value::Null) => false,
                Some(v) => v.as_bool().ok_or_else(|| bad("`top` is true or false"))?,
            };
            Ok(Operation::Draft {
                body,
                faces: needed_points(spec, args)?,
                degrees,
                pull: crate::commands::vector(spec, args, "pull", [0.0, 0.0, 1.0])?,
                top,
            })
        }
        "model.hole" => {
            let given = |name: &str| args.get(name).is_some_and(|v| !v.is_null());
            let head = if given("counterbore_diameter") || given("counterbore_depth") {
                if given("countersink_diameter") {
                    return Err(bad("a hole has a counterbore or a countersink, not both"));
                }
                Some(shapeit_core::Head::Counterbore {
                    diameter: number(spec, args, "counterbore_diameter", None)?,
                    depth: number(spec, args, "counterbore_depth", None)?,
                })
            } else if given("countersink_diameter") {
                Some(shapeit_core::Head::Countersink {
                    diameter: number(spec, args, "countersink_diameter", None)?,
                    angle: number(spec, args, "countersink_angle", Some(90.0))?,
                })
            } else {
                None
            };
            let depth = if given("depth") {
                Some(number(spec, args, "depth", None)?)
            } else {
                None
            };
            let flat = match args.get("flat").filter(|v| !v.is_null()) {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| bad("`flat` must be true or false"))?,
            };
            Ok(Operation::Hole {
                body,
                at: crate::commands::vector(spec, args, "at", [0.0; 3])?,
                hole: shapeit_core::Hole {
                    diameter: number(spec, args, "diameter", None)?,
                    depth,
                    flat,
                    head,
                },
            })
        }
        "model.mirror" => Ok(Operation::Mirror {
            body,
            origin: crate::commands::vector(spec, args, "origin", [0.0; 3])?,
            normal: direction(spec, args, "normal")?,
            separate: match args.get("separate").filter(|v| !v.is_null()) {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(bad("`separate` is true or false")),
            },
        }),
        "model.pattern_linear" => {
            let spacing = number(spec, args, "spacing", None)?;
            if spacing == 0.0 {
                return Err(bad("`spacing` must not be 0"));
            }
            Ok(Operation::Pattern {
                body,
                pattern: Pattern::Linear {
                    direction: direction(spec, args, "direction")?,
                    count: count(spec, args)?,
                    spacing,
                },
            })
        }
        "model.pattern_path" => {
            let spacing = number(spec, args, "spacing", Some(0.0))?;
            if spacing < 0.0 {
                return Err(bad("`spacing` is 0 or more"));
            }
            Ok(Operation::Pattern {
                body,
                pattern: Pattern::Path {
                    path: step_arg(document, spec, args, "path")?,
                    count: count(spec, args)?,
                    spacing,
                    turn: number(spec, args, "turn", Some(0.0))?,
                },
            })
        }
        "model.pattern_circular" => {
            let degrees = number(spec, args, "degrees", Some(360.0))?;
            if degrees == 0.0 || degrees.abs() > 360.0 {
                return Err(bad("`degrees` is from -360 to 360, not 0"));
            }
            Ok(Operation::Pattern {
                body,
                pattern: Pattern::Circular {
                    origin: crate::commands::vector(spec, args, "origin", [0.0; 3])?,
                    axis: direction(spec, args, "axis")?,
                    count: count(spec, args)?,
                    degrees,
                },
            })
        }
        other => Err(CommandError::new("unknown_command", other)),
    }
}

/// `solid` with its copies laid out by `pattern`, joined.
fn patterned(solid: &Body, pattern: &Pattern, path: &[[f64; 3]]) -> Result<Body, CoreError> {
    let mut out = solid.clone();
    match pattern {
        Pattern::Path {
            count,
            spacing,
            turn,
            ..
        } => return solid.along(path, *count, *spacing, *turn),
        Pattern::Linear {
            direction,
            count,
            spacing,
        } => {
            let l = direction.iter().map(|x| x * x).sum::<f64>().sqrt();
            for i in 1..*count {
                let s = spacing * f64::from(i) / l;
                let copy = solid.translated(direction.map(|d| d * s));
                out = out.boolean(Boolean::Union, &copy)?;
            }
        }
        Pattern::Circular {
            origin,
            axis,
            count,
            degrees,
        } => {
            // Round a full turn the last copy would sit on the first, so
            // the step is 360 / count.
            let full = (degrees.abs() - 360.0).abs() < 1e-9;
            let step = if full {
                degrees / f64::from(*count)
            } else {
                degrees / f64::from(count - 1)
            };
            for i in 1..*count {
                let copy = solid.rotated(*origin, *axis, step * f64::from(i))?;
                out = out.boolean(Boolean::Union, &copy)?;
            }
        }
    }
    Ok(out)
}

/// Applies a shell, mirror or pattern to its body.
pub(crate) fn apply_body(
    document: &Document,
    step: StepId,
    operation: &Operation,
    before: &Bodies,
    after: &mut Bodies,
    limit: std::time::Duration,
    cancel: &Cancel,
) -> Result<(), CoreError> {
    let id = match operation {
        Operation::Shell { body, .. }
        | Operation::PushPull { body, .. }
        | Operation::OffsetFaces { body, .. }
        | Operation::DeleteFaces { body, .. }
        | Operation::Thread { body, .. }
        | Operation::MoveHole { body, .. }
        | Operation::MoveElement { body, .. }
        | Operation::Draft { body, .. }
        | Operation::Hole { body, .. }
        | Operation::Mirror { body, .. }
        | Operation::Pattern { body, .. } => *body,
        _ => return Ok(()),
    };
    let solid = before.get(&id).cloned().ok_or_else(|| {
        CoreError::new(
            ErrorKind::MissingBody,
            format!("body {} does not exist at this step", body_id(id)),
        )
    })?;
    let (min, max) = solid.bounding_box();
    let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
    let reach = (size * 0.01).max(0.05);
    let path = match operation {
        Operation::Pattern {
            pattern: Pattern::Path { path, .. },
            ..
        } => path_before(document, *path, step)?,
        _ => Vec::new(),
    };
    let operation = operation.clone();
    let separate = matches!(operation, Operation::Mirror { separate: true, .. });
    let made = isolate::run(limit, cancel, move || -> Result<Body, CoreError> {
        match &operation {
            Operation::Shell {
                open, thickness, ..
            } => solid.shell(open, *thickness, reach),
            Operation::PushPull { at, distance, .. } => solid.push_pull(*at, *distance, reach),
            Operation::OffsetFaces {
                faces, distance, ..
            } => solid.offset_faces(faces, *distance, reach),
            Operation::DeleteFaces { faces, .. } => solid.delete_faces(faces, reach),
            Operation::Thread {
                face,
                diameter,
                pitch,
                length,
                flip,
                real,
                gap,
                ..
            } => {
                let thread = shapeit_core::Thread {
                    diameter: *diameter,
                    pitch: *pitch,
                    length: *length,
                    flip: *flip,
                };
                if *real {
                    solid.threaded_with_gap(*face, &thread, *gap, reach)
                } else {
                    // Only a note: the face must still be able to take it.
                    solid.thread_place_kept(*face, &thread, reach)?;
                    Ok(solid.clone())
                }
            }
            Operation::MoveHole { face, by, .. } => solid.move_hole(*face, *by, reach),
            Operation::MoveElement {
                element, at, by, ..
            } => solid.move_element(*element, *at, *by, reach),
            Operation::Draft {
                faces,
                degrees,
                pull,
                top,
                ..
            } => solid.draft(faces, *degrees, *pull, *top, reach),
            Operation::Hole { at, hole, .. } => solid.hole(*at, hole, reach),
            Operation::Mirror {
                origin,
                normal,
                separate,
                ..
            } => {
                if *separate {
                    solid.mirrored(*origin, *normal)
                } else {
                    solid.with_reflection(*origin, *normal)
                }
            }
            Operation::Pattern { pattern, .. } => patterned(&solid, pattern, &path),
            _ => Err(CoreError::new(
                ErrorKind::InvalidInput,
                "not a body operation",
            )),
        }
    })?;
    made.check_extent()?;
    after.insert(if separate { step } else { id }, made);
    Ok(())
}

/// A fillet or chamfer command as its step.
fn edge_operation(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Operation, CommandError> {
    let chamfer = spec.name == "model.chamfer";
    let body = live_body(document, spec, args, "body")?;
    let edges = points3(spec, args, "edges", true)?;
    if edges.is_empty() {
        return Err(bad("`edges` names no edge"));
    }
    let radius = number(
        spec,
        args,
        if chamfer { "distance" } else { "radius" },
        None,
    )?;
    if radius <= 0.0 {
        return Err(bad(if chamfer {
            "`distance` must be more than 0"
        } else {
            "`radius` must be more than 0"
        }));
    }
    Ok(Operation::Fillet {
        body,
        edges,
        radius,
        chamfer,
    })
}

/// Applies a fillet or chamfer to its body.
pub(crate) fn apply_fillet(
    operation: &Operation,
    before: &Bodies,
    after: &mut Bodies,
    limit: std::time::Duration,
    cancel: &Cancel,
) -> Result<(), CoreError> {
    let Operation::Fillet {
        body,
        edges,
        radius,
        chamfer,
    } = operation
    else {
        return Ok(());
    };
    let solid = before.get(body).cloned().ok_or_else(|| {
        CoreError::new(
            ErrorKind::MissingBody,
            format!("body {} does not exist at this step", body_id(*body)),
        )
    })?;
    let (min, max) = solid.bounding_box();
    let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
    let reach = (size * 0.01).max(0.05);
    let (edges, radius) = (edges.clone(), *radius);
    let profile = if *chamfer {
        shapeit_core::EdgeProfile::Chamfer
    } else {
        shapeit_core::EdgeProfile::Round
    };
    let rounded = isolate::run(limit, cancel, move || {
        solid.fillet(&edges, radius, profile, reach)
    })?;
    after.insert(*body, rounded);
    Ok(())
}

fn segment(s: &regions::Segment) -> Segment {
    match *s {
        regions::Segment::Line { a, b, .. } => Segment::Line { a, b },
        regions::Segment::Arc {
            center,
            radius,
            start,
            sweep,
            ..
        } => Segment::Arc {
            center,
            radius,
            start,
            sweep,
        },
    }
}

fn loop_segments(l: &regions::Loop) -> Vec<Segment> {
    l.segments.iter().map(segment).collect()
}

/// Whether region `inner` fills hole `hole` exactly.
fn fills(hole: &regions::Loop, inner: &Region) -> bool {
    let a = hole.area().abs();
    let b = inner.outer.area().abs();
    (a - b).abs() <= 1e-6 * a.max(1.0) && hole.contains(inner.interior_point())
}

/// The profiles to sweep: chosen regions, those inside the holes of
/// others merged into them.
pub fn profiles(sketch: &Sketch, chosen: &[[f64; 2]]) -> Result<Vec<Profile>, CoreError> {
    let found = regions::regions(sketch);
    let picked: Vec<usize> = if chosen.is_empty() && sketch.even_odd {
        regions::at_even_depth(&found)
    } else if chosen.is_empty() {
        (0..found.len()).collect()
    } else {
        let mut out = Vec::new();
        for p in chosen {
            let index = regions::region_at(&found, *p).ok_or_else(|| {
                CoreError::new(
                    ErrorKind::InvalidInput,
                    format!(
                        "the sketch has no closed region at ({}; {}) any more",
                        p[0], p[1]
                    ),
                )
            })?;
            if !out.contains(&index) {
                out.push(index);
            }
        }
        out
    };
    if picked.is_empty() {
        return Err(CoreError::new(
            ErrorKind::InvalidInput,
            "the sketch has no closed region",
        ));
    }
    let (found, mut picked) = joined(found, picked);
    picked.sort_unstable();
    let mut used = vec![false; found.len()];
    let mut out = Vec::new();
    // Largest first, so islands are taken by the region around them.
    let mut order = picked.clone();
    order.sort_by(|a, b| found[*b].area.total_cmp(&found[*a].area));
    for &index in &order {
        if used[index] {
            continue;
        }
        used[index] = true;
        let region = &found[index];
        let mut holes = Vec::new();
        let mut pending: Vec<regions::Loop> = region.holes.clone();
        while let Some(hole) = pending.pop() {
            let island = picked
                .iter()
                .copied()
                .find(|&j| !used[j] && fills(&hole, &found[j]));
            match island {
                Some(j) => {
                    used[j] = true;
                    pending.extend(found[j].holes.iter().cloned());
                }
                None => holes.push(loop_segments(&hole)),
            }
        }
        out.push(Profile {
            origin: sketch.plane.origin,
            x_axis: sketch.plane.x_axis,
            y_axis: sketch.plane.y_axis,
            outer: loop_segments(&region.outer),
            holes,
        });
    }
    Ok(out)
}

/// Picked regions that lie side by side, as overlapping shapes leave them,
/// made one in the plane: swept apart, the kernel could not join them.
fn joined(found: Vec<regions::Region>, picked: Vec<usize>) -> (Vec<regions::Region>, Vec<usize>) {
    // A piece of an outline, the same whichever way it is walked.
    let key = |s: &regions::Segment| {
        let mut points = Vec::new();
        s.tessellate(&mut points);
        let round = |p: [f64; 2]| p.map(|v| (v * 1e5).round() as i64);
        let (a, b) = (round(s.start()), round(s.end()));
        let along: [f64; 2] = match *s {
            regions::Segment::Line { a, b, .. } => [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            regions::Segment::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                let t = start + sweep / 2.0;
                [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
            }
        };
        (a.min(b), a.max(b), round(along))
    };
    let outline = |i: usize| {
        let region = &found[i];
        std::iter::once(&region.outer)
            .chain(&region.holes)
            .flat_map(|l| &l.segments)
    };
    let mut times = std::collections::BTreeMap::new();
    for &i in &picked {
        for s in outline(i) {
            *times.entry(key(s)).or_insert(0) += 1;
        }
    }
    if times.values().all(|&n| n < 2) {
        return (found, picked);
    }
    let border: Vec<regions::Segment> = picked
        .iter()
        .flat_map(|&i| outline(i))
        .filter(|s| times.get(&key(s)) == Some(&1))
        .cloned()
        .collect();
    let merged = regions::regions_of(&border);
    let inside: Vec<usize> = (0..merged.len())
        .filter(|&i| {
            let p = merged[i].interior_point();
            picked.iter().any(|&j| found[j].contains(p))
        })
        .collect();
    (merged, inside)
}

fn axis_line(sketch: &Sketch, axis: &Axis) -> Result<([f64; 2], [f64; 2]), CoreError> {
    match axis {
        Axis::X => Ok(([0.0, 0.0], [1.0, 0.0])),
        Axis::Y => Ok(([0.0, 0.0], [0.0, 1.0])),
        Axis::Line { line } => {
            let curve = sketch.curves.iter().find(|c| c.id.to_string() == *line);
            match curve.map(|c| &c.geometry) {
                Some(Geometry::Line { a: start, b: end }) => {
                    let (a, b) = (sketch.at(*start), sketch.at(*end));
                    Ok((a, [b[0] - a[0], b[1] - a[1]]))
                }
                _ => Err(CoreError::new(
                    ErrorKind::InvalidInput,
                    format!("the axis {line} is no longer a line of the sketch"),
                )),
            }
        }
    }
}

/// The curves of the sketch step `id` (before `step`) as one chain of
/// points in space.
/// The curves of a sketch as pieces of a path, in space.
fn path_pieces(operation: &Operation) -> Result<Vec<Vec<[f64; 3]>>, &'static str> {
    Ok(match operation {
        Operation::SpaceSketch { sketch } => sketch
            .curves
            .iter()
            .filter(|c| !c.construction)
            .map(|c| sketch.polyline(c.id))
            .collect(),
        Operation::Sketch { sketch } => {
            let mut out = Vec::new();
            for c in sketch.curves.iter().filter(|c| !c.construction) {
                let flat: Vec<[f64; 2]> = match &c.geometry {
                    Geometry::Line { a, b } => vec![sketch.at(*a), sketch.at(*b)],
                    Geometry::Arc { center, start, end } => {
                        let (o, s, e) = (sketch.at(*center), sketch.at(*start), sketch.at(*end));
                        let r = (s[0] - o[0]).hypot(s[1] - o[1]);
                        let a0 = (s[1] - o[1]).atan2(s[0] - o[0]);
                        let mut sweep = (e[1] - o[1]).atan2(e[0] - o[0]) - a0;
                        if sweep <= 0.0 {
                            sweep += std::f64::consts::TAU;
                        }
                        let n = ((sweep.to_degrees() / 5.0).ceil() as usize).max(2);
                        (0..=n)
                            .map(|k| {
                                let t = a0 + sweep * k as f64 / n as f64;
                                [o[0] + r * t.cos(), o[1] + r * t.sin()]
                            })
                            .collect()
                    }
                    Geometry::Spline {
                        points,
                        spline,
                        closed,
                    } => {
                        let through: Vec<[f64; 2]> = points.iter().map(|p| sketch.at(*p)).collect();
                        let mut line =
                            shapeit_sketch::regions::spline_points(&through, *spline, *closed);
                        if *closed {
                            line.extend(line.first().copied());
                        }
                        line
                    }
                    Geometry::Point { .. } => continue,
                    _ => {
                        return Err("may hold only lines, arcs and splines");
                    }
                };
                out.push(flat.iter().map(|p| sketch.plane.to_world(*p)).collect());
            }
            out
        }
        _ => return Err("is not a sketch"),
    })
}

/// The path the curves of a sketch make, when they make one.
pub fn path_of(operation: &Operation) -> Option<Vec<[f64; 3]>> {
    chain(path_pieces(operation).ok()?)
}

fn path_before(document: &Document, id: StepId, step: StepId) -> Result<Vec<[f64; 3]>, CoreError> {
    let bad = |m: String| CoreError::new(ErrorKind::InvalidInput, m);
    let at = |s: StepId| document.steps.iter().position(|x| x.id == s);
    let pieces: Vec<Vec<[f64; 3]>> = match (at(id), at(step)) {
        (Some(i), Some(j)) if i < j && !document.steps[i].suppressed => {
            path_pieces(&document.steps[i].operation)
                .map_err(|why| bad(format!("the path {} {why}", step_id(id))))?
        }
        _ => {
            return Err(CoreError::new(
                ErrorKind::MissingBody,
                format!("the path {} does not exist before this step", step_id(id)),
            ));
        }
    };
    chain(pieces).ok_or_else(|| {
        bad(format!(
            "the curves of the path {} must join end to end",
            step_id(id)
        ))
    })
}

/// Pieces joined end to end into one chain, each used once; a loop of
/// them starts where the first one does.
fn chain(mut pieces: Vec<Vec<[f64; 3]>>) -> Option<Vec<[f64; 3]>> {
    pieces.retain(|p| p.len() >= 2);
    if pieces.is_empty() {
        return None;
    }
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6);
    let ends = |p: &Vec<[f64; 3]>| (p[0], p[p.len() - 1]);
    // Start at an end no other piece touches.
    let lonely = |q: [f64; 3], me: usize, all: &Vec<Vec<[f64; 3]>>| {
        !all.iter().enumerate().any(|(k, p)| {
            k != me && {
                let (a, b) = ends(p);
                near(a, q) || near(b, q)
            }
        })
    };
    let first = (0..pieces.len()).find_map(|k| {
        let (a, b) = ends(&pieces[k]);
        if lonely(a, k, &pieces) {
            Some((k, false))
        } else if lonely(b, k, &pieces) {
            Some((k, true))
        } else {
            None
        }
    });
    // Pieces that close on themselves have no lonely end: the path starts
    // where the first of them does.
    let first = first.unwrap_or((0, false));
    let mut piece = pieces.remove(first.0);
    if first.1 {
        piece.reverse();
    }
    let mut out = piece;
    while !pieces.is_empty() {
        let tail = out[out.len() - 1];
        let next = pieces.iter().position(|p| {
            let (a, b) = ends(p);
            near(a, tail) || near(b, tail)
        })?;
        let mut p = pieces.remove(next);
        if !near(p[0], tail) {
            p.reverse();
        }
        out.extend(p.into_iter().skip(1));
    }
    Some(out)
}

/// The sketch step `id`, which must come before `step`.
fn sketch_before(document: &Document, id: StepId, step: StepId) -> Result<&Sketch, CoreError> {
    let at = |s: StepId| document.steps.iter().position(|x| x.id == s);
    match (at(id), at(step)) {
        (Some(i), Some(j)) if i < j => match &document.steps[i].operation {
            Operation::Sketch { sketch } if !document.steps[i].suppressed => Ok(sketch),
            Operation::Sketch { .. } => Err(CoreError::new(
                ErrorKind::MissingBody,
                format!("the sketch {} is suppressed", step_id(id)),
            )),
            _ => Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("{} is not a sketch on a plane", step_id(id)),
            )),
        },
        _ => Err(CoreError::new(
            ErrorKind::MissingBody,
            format!("the sketch {} does not exist before this step", step_id(id)),
        )),
    }
}

/// The body a step that only takes material away works on.
pub(crate) fn cut_target(
    operation: &Operation,
    combine: Combine,
    target: Option<StepId>,
) -> Option<StepId> {
    changes_target(combine, target)
        .filter(|_| matches!(resolved(operation), Combine::Cut | Combine::Intersect))
}

/// What the swept body does with the target, `auto` decided.
fn resolved(operation: &Operation) -> Combine {
    let (combine, pulled_out) = match operation {
        Operation::Extrude {
            combine, extent, ..
        } => (
            *combine,
            !matches!(
                extent,
                Extent::Distance { distance } if *distance < 0.0
            ) && !matches!(extent, Extent::ThroughAll { forward: false }),
        ),
        Operation::Revolve { combine, .. }
        | Operation::Sweep { combine, .. }
        | Operation::Loft { combine, .. } => (*combine, true),
        _ => (Combine::New, true),
    };
    match combine {
        Combine::Auto if pulled_out => Combine::Join,
        Combine::Auto => Combine::Cut,
        other => other,
    }
}

/// Applies an extrusion or revolution to the bodies before it.
pub(crate) fn apply(
    document: &Document,
    step: StepId,
    operation: &Operation,
    before: &Bodies,
    after: &mut Bodies,
    limit: std::time::Duration,
    cancel: &Cancel,
) -> Result<(), CoreError> {
    let (sketch_id, chosen, target, combine) = match operation {
        Operation::Extrude {
            sketch,
            regions,
            target,
            combine,
            ..
        }
        | Operation::Revolve {
            sketch,
            regions,
            target,
            combine,
            ..
        }
        | Operation::Sweep {
            sketch,
            regions,
            target,
            combine,
            ..
        }
        | Operation::Loft {
            sketch,
            regions,
            target,
            combine,
            ..
        } => (*sketch, regions.clone(), *target, *combine),
        _ => return Ok(()),
    };
    let mut sketch = sketch_before(document, sketch_id, step)?.clone();
    // An offset sweep starts from a plane moved along the normal.
    let offset = match operation {
        Operation::Extrude { offset, .. } => *offset,
        _ => 0.0,
    };
    if offset != 0.0 {
        let n = sketch.plane.normal();
        sketch.plane.origin = std::array::from_fn(|i| sketch.plane.origin[i] + n[i] * offset);
    }
    // What a sweep follows and the further sections of a loft.
    let path = match operation {
        Operation::Sweep { path, .. } => path_before(document, *path, step)?,
        _ => Vec::new(),
    };
    let sections = match operation {
        Operation::Loft { sections, .. } => {
            let mut out = Vec::new();
            for id in sections {
                let section = sketch_before(document, *id, step)?;
                match profiles(section, &[])?.as_slice() {
                    [one] => out.push(one.clone()),
                    _ => {
                        return Err(CoreError::new(
                            ErrorKind::InvalidInput,
                            format!(
                                "the loft section {} must hold one closed region",
                                step_id(*id)
                            ),
                        ));
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    };
    let mut operation_copy = operation.clone();
    // Through all: as far as the farthest body before the step reaches
    // from the sketch plane, and a little more.
    if let Operation::Extrude { extent, .. } = &mut operation_copy
        && let Extent::ThroughAll { forward } = *extent
    {
        let (o, n) = (sketch.plane.to_world([0.0, 0.0]), sketch.plane.normal());
        // A cut only has its target to get through; what else stands
        // about is no matter to it.
        let only = cut_target(operation, combine, target);
        let reach = before
            .iter()
            .filter(|(id, _)| only.is_none_or(|t| **id == t))
            .map(|(_, body)| {
                let (min, max) = body.bounding_box();
                (0..8)
                    .map(|k| {
                        let c = [0, 1, 2].map(|i| if k >> i & 1 == 1 { max[i] } else { min[i] });
                        let d: f64 = (0..3).map(|i| (c[i] - o[i]) * n[i]).sum();
                        if forward { d } else { -d }
                    })
                    .fold(0.0, f64::max)
            })
            .fold(0.0, f64::max);
        if reach <= 0.0 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "there is no body on that side of the sketch to go through",
            ));
        }
        let distance = reach * 1.02 + 0.5;
        *extent = Extent::Distance {
            distance: if forward { distance } else { -distance },
        };
    }
    // On a face of the target, a sweep that starts on the face shares it
    // with the target, which the kernel cannot join exactly. It starts a
    // hair inside the target instead (or ends a hair outside it for a cut):
    // the same shape, in general position.
    if let (Some(target), Operation::Extrude { extent, .. }) = (
        changes_target(combine, target).filter(|t| offset == 0.0 && face_body(&sketch) == Some(*t)),
        &mut operation_copy,
    ) && let Some(body) = before.get(&target)
    {
        let (min, max) = body.bounding_box();
        let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
        let hair = (size * 4e-4).max(0.01);
        if let Extent::Distance { distance } = *extent {
            *extent = if distance > 0.0 {
                Extent::TwoSides {
                    forward: distance,
                    backward: hair,
                }
            } else {
                Extent::TwoSides {
                    forward: hair,
                    backward: -distance,
                }
            };
        }
    }
    let resolved_combine = resolved(operation);
    let meshed = changes_target(combine, target)
        .and_then(|t| before.get(&t))
        .filter(|b| !b.is_exact())
        .cloned();
    let swept = isolate::run(limit, cancel, move || -> Result<Body, CoreError> {
        if let Operation::Sweep { diameter, wall, .. } = operation_copy
            && diameter > 0.0
        {
            let tube = Body::route(&path, diameter, wall, 0.0)?;
            return match &meshed {
                Some(target) => tube.meshed_beside(target),
                None => Ok(tube),
            };
        }
        let mut body: Option<Body> = None;
        for profile in profiles(&sketch, &chosen)? {
            let next = match &operation_copy {
                Operation::Extrude { extent, .. } => profile.extrude(*extent)?,
                Operation::Revolve { axis, degrees, .. } => {
                    let (point, direction) = axis_line(&sketch, axis)?;
                    profile.revolve(point, direction, *degrees)?
                }
                Operation::Sweep { .. } => profile.sweep(&path)?,
                // (A tube was made before this.)
                Operation::Loft { .. } => {
                    let mut all = vec![profile];
                    all.extend(sections.iter().cloned());
                    Profile::loft(&all)?
                }
                _ => {
                    return Err(CoreError::new(ErrorKind::InvalidInput, "not a sweep"));
                }
            };
            let next = match &meshed {
                Some(target) => next.meshed_beside(target)?,
                None => next,
            };
            body = Some(match body {
                None => next,
                Some(b) => b.boolean(Boolean::Union, &next)?,
            });
        }
        body.ok_or_else(|| CoreError::new(ErrorKind::InvalidInput, "nothing to sweep"))
    })?;
    swept.check_extent()?;
    match changes_target(combine, target) {
        None => {
            after.insert(step, swept);
        }
        Some(target) => {
            let body = before.get(&target).cloned().ok_or_else(|| {
                CoreError::new(
                    ErrorKind::MissingBody,
                    format!("body {} does not exist at this step", body_id(target)),
                )
            })?;
            let boolean = match resolved_combine {
                Combine::Cut => Boolean::Difference,
                Combine::Intersect => Boolean::Intersection,
                _ => Boolean::Union,
            };
            let combined = isolate::run(limit, cancel, move || body.boolean(boolean, &swept))?;
            after.insert(target, combined);
        }
    }
    Ok(())
}

/// What a feature step did, for whoever ran it.
pub(crate) fn details(operation: &Operation) -> Value {
    match operation {
        Operation::Extrude {
            combine, target, ..
        }
        | Operation::Revolve {
            combine, target, ..
        }
        | Operation::Sweep {
            combine, target, ..
        }
        | Operation::Loft {
            combine, target, ..
        } => {
            let target = changes_target(*combine, *target);
            json!({
                "combine": match (target, resolved(operation)) {
                    (None, _) | (_, Combine::New | Combine::Auto) => "new",
                    (_, Combine::Join) => "join",
                    (_, Combine::Cut) => "cut",
                    (_, Combine::Intersect) => "intersect",
                },
                "target": target.map(body_id),
            })
        }
        _ => Value::Null,
    }
}
