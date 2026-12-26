//! Construction planes and axes (plan phase 4): steps that make no body
//! but give sketches a plane to lie on and operations a line to turn
//! round. Seven ways to set a plane, five to set an axis; each is worked
//! out when the command runs and kept as a plain plane or line.

use serde_json::Value;
use shapeit_sketch::{PlaneSource, SketchPlane};

use crate::commands::{CommandError, Spec, arg, optional};
use crate::model::Operation;
use crate::sketching::plane_from;
use crate::{Document, StepId};

pub(crate) const SPECS: &[Spec] = &[
    Spec {
        name: "model.plane",
        summary: "Construction plane; how: offset, three_points, point_normal, angle, midplane, normal_to_line, line_point.",
        args: &[
            optional("how", "text", "", "offset"),
            optional("base", "text", "", "xy"),
            optional("other", "text", "", "none"),
            optional("distance", "number", "mm", "0"),
            optional("degrees", "number", "deg", "0"),
            optional("origin", "vector", "mm", "[0,0,0]"),
            optional("normal", "vector", "", "none"),
            optional("line", "text", "", "none"),
            optional("points", "points", "mm", "none"),
            optional("face", "text", "", "none"),
        ],
    },
    Spec {
        name: "model.axis",
        summary: "Construction axis; how: two_points, point_direction, planes, normal, world.",
        args: &[
            arg("how", "text", ""),
            optional("points", "points", "mm", "none"),
            optional("origin", "vector", "mm", "[0,0,0]"),
            optional("direction", "vector", "", "none"),
            optional("base", "text", "", "xy"),
            optional("other", "text", "", "none"),
            optional("axis", "text", "", "z"),
        ],
    },
];

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V) -> Option<V> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-9).then(|| scale(a, 1.0 / l))
}

/// The text id of a construction plane or axis: `d<n>`.
pub fn datum_id(id: StepId) -> String {
    format!("d{}", id.0)
}

fn step_of(text: &str) -> Option<StepId> {
    text.trim()
        .strip_prefix('d')
        .and_then(|n| n.parse().ok())
        .map(StepId)
}

/// A plane by name: xy, xz, yz or a construction plane d<n>.
pub fn plane(document: &Document, text: &str) -> Result<SketchPlane, CommandError> {
    match text.trim() {
        "xy" => Ok(SketchPlane::xy()),
        "xz" => Ok(SketchPlane::xz()),
        "yz" => Ok(SketchPlane::yz()),
        other => {
            let id = step_of(other)
                .ok_or_else(|| bad(format!("{other} is not xy, xz, yz or a plane d<n>")))?;
            match document.step(id).map(|s| &s.operation) {
                Some(Operation::Plane { plane }) => Ok(plane.clone()),
                _ => Err(CommandError::new(
                    "unknown_plane",
                    format!("there is no construction plane {other}"),
                )),
            }
        }
    }
}

/// The construction planes and axes not deleted, in step order.
pub fn live(document: &Document) -> Vec<(StepId, &Operation)> {
    live_of(document, |op| {
        matches!(op, Operation::Plane { .. } | Operation::Axis { .. })
    })
}

/// Scans (Д-37) that are in the model now: not suppressed, rolled back
/// or deleted.
pub fn scans(document: &Document) -> Vec<(StepId, &Operation)> {
    live_of(document, |op| matches!(op, Operation::Scan { .. }))
}

fn live_of(document: &Document, kind: impl Fn(&Operation) -> bool) -> Vec<(StepId, &Operation)> {
    let built = document.built_until().unwrap_or(document.steps.len());
    let deleted: std::collections::HashSet<StepId> = document
        .steps
        .iter()
        .filter_map(|s| match &s.operation {
            Operation::Delete { bodies } => Some(bodies.iter().copied()),
            _ => None,
        })
        .flatten()
        .collect();
    document
        .steps
        .iter()
        .take(built)
        .filter(|s| kind(&s.operation) && !s.suppressed)
        .filter(|s| !deleted.contains(&s.id))
        .map(|s| (s.id, &s.operation))
        .collect()
}

