//! Sketch commands (plan phase 3): `sketch.new` adds a sketch step; every
//! other `sketch.*` command changes that step in place, so a sketch is one
//! line of the history however many curves it has. Each change is solved
//! at once; a change that would make the constraints contradict each other
//! is refused with the ids that conflict.
//!
//! Sketches are named by their step (`s<n>`); inside a sketch, points are
//! `p<n>`, curves `c<n>`, constraints `k<n>` and dimensions `d<n>`. A point
//! argument is either coordinates (`[x, y]`, or `[x, y, z]` in a sketch in
//! space) or the id of a point of the sketch, which the new curve then
//! shares.

use serde_json::{Value, json};
use shapeit_sketch::space::{Constraint3, Geometry3, Measure3, Sketch3};
use shapeit_sketch::tools::End;
use shapeit_sketch::{
    Constraint, CurveId, DimensionId, Measure, PlaneSource, PointId, Sketch, SketchError,
    SketchPlane, SplineKind, Status, regions,
};

use crate::commands::{Command, CommandError, Spec, step_id};
use crate::model::{Document, Operation, StepId};

/// The argument names every sketch command takes first.
pub(crate) fn is_sketch_command(name: &str) -> bool {
    name.starts_with("sketch.")
}

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

fn refused(error: SketchError) -> CommandError {
    let code = match error {
        SketchError::Unknown(_) => "unknown_item",
        SketchError::Unsuitable { .. } => "unsuitable",
        SketchError::BadValue(_) => "bad_value",
    };
    CommandError::new(code, error.to_string())
}

fn get<'a>(spec: &Spec, args: &'a Value, name: &str) -> Result<&'a Value, CommandError> {
    match args.get(name) {
        Some(v) if !v.is_null() => Ok(v),
        _ => Err(CommandError::new(
            "missing_argument",
            format!("{} needs `{name}`", spec.name),
        )),
    }
}

fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => shapeit_numbers::evaluate_plain(s).ok(),
        _ => None,
    }
    .filter(|v| v.is_finite())
}

fn number(spec: &Spec, args: &Value, name: &str) -> Result<f64, CommandError> {
    number_of(get(spec, args, name)?)
        .ok_or_else(|| bad(format!("`{name}` must be a number or an expression")))
}

fn number_or(args: &Value, name: &str, default: f64) -> Result<f64, CommandError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => number_of(v).ok_or_else(|| bad(format!("`{name}` must be a number"))),
    }
}

fn flag(args: &Value, name: &str, default: bool) -> Result<bool, CommandError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(format!("`{name}` must be true or false"))),
    }
}

fn coordinates<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let items = value.as_array()?;
    if items.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = number_of(item)?;
    }
    Some(out)
}

fn xy(spec: &Spec, args: &Value, name: &str) -> Result<[f64; 2], CommandError> {
    coordinates(get(spec, args, name)?).ok_or_else(|| bad(format!("`{name}` must be [x, y]")))
}

fn xyz(value: &Value, name: &str) -> Result<[f64; 3], CommandError> {
    coordinates(value).ok_or_else(|| bad(format!("`{name}` must be [x, y, z]")))
}

fn end(spec: &Spec, args: &Value, name: &str) -> Result<End, CommandError> {
    let value = get(spec, args, name)?;
    if let Some(text) = value.as_str() {
        return text
            .parse::<PointId>()
            .map(End::Existing)
            .map_err(|()| bad(format!("`{name}` must be [x, y] or a point id such as p1")));
    }
    coordinates(value)
        .map(End::New)
        .ok_or_else(|| bad(format!("`{name}` must be [x, y] or a point id such as p1")))
}

fn id<T: std::str::FromStr>(
    spec: &Spec,
    args: &Value,
    name: &str,
    like: &str,
) -> Result<T, CommandError> {
    get(spec, args, name)?
        .as_str()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| bad(format!("`{name}` must be an id such as {like}")))
}

fn ids(spec: &Spec, args: &Value, name: &str) -> Result<Vec<String>, CommandError> {
    let value = get(spec, args, name)?;
    let list: Vec<String> = match value {
        Value::String(s) => s
            .split([',', ' '])
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::Array(items) => items
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(|| bad(format!("`{name}` must be a list of ids")))?,
        _ => return Err(bad(format!("`{name}` must be a list of ids"))),
    };
    if list.is_empty() {
        return Err(bad(format!("`{name}` is empty")));
    }
    Ok(list)
}

fn curves(spec: &Spec, args: &Value, name: &str) -> Result<Vec<CurveId>, CommandError> {
    ids(spec, args, name)?
        .iter()
        .map(|t| {
            t.parse()
                .map_err(|()| bad(format!("`{t}` is not a curve id such as c1")))
        })
        .collect()
}