/// A line by an axis d<n>.
fn axis(document: &Document, text: &str) -> Result<(V, V), CommandError> {
    let id = step_of(text).ok_or_else(|| bad(format!("{text} is not an axis d<n>")))?;
    match document.step(id).map(|s| &s.operation) {
        Some(Operation::Axis { origin, direction }) => Ok((*origin, *direction)),
        _ => Err(CommandError::new(
            "unknown_axis",
            format!("there is no construction axis {text}"),
        )),
    }
}

fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .filter(|s| *s != "none")
}

fn number(args: &Value, name: &str) -> Result<f64, CommandError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(0.0),
        Some(v) => v
            .as_f64()
            .or_else(|| {
                v.as_str()
                    .and_then(|s| s.trim().replace(',', ".").parse().ok())
            })
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad(format!("`{name}` must be a number"))),
    }
}

fn vector(args: &Value, name: &str) -> Result<Option<V>, CommandError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let items = v
                .as_array()
                .filter(|a| a.len() == 3)
                .ok_or_else(|| bad(format!("`{name}` must be three numbers")))?;
            let mut out = [0.0; 3];
            for (o, item) in out.iter_mut().zip(items) {
                *o = item
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| bad(format!("`{name}` must be three numbers")))?;
            }
            Ok(Some(out))
        }
    }
}

fn points(args: &Value) -> Result<Vec<V>, CommandError> {
    let Some(list) = args.get("points").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    list.as_array()
        .ok_or_else(|| bad("`points` is a list of [x,y,z]"))?
        .iter()
        .map(|p| vector(&serde_json::json!({ "p": p }), "p").map(|v| v.unwrap_or_default()))
        .collect()
}

/// The line of `line` (an axis) or of the first two `points`.
fn line(document: &Document, args: &Value) -> Result<(V, V), CommandError> {
    if let Some(name) = text(args, "line") {
        return axis(document, name);
    }
    match points(args)?.as_slice() {
        [a, b, ..] => Ok((
            *a,
            unit(sub(*b, *a)).ok_or_else(|| bad("the two points are the same"))?,
        )),
        _ => Err(bad("give `line` (an axis d<n>) or two `points`")),
    }
}

fn custom(origin: V, normal: V, x: Option<V>) -> Result<SketchPlane, CommandError> {
    let mut p = plane_from(origin, normal, x).ok_or_else(|| bad("the plane has no direction"))?;
    p.source = PlaneSource::Custom;
    Ok(p)
}