fn points<const N: usize>(
    spec: &Spec,
    args: &Value,
    name: &str,
) -> Result<Vec<[f64; N]>, CommandError> {
    let list = get(spec, args, name)?
        .as_array()
        .ok_or_else(|| bad(format!("`{name}` must be a list of points")))?;
    list.iter()
        .map(|v| {
            coordinates(v).ok_or_else(|| bad(format!("every point of `{name}` needs {N} numbers")))
        })
        .collect()
}

/// The sketch a command works on.
enum Target {
    Plane(StepId, Sketch),
    Space(StepId, Sketch3),
}

fn target(document: &Document, spec: &Spec, args: &Value) -> Result<Target, CommandError> {
    let value = get(spec, args, "sketch")?;
    let text = match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return Err(bad("`sketch` must be a sketch id such as s1")),
    };
    let step = text
        .strip_prefix('s')
        .unwrap_or(&text)
        .parse()
        .map(StepId)
        .map_err(|_| bad("`sketch` must be a sketch id such as s1"))?;
    match document.step(step).map(|s| &s.operation) {
        Some(Operation::Sketch { sketch }) => Ok(Target::Plane(step, sketch.clone())),
        Some(Operation::SpaceSketch { sketch }) => Ok(Target::Space(step, sketch.clone())),
        Some(_) => Err(CommandError::new(
            "not_a_sketch",
            format!("{} is not a sketch", step_id(step)),
        )),
        None => Err(CommandError::new(
            "unknown_sketch",
            format!(
                "there is no sketch {}; `list` with kind steps names them",
                step_id(step)
            ),
        )),
    }
}

fn plane_only(spec: &Spec) -> CommandError {
    CommandError::new(
        "unsuitable",
        format!("{} works in a sketch on a plane, not in space", spec.name),
    )
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (l > 1e-12 && l.is_finite()).then(|| v.map(|x| x / l))
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// A plane through `origin` with `normal`; its x axis is `x_axis` laid
/// onto the plane, or the model axis most across the normal.
pub fn plane_from(
    origin: [f64; 3],
    normal: [f64; 3],
    x_axis: Option<[f64; 3]>,
) -> Option<SketchPlane> {
    let n = unit(normal)?;
    let along = |v: [f64; 3]| {
        let d = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
        unit([v[0] - d * n[0], v[1] - d * n[1], v[2] - d * n[2]])
    };
    let x = match x_axis.and_then(along) {
        Some(x) => x,
        None => {
            let pick = if n[2].abs() > 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 0.0, 1.0]
            };
            // Upright planes get z as their y axis, so x = y × n.
            if pick == [0.0, 0.0, 1.0] {
                unit(cross(pick, n))?
            } else {
                along(pick)?
            }
        }
    };
    let y = cross(n, x);
    Some(SketchPlane {
        source: PlaneSource::Custom,
        origin,
        x_axis: x,
        y_axis: y,
    })
}

fn new_sketch(document: &Document, spec: &Spec, args: &Value) -> Result<Operation, CommandError> {
    let plane = args.get("plane").and_then(Value::as_str).unwrap_or("xy");
    let origin = match args.get("origin") {
        None | Some(Value::Null) => [0.0; 3],
        Some(v) => xyz(v, "origin")?,
    };
    let normal = match args.get("normal") {
        None | Some(Value::Null) => None,
        Some(v) => Some(xyz(v, "normal")?),
    };
    let x_axis = match args.get("x_axis") {
        None | Some(Value::Null) => None,
        Some(v) => Some(xyz(v, "x_axis")?),
    };
    let face = args.get("face").and_then(Value::as_str).map(str::to_owned);
    if plane == "space" {
        return Ok(Operation::SpaceSketch {
            sketch: Sketch3::default(),
        });
    }
    let mut chosen = match (plane, normal) {
        ("custom", None) => return Err(bad("plane custom needs `normal`")),
        (name, None) if name.starts_with('d') => {
            let mut p = crate::datums::plane(document, name)?;
            p.source = PlaneSource::Datum {
                datum: name.trim().to_owned(),
            };
            p
        }
        (_, Some(normal)) => {
            plane_from(origin, normal, x_axis).ok_or_else(|| bad("`normal` must not be zero"))?
        }
        ("xy", None) => SketchPlane::xy(),
        ("xz", None) => SketchPlane::xz(),
        ("yz", None) => SketchPlane::yz(),
        (other, None) => {
            return Err(bad(format!(
                "{} takes plane xy, xz, yz or space, or a normal; not {other}",
                spec.name
            )));
        }
    };
    // A named plane goes through `origin`; a construction plane keeps
    // its own.
    if normal.is_none() && !matches!(chosen.source, PlaneSource::Datum { .. }) {
        chosen.origin = origin;
    }
    if let Some(face) = face {
        chosen.source = PlaneSource::Face { face, offset: 0.0 };
    }
    Ok(Operation::Sketch {
        sketch: Sketch::new(chosen),
    })
}