/// A construction plane or axis command as its step.
pub(crate) fn operation(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Operation, CommandError> {
    let how = text(args, "how").unwrap_or(if spec.name == "model.plane" {
        "offset"
    } else {
        ""
    });
    let base = || plane(document, text(args, "base").unwrap_or("xy"));
    let other = || {
        plane(
            document,
            text(args, "other").ok_or_else(|| bad("`other` names the second plane"))?,
        )
    };
    let origin = vector(args, "origin")?.unwrap_or([0.0; 3]);
    if spec.name == "model.plane" {
        let made = match how {
            "offset" => {
                let b = base()?;
                let n = b.normal();
                let mut p = b;
                p.origin = add(p.origin, scale(n, number(args, "distance")?));
                p.source = PlaneSource::Custom;
                p
            }
            "three_points" => match points(args)?.as_slice() {
                [a, b, c] => {
                    let n = cross(sub(*b, *a), sub(*c, *a));
                    custom(*a, n, Some(sub(*b, *a)))
                        .map_err(|_| bad("the three points are on one line"))?
                }
                _ => return Err(bad("three_points needs three `points`")),
            },
            "point_normal" => {
                let n =
                    vector(args, "normal")?.ok_or_else(|| bad("point_normal needs `normal`"))?;
                // On a face of a body (`distance` above it) the plane
                // goes with the face.
                match text(args, "face") {
                    None => custom(origin, n, None)?,
                    Some(face) => {
                        let offset = number(args, "distance")?;
                        let mut p = custom(origin, n, None)?;
                        p.origin = add(p.origin, scale(p.normal(), offset));
                        p.source = PlaneSource::Face {
                            face: face.to_owned(),
                            offset,
                        };
                        p
                    }
                }
            }
            "angle" => {
                let b = base()?;
                // Round the base's own x axis unless a line is given.
                let (at, d) = if text(args, "line").is_none() && points(args)?.is_empty() {
                    (b.origin, b.x_axis)
                } else {
                    line(document, args)?
                };
                // The base's normal turned round the line (Rodrigues).
                let n = b.normal();
                let (s, c) = number(args, "degrees")?.to_radians().sin_cos();
                let turned = add(
                    add(scale(n, c), scale(cross(d, n), s)),
                    scale(d, dot(d, n) * (1.0 - c)),
                );
                let mut p = custom(at, turned, Some(d))?;
                p.origin = add(p.origin, scale(p.normal(), number(args, "distance")?));
                p
            }
            "midplane" => {
                let (a, b) = (base()?, other()?);
                let n = a.normal();
                if dot(n, b.normal()).abs() < 1.0 - 1e-6 {
                    return Err(bad("a midplane needs two parallel planes"));
                }
                let gap = dot(sub(b.origin, a.origin), n);
                let mut p = a;
                p.origin = add(p.origin, scale(n, gap / 2.0));
                p.source = PlaneSource::Custom;
                p
            }
            "normal_to_line" => {
                let (at, d) = line(document, args)?;
                let o = vector(args, "origin")?.unwrap_or(at);
                custom(o, d, None)?
            }
            "line_point" => {
                let (at, d) = line(document, args)?;
                let n = cross(d, sub(origin, at));
                custom(at, n, Some(d)).map_err(|_| bad("the point is on the line"))?
            }
            other => {
                return Err(bad(format!(
                    "`how` is offset, three_points, point_normal, angle, midplane, normal_to_line or line_point, not {other}"
                )));
            }
        };
        return Ok(Operation::Plane { plane: made });
    }
    let (origin, direction) = match how {
        "two_points" => match points(args)?.as_slice() {
            [a, b] => (
                *a,
                unit(sub(*b, *a)).ok_or_else(|| bad("the two points are the same"))?,
            ),
            _ => return Err(bad("two_points needs two `points`")),
        },
        "point_direction" => {
            let d = vector(args, "direction")?
                .ok_or_else(|| bad("point_direction needs `direction`"))?;
            (
                origin,
                unit(d).ok_or_else(|| bad("`direction` must not be zero"))?,
            )
        }
        "planes" => {
            let (a, b) = (base()?, other()?);
            let (na, nb) = (a.normal(), b.normal());
            let d = unit(cross(na, nb)).ok_or_else(|| bad("the planes are parallel"))?;
            // The point of the line nearest the first plane's origin:
            // on both planes and across the line.
            let (ha, hb) = (dot(na, a.origin), dot(nb, b.origin));
            let k = dot(na, nb);
            let det = 1.0 - k * k;
            let ca = (ha - hb * k) / det;
            let cb = (hb - ha * k) / det;
            let p = add(scale(na, ca), scale(nb, cb));
            let p = add(p, scale(d, dot(sub(a.origin, p), d)));
            (p, d)
        }
        "normal" => {
            let b = base()?;
            let n = b.normal();
            (sub(origin, scale(n, dot(sub(origin, b.origin), n))), n)
        }
        "world" => {
            let d = match text(args, "axis").unwrap_or("z") {
                "x" => [1.0, 0.0, 0.0],
                "y" => [0.0, 1.0, 0.0],
                "z" => [0.0, 0.0, 1.0],
                other => return Err(bad(format!("`axis` is x, y or z, not {other}"))),
            };
            (origin, d)
        }
        other => {
            return Err(bad(format!(
                "`how` is two_points, point_direction, planes, normal or world, not {other}"
            )));
        }
    };
    if origin.iter().any(|v| v.abs() > 1e6) {
        return Err(bad("the axis is too far away"));
    }
    Ok(Operation::Axis { origin, direction })
}