/// What a sketch is like after a change, for the one who made it.
pub fn summary(sketch: &mut Sketch) -> Value {
    let solved = sketch.solve();
    let regions = regions::regions(sketch);
    json!({
        "status": solved.status,
        "degrees_of_freedom": solved.dof,
        "free_points": solved.free_points.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "conflicting": solved.conflicting_constraints.iter().map(ToString::to_string)
            .chain(solved.conflicting_dimensions.iter().map(ToString::to_string)).collect::<Vec<_>>(),
        "regions": regions.iter().map(|r| json!({
            "area": (r.area * 1e6).round() / 1e6,
            "holes": r.holes.len(),
            "inside": r.interior_point(),
        })).collect::<Vec<_>>(),
    })
}

fn added(before: &Sketch, after: &Sketch) -> Value {
    let new_points: Vec<String> = after
        .points
        .iter()
        .filter(|p| before.point(p.id).is_none())
        .map(|p| p.id.to_string())
        .collect();
    let new_curves: Vec<String> = after
        .curves
        .iter()
        .filter(|c| before.curve(c.id).is_none())
        .map(|c| c.id.to_string())
        .collect();
    let new_constraints: Vec<String> = after
        .constraints
        .iter()
        .filter(|c| !before.constraints.iter().any(|b| b.id == c.id))
        .map(|c| c.id.to_string())
        .collect();
    let new_dimensions: Vec<String> = after
        .dimensions
        .iter()
        .filter(|d| !before.dimensions.iter().any(|b| b.id == d.id))
        .map(|d| d.id.to_string())
        .collect();
    json!({
        "points": new_points,
        "curves": new_curves,
        "constraints": new_constraints,
        "dimensions": new_dimensions,
    })
}

fn finish(step: StepId, before: &Sketch, mut sketch: Sketch) -> Result<Command, CommandError> {
    let solved = sketch.solve();
    if solved.status == Status::Conflict {
        let named: Vec<String> = solved
            .conflicting_constraints
            .iter()
            .map(ToString::to_string)
            .chain(
                solved
                    .conflicting_dimensions
                    .iter()
                    .map(ToString::to_string),
            )
            .collect();
        return Err(CommandError::new(
            "conflict",
            format!(
                "this would make the sketch contradict itself; in conflict: {}",
                named.join(", ")
            ),
        ));
    }
    let collapsed: Vec<String> = sketch
        .collapsed()
        .into_iter()
        .filter(|c| before.collapsed().iter().all(|b| b != c))
        .map(|c| c.to_string())
        .collect();
    if !collapsed.is_empty() {
        return Err(CommandError::new(
            "conflict",
            format!(
                "this would shrink {} to nothing; the constraints contradict each other",
                collapsed.join(", ")
            ),
        ));
    }
    let mut details = summary(&mut sketch);
    if let Some(map) = details.as_object_mut() {
        map.insert("sketch".into(), json!(step_id(step)));
        map.insert("added".into(), added(before, &sketch));
    }
    Ok(Command {
        source: None,
        replaces: Some(step),
        operation: Operation::Sketch { sketch },
        details,
    })
}

fn finish_space(step: StepId, mut sketch: Sketch3) -> Result<Command, CommandError> {
    let solved = sketch.solve();
    if solved.status == Status::Conflict {
        let named: Vec<String> = solved
            .conflicting_constraints
            .iter()
            .map(ToString::to_string)
            .chain(
                solved
                    .conflicting_dimensions
                    .iter()
                    .map(ToString::to_string),
            )
            .collect();
        return Err(CommandError::new(
            "conflict",
            format!(
                "this would make the sketch contradict itself; in conflict: {}",
                named.join(", ")
            ),
        ));
    }
    let details = json!({
        "sketch": step_id(step),
        "status": solved.status,
        "degrees_of_freedom": solved.dof,
        "points": sketch.points.len(),
        "curves": sketch.curves.len(),
    });
    Ok(Command {
        source: None,
        replaces: Some(step),
        operation: Operation::SpaceSketch { sketch },
        details,
    })
}

fn object<T: serde::de::DeserializeOwned>(
    spec: &Spec,
    args: &Value,
    name: &str,
) -> Result<T, CommandError> {
    serde_json::from_value(get(spec, args, name)?.clone())
        .map_err(|e| bad(format!("`{name}` is not understood: {e}")))
}

/// A sketch command as a change of the document.
pub(crate) fn command(
    document: &Document,
    spec: &Spec,
    args: &Value,
) -> Result<Command, CommandError> {
    if spec.name == "sketch.new" {
        let operation = new_sketch(document, spec, args)?;
        return Ok(Command {
            source: None,
            replaces: None,
            details: json!({ "status": "under", "degrees_of_freedom": 0 }),
            operation,
        });
    }
    match target(document, spec, args)? {
        Target::Plane(step, sketch) => {
            let variables = crate::variables::values(document).0;
            plane_command(step, sketch, spec, args, &variables)
        }
        Target::Space(step, sketch) => space_command(step, sketch, spec, args),
    }
}

fn plane_command(
    step: StepId,
    before: Sketch,
    spec: &Spec,
    args: &Value,
    variables: &std::collections::BTreeMap<String, f64>,
) -> Result<Command, CommandError> {
    let known = |name: &str| variables.get(name).copied();
    let mut s = before.clone();
    match spec.name {
        "sketch.line" => {
            s.draw_line(end(spec, args, "from")?, end(spec, args, "to")?, true)
                .map_err(refused)?;
        }
        "sketch.polyline" => {
            let list = points::<2>(spec, args, "points")?;
            if list.len() < 2 {
                return Err(bad("`points` needs at least two points"));
            }
            let closed = flag(args, "closed", false)?;
            let first = s.add_point(list[0]);
            let mut last = first;
            for p in &list[1..] {
                let c = s
                    .draw_line(End::Existing(last), End::New(*p), true)
                    .map_err(refused)?;
                last = s.curve(c).map_or(last, |c| c.geometry.points()[1]);
            }
            if closed && list.len() > 2 {
                s.draw_line(End::Existing(last), End::Existing(first), true)
                    .map_err(refused)?;
            }
        }
        "sketch.rectangle" => {
            let a = xy(spec, args, "corner")?;
            let b = xy(spec, args, "opposite")?;
            let radius = number_or(args, "radius", 0.0)?;
            if flag(args, "centered", false)? {
                s.draw_center_rectangle(a, b).map_err(refused)?;
            } else if radius > 0.0 {
                s.draw_rounded_rectangle(a, b, radius).map_err(refused)?;
            } else {
                s.draw_rectangle(a, b).map_err(refused)?;
            }
        }
        "sketch.circle" => {
            s.add_circle(xy(spec, args, "center")?, number(spec, args, "radius")?)
                .map_err(refused)?;
        }
        "sketch.arc" => {
            s.draw_arc_3(
                end(spec, args, "start")?,
                xy(spec, args, "through")?,
                end(spec, args, "end")?,
            )
            .map_err(refused)?;
        }
        "sketch.polygon" => {
            let sides = number(spec, args, "sides")?;
            if sides.fract() != 0.0 || !(3.0..=64.0).contains(&sides) {
                return Err(bad("`sides` must be a whole number from 3 to 64"));
            }
            s.draw_polygon(
                xy(spec, args, "center")?,
                xy(spec, args, "corner")?,
                sides as usize,
            )
            .map_err(refused)?;
        }
        "sketch.ellipse" => {
            s.draw_ellipse(
                xy(spec, args, "center")?,
                xy(spec, args, "major")?,
                number(spec, args, "minor")?,
            )
            .map_err(refused)?;
        }
        "sketch.spline" => {
            let kind = if flag(args, "through", true)? {
                SplineKind::Through
            } else {
                SplineKind::Control
            };
            s.draw_spline(
                &points::<2>(spec, args, "points")?,
                kind,
                flag(args, "closed", false)?,
            )
            .map_err(refused)?;
        }
        "sketch.point" => {
            s.draw_point(xy(spec, args, "at")?);
        }
        "sketch.text" => {
            let text = get(spec, args, "text")?
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty() && t.chars().count() <= 100)
                .ok_or_else(|| bad("`text` must be 1 to 100 characters"))?;
            let height = number_or(args, "height", 10.0)?;
            if !(0.5..=10_000.0).contains(&height) {
                return Err(bad("`height` must be from 0.5 to 10000 mm"));
            }
            let letters = crate::text::outlines(text, xy(spec, args, "at")?, height)
                .ok_or_else(|| bad("the font cannot be read"))?;
            if letters.is_empty() {
                return Err(bad("the font has none of these characters"));
            }
            for outline in letters {
                let first = s.add_point(outline[0]);
                let mut last = first;
                for p in &outline[1..] {
                    let curve = s
                        .draw_line(End::Existing(last), End::New(*p), false)
                        .map_err(refused)?;
                    last = s.curve(curve).map_or(last, |c| c.geometry.points()[1]);
                }
                s.draw_line(End::Existing(last), End::Existing(first), false)
                    .map_err(refused)?;
            }
            s.even_odd = true;
        }
        "sketch.constrain" => {
            s.add_constraint(object::<Constraint>(spec, args, "constraint")?)
                .map_err(refused)?;
        }
        "sketch.dimension" => {
            let measure: Measure = object(spec, args, "measure")?;
            match args.get("value") {
                None | Some(Value::Null) => {
                    s.add_dimension_here(measure).map_err(refused)?;
                }
                Some(v) => {
                    let value = number_of(v)
                        .or_else(|| {
                            shapeit_numbers::evaluate(v.as_str()?, &known)
                                .ok()
                                .filter(|v| v.is_finite())
                        })
                        .ok_or_else(|| bad("`value` must be a number or an expression"))?;
                    let expression = v
                        .as_str()
                        .filter(|t| shapeit_numbers::parse(t).is_err())
                        .map(|t| t.trim().to_owned());
                    s.add_dimension(measure, value, expression)
                        .map_err(refused)?;
                }
            }
        }
        "sketch.set" => {
            let dimension: DimensionId = id(spec, args, "dimension", "d1")?;
            let value = get(spec, args, "value")?;
            let text = match value {
                Value::String(t) => t.clone(),
                Value::Number(n) => n.to_string(),
                _ => return Err(bad("`value` must be a number or an expression")),
            };
            s.set_dimension_with(dimension, &text, &known)
                .map_err(refused)?;
        }
        "sketch.transform" => {
            let pair = |name: &str| match args.get(name) {
                None | Some(Value::Null) => Ok(None),
                Some(_) => xy(spec, args, name).map(Some),
            };
            let value = |name: &str, or: f64| match args.get(name) {
                None | Some(Value::Null) => Ok(or),
                Some(_) => number(spec, args, name),
            };
            s.transform_curves(
                &curves(spec, args, "curves")?,
                pair("move")?.unwrap_or([0.0, 0.0]),
                value("degrees", 0.0)?,
                value("factor", 1.0)?,
                pair("about")?,
            )
            .map_err(refused)?;
        }
        "sketch.plane" => {
            let plane = match args.get("plane").and_then(Value::as_str) {
                Some("xy") => SketchPlane::xy(),
                Some("xz") => SketchPlane::xz(),
                Some("yz") => SketchPlane::yz(),
                _ => return Err(bad("`plane` is xy, xz or yz")),
            };
            s.plane = plane;
        }
        "sketch.drag" => {
            let point: PointId = id(spec, args, "point", "p1")?;
            if s.point(point).is_none() {
                return Err(refused(SketchError::Unknown(point.to_string())));
            }
            s.drag(&[(point, xy(spec, args, "to")?)]);
        }
        "sketch.trim" => {
            s.trim(id(spec, args, "curve", "c1")?, xy(spec, args, "at")?)
                .map_err(refused)?;
        }
        "sketch.fillet" => {
            s.fillet(
                id(spec, args, "point", "p1")?,
                number(spec, args, "radius")?,
            )
            .map_err(refused)?;
        }
        "sketch.offset" => {
            s.offset(
                &curves(spec, args, "curves")?,
                number(spec, args, "distance")?,
            )
            .map_err(refused)?;
        }
        "sketch.mirror" => {
            let list = curves(spec, args, "curves")?;
            let along = match args.get("axis").and_then(Value::as_str) {
                Some("x") => Some([1.0, 0.0]),
                Some("y") => Some([0.0, 1.0]),
                _ => None,
            };
            let axis = match along {
                // The sketch's own axis, kept as a construction line.
                Some([x, y]) => {
                    let line = s.add_line([-10.0 * x, -10.0 * y], [10.0 * x, 10.0 * y]);
                    s.set_construction(line, true);
                    line
                }
                None => id(spec, args, "axis", "c1")?,
            };
            s.mirror(&list, axis).map_err(refused)?;
        }
        "sketch.pattern" => {
            let list = curves(spec, args, "curves")?;
            let count = number(spec, args, "count")?;
            if count.fract() != 0.0 || !(2.0..=500.0).contains(&count) {
                return Err(bad("`count` must be a whole number from 2 to 500"));
            }
            match (args.get("step"), args.get("center")) {
                (Some(step), _) if !step.is_null() => {
                    let step = coordinates(step).ok_or_else(|| bad("`step` must be [dx, dy]"))?;
                    let made = s
                        .linear_pattern(&list, step, count as usize)
                        .map_err(refused)?;
                    // A second way makes the row into a grid.
                    if args.get("step2").is_some_and(|v| !v.is_null()) {
                        let rows = number(spec, args, "count2")?;
                        if rows.fract() != 0.0 || rows < 2.0 || rows * count > 500.0 {
                            return Err(bad("`count2` must be a whole number from 2, 500 in all"));
                        }
                        let step2 = args
                            .get("step2")
                            .and_then(coordinates)
                            .ok_or_else(|| bad("`step2` must be [dx, dy]"))?;
                        let row: Vec<_> = list.iter().copied().chain(made).collect();
                        s.linear_pattern(&row, step2, rows as usize)
                            .map_err(refused)?;
                    }
                }
                (_, Some(center)) if !center.is_null() => {
                    let center =
                        coordinates(center).ok_or_else(|| bad("`center` must be [x, y]"))?;
                    s.circular_pattern(
                        &list,
                        center,
                        count as usize,
                        number_or(args, "degrees", 360.0)?,
                    )
                    .map_err(refused)?;
                }
                _ => {
                    return Err(bad(
                        "sketch.pattern needs `step` for a row or `center` for a circle",
                    ));
                }
            }
        }
        "sketch.construction" => {
            let on = flag(args, "on", true)?;
            for c in curves(spec, args, "curves")? {
                if s.curve(c).is_none() {
                    return Err(refused(SketchError::Unknown(c.to_string())));
                }
                s.set_construction(c, on);
            }
        }
        "sketch.delete" => {
            s.remove(&ids(spec, args, "items")?).map_err(refused)?;
        }
        other => return Err(CommandError::new("unknown_command", other)),
    }
    finish(step, &before, s)
}

fn space_point(value: &Value, s: &mut Sketch3, name: &str) -> Result<PointId, CommandError> {
    if let Some(text) = value.as_str() {
        let id: PointId = text.parse().map_err(|()| {
            bad(format!(
                "`{name}` must be [x, y, z] or a point id such as p1"
            ))
        })?;
        if !s.points.iter().any(|p| p.id == id) {
            return Err(refused(SketchError::Unknown(id.to_string())));
        }
        return Ok(id);
    }
    Ok(s.add_point(xyz(value, name)?))
}

fn space_command(
    step: StepId,
    mut s: Sketch3,
    spec: &Spec,
    args: &Value,
) -> Result<Command, CommandError> {
    match spec.name {
        "sketch.line" => {
            let a = space_point(get(spec, args, "from")?, &mut s, "from")?;
            let b = space_point(get(spec, args, "to")?, &mut s, "to")?;
            s.add_curve(Geometry3::Line { a, b }).map_err(refused)?;
        }
        "sketch.polyline" => {
            let list = points::<3>(spec, args, "points")?;
            let lines = s.add_polyline(&list).map_err(refused)?;
            if flag(args, "closed", false)? && list.len() > 2 {
                let first = lines
                    .first()
                    .and_then(|c| s.curve(*c))
                    .map(|c| c.geometry.points()[0]);
                let last = lines
                    .last()
                    .and_then(|c| s.curve(*c))
                    .map(|c| c.geometry.points()[1]);
                if let (Some(a), Some(b)) = (last, first) {
                    s.add_curve(Geometry3::Line { a, b }).map_err(refused)?;
                }
            }
        }
        "sketch.arc" => {
            let start = space_point(get(spec, args, "start")?, &mut s, "start")?;
            let through = s.add_point(xyz(get(spec, args, "through")?, "through")?);
            let end = space_point(get(spec, args, "end")?, &mut s, "end")?;
            s.add_curve(Geometry3::Arc {
                start,
                through,
                end,
            })
            .map_err(refused)?;
        }
        "sketch.spline" => {
            let ids: Vec<PointId> = points::<3>(spec, args, "points")?
                .into_iter()
                .map(|p| s.add_point(p))
                .collect();
            s.add_curve(Geometry3::Spline { points: ids })
                .map_err(refused)?;
        }
        "sketch.constrain" => {
            s.add_constraint(object::<Constraint3>(spec, args, "constraint")?)
                .map_err(refused)?;
        }
        "sketch.dimension" => {
            let measure: Measure3 = object(spec, args, "measure")?;
            s.add_dimension(measure, number(spec, args, "value")?)
                .map_err(refused)?;
        }
        "sketch.delete" => {
            let items = ids(spec, args, "items")?;
            for item in &items {
                if let Ok(c) = item.parse::<CurveId>() {
                    s.curves.retain(|x| x.id != c);
                } else if let Ok(p) = item.parse::<PointId>() {
                    s.curves.retain(|x| !x.geometry.points().contains(&p));
                    s.points.retain(|x| x.id != p);
                } else {
                    let before = s.constraints.len() + s.dimensions.len();
                    s.constraints.retain(|x| x.id.to_string() != *item);
                    s.dimensions.retain(|x| x.id.to_string() != *item);
                    if s.constraints.len() + s.dimensions.len() == before {
                        return Err(refused(SketchError::Unknown(item.clone())));
                    }
                }
            }
            let curves_left: Vec<CurveId> = s.curves.iter().map(|c| c.id).collect();
            let points_left: Vec<PointId> = s.points.iter().map(|p| p.id).collect();
            s.constraints.retain(|k| match &k.constraint {
                Constraint3::Coincident { a, b } => {
                    points_left.contains(a) && points_left.contains(b)
                }
                Constraint3::Fix { point, .. } => points_left.contains(point),
                Constraint3::AlongAxis { line, .. } => curves_left.contains(line),
                Constraint3::Parallel { a, b } | Constraint3::Perpendicular { a, b } => {
                    curves_left.contains(a) && curves_left.contains(b)
                }
            });
            s.dimensions.retain(|d| match d.measure {
                Measure3::Length { line } => curves_left.contains(&line),
                Measure3::Distance { a, b } => points_left.contains(&a) && points_left.contains(&b),
                Measure3::Angle { a, b } => curves_left.contains(&a) && curves_left.contains(&b),
            });
        }
        _ => return Err(plane_only(spec)),
    }
    finish_space(step, s)
}

const fn a(name: &'static str, kind: &'static str, unit: &'static str) -> crate::commands::Arg {
    crate::commands::Arg {
        name,
        kind,
        unit,
        default: None,
    }
}

const fn o(
    name: &'static str,
    kind: &'static str,
    unit: &'static str,
    default: &'static str,
) -> crate::commands::Arg {
    crate::commands::Arg {
        name,
        kind,
        unit,
        default: Some(default),
    }
}

const SKETCH: crate::commands::Arg = a("sketch", "sketch", "");

/// The sketch commands, listed after the others.
pub(crate) const SPECS: &[Spec] = &[
    Spec {
        name: "sketch.new",
        summary: "New sketch on plane xy, xz or yz, on a construction plane d<n> (or `space` for a sketch in space), or on the plane through `origin` with `normal`; `face` records the face it lies on.",
        args: &[
            o("plane", "text", "", "xy"),
            o("origin", "vector", "mm", "[0,0,0]"),
            o("normal", "vector", "", "none"),
            o("x_axis", "vector", "", "none"),
            o("face", "text", "", "none"),
        ],
    },
    Spec {
        name: "sketch.line",
        summary: "Line between two points ([x,y], or an existing point id); drawn nearly level or upright it is held so.",
        args: &[SKETCH, a("from", "point", "mm"), a("to", "point", "mm")],
    },
    Spec {
        name: "sketch.polyline",
        summary: "Lines joined end to end through `points`; `closed` joins the last to the first.",
        args: &[
            SKETCH,
            a("points", "points", "mm"),
            o("closed", "flag", "", "false"),
        ],
    },
    Spec {
        name: "sketch.rectangle",
        summary: "Rectangle from `corner` to `opposite`, held square; `centered` takes `corner` as its centre; `radius` rounds its corners.",
        args: &[
            SKETCH,
            a("corner", "point", "mm"),
            a("opposite", "point", "mm"),
            o("centered", "flag", "", "false"),
            o("radius", "number", "mm", "0"),
        ],
    },
    Spec {
        name: "sketch.text",
        summary: "Outlines of text standing on a line from `at`, capitals `height` tall; extrude gives raised letters, cut engraves them.",
        args: &[
            SKETCH,
            a("at", "point", "mm"),
            a("text", "text", ""),
            o("height", "number", "mm", "10"),
        ],
    },
    Spec {
        name: "sketch.circle",
        summary: "Circle by centre and radius.",
        args: &[
            SKETCH,
            a("center", "point", "mm"),
            a("radius", "number", "mm"),
        ],
    },
    Spec {
        name: "sketch.arc",
        summary: "Arc from `start` through `through` to `end`.",
        args: &[
            SKETCH,
            a("start", "point", "mm"),
            a("through", "point", "mm"),
            a("end", "point", "mm"),
        ],
    },
    Spec {
        name: "sketch.polygon",
        summary: "Regular polygon by centre, one corner and the number of sides.",
        args: &[
            SKETCH,
            a("center", "point", "mm"),
            a("corner", "point", "mm"),
            a("sides", "number", ""),
        ],
    },
    Spec {
        name: "sketch.ellipse",
        summary: "Ellipse by centre, the end of its major axis and its minor radius.",
        args: &[
            SKETCH,
            a("center", "point", "mm"),
            a("major", "point", "mm"),
            a("minor", "number", "mm"),
        ],
    },
    Spec {
        name: "sketch.spline",
        summary: "Spline through `points` (or with them as control points when `through` is false).",
        args: &[
            SKETCH,
            a("points", "points", "mm"),
            o("through", "flag", "", "true"),
            o("closed", "flag", "", "false"),
        ],
    },
    Spec {
        name: "sketch.point",
        summary: "A lone point.",
        args: &[SKETCH, a("at", "point", "mm")],
    },
    Spec {
        name: "sketch.constrain",
        summary: "Adds a constraint, e.g. {\"kind\":\"horizontal\",\"line\":\"c1\"}, {\"kind\":\"coincident\",\"a\":\"p1\",\"b\":\"p4\"}, {\"kind\":\"tangent\",\"a\":\"c1\",\"b\":\"c2\"}. Kinds: coincident, horizontal, vertical, horizontal_points, vertical_points, parallel, perpendicular, tangent, equal, symmetric, fix, concentric, midpoint, on_curve; in space: coincident, along_axis, parallel, perpendicular, fix.",
        args: &[SKETCH, a("constraint", "object", "")],
    },
    Spec {
        name: "sketch.dimension",
        summary: "Adds a driving dimension, e.g. {\"kind\":\"length\",\"line\":\"c1\"}, {\"kind\":\"distance\",\"a\":\"p1\",\"b\":\"p2\",\"along\":\"horizontal\"}, {\"kind\":\"radius\",\"curve\":\"c3\"}, {\"kind\":\"angle\",\"a\":\"c1\",\"b\":\"c2\"}; `value` (a number or an expression such as 40/2) or, left out, what it measures now.",
        args: &[
            SKETCH,
            a("measure", "object", ""),
            o("value", "number", "mm", "now"),
        ],
    },
    Spec {
        name: "sketch.set",
        summary: "Changes a dimension's value: a number or an expression (`12,5`, `40/2`).",
        args: &[SKETCH, a("dimension", "id", ""), a("value", "number", "mm")],
    },
    Spec {
        name: "sketch.transform",
        summary: "Moves curves by `move`, turns them by `degrees` and scales them by `factor` about `about` (their middle).",
        args: &[
            SKETCH,
            a("curves", "ids", ""),
            o("move", "vector", "mm", "[0,0]"),
            o("degrees", "number", "deg", "0"),
            o("factor", "number", "", "1"),
            o("about", "point", "mm", "none"),
        ],
    },
    Spec {
        name: "sketch.plane",
        summary: "Lays the sketch on plane xy, xz or yz, its curves keeping their coordinates.",
        args: &[SKETCH, a("plane", "text", "")],
    },
    Spec {
        name: "sketch.drag",
        summary: "Pulls a point toward `to`; what is held stays.",
        args: &[SKETCH, a("point", "id", ""), a("to", "point", "mm")],
    },
    Spec {
        name: "sketch.trim",
        summary: "Cuts away the piece of `curve` between its crossings nearest `at`.",
        args: &[SKETCH, a("curve", "id", ""), a("at", "point", "mm")],
    },
    Spec {
        name: "sketch.fillet",
        summary: "Rounds the corner where two lines meet at `point`.",
        args: &[SKETCH, a("point", "id", ""), a("radius", "number", "mm")],
    },
    Spec {
        name: "sketch.offset",
        summary: "Copies curves at a distance (positive: to the left of a line, outward for circles).",
        args: &[
            SKETCH,
            a("curves", "ids", ""),
            a("distance", "number", "mm"),
        ],
    },
    Spec {
        name: "sketch.mirror",
        summary: "Mirrors curves about the line `axis` (or about the `x` or `y` axis of the sketch), held symmetric.",
        args: &[SKETCH, a("curves", "ids", ""), a("axis", "id|x|y", "")],
    },
    Spec {
        name: "sketch.pattern",
        summary: "Copies curves `count` times: along `step` in a row, or around `center` over `degrees`.",
        args: &[
            SKETCH,
            a("curves", "ids", ""),
            a("count", "number", ""),
            o("step", "vector", "mm", "none"),
            o("center", "point", "mm", "none"),
            o("degrees", "number", "deg", "360"),
            o("count2", "number", "", "none"),
            o("step2", "vector", "mm", "none"),
        ],
    },
    Spec {
        name: "sketch.construction",
        summary: "Makes curves construction geometry (`on` false makes them real again).",
        args: &[SKETCH, a("curves", "ids", ""), o("on", "flag", "", "true")],
    },
    Spec {
        name: "sketch.delete",
        summary: "Removes points, curves, constraints or dimensions by id, and what depends on them.",
        args: &[SKETCH, a("items", "ids", "")],
    },
];
