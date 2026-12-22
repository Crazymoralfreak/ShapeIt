//! The assembly (plan phase 13): mates and pipe routes as history steps,
//! the bill of materials, the exploded view and the clearance between
//! parts. Every body is a part; its name, material and mass group the bill.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shapeit_core::mate::{Constraint, MateKind, solve};
use shapeit_core::{Body, CoreError, ErrorKind};

use crate::commands::{CommandError, Spec, arg, body_id, parse_id};
use crate::model::{Document, Operation, StepId};
use crate::regen::Bodies;

/// One constraint of a mate step: a face of the first moved body against a
/// face of a body that stays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MateRef {
    pub kind: MateKind,
    pub at: [f64; 3],
    pub to: StepId,
    pub to_at: [f64; 3],
    #[serde(default, skip_serializing_if = "is_zero")]
    pub value: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

pub static SPECS: &[Spec] = &[
    Spec {
        name: "assembly.mate",
        summary: "Mates: {kind,at,to,to_at}.",
        args: &[arg("bodies", "bodies", ""), arg("mates", "mates", "")],
    },
    Spec {
        name: "assembly.route",
        summary: "Pipe, cable.",
        args: &[
            arg("points", "points3", "mm"),
            arg("diameter", "number", "mm"),
            crate::commands::optional("wall", "number", "mm", "0"),
            crate::commands::optional("bend", "number", "mm", "0"),
        ],
    },
];

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::new("bad_argument", message)
}

fn point(value: &Value, name: &str) -> Result<[f64; 3], CommandError> {
    let items = value.as_array().filter(|a| a.len() == 3);
    let mut out = [0.0; 3];
    if let Some(items) = items {
        for (o, v) in out.iter_mut().zip(items) {
            *o = v
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| bad(format!("`{name}` must be three numbers")))?;
        }
        return Ok(out);
    }
    Err(bad(format!("`{name}` must be three numbers")))
}

fn number(value: Option<&Value>, name: &str) -> Result<f64, CommandError> {
    match value {
        None | Some(Value::Null) => Ok(0.0),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad(format!("`{name}` must be a number"))),
    }
}

fn part(document: &Document, value: Option<&Value>, name: &str) -> Result<StepId, CommandError> {
    let id = value
        .and_then(Value::as_str)
        .and_then(parse_id)
        .filter(|(_, face)| face.is_none())
        .map(|(id, _)| id)
        .ok_or_else(|| bad(format!("`{name}` must be a body id like b1")))?;
    if document.step(id).is_none() {
        return Err(CommandError::new(
            "unknown_item",
            format!("{} is not in the document", body_id(id)),
        ));
    }
    Ok(id)
}

pub(crate) fn operation(
    document: &Document,
    name: &str,
    args: &Value,
) -> Result<Operation, CommandError> {
    let need = |field: &str| {
        args.get(field)
            .filter(|v| !v.is_null())
            .ok_or_else(|| CommandError::new("missing_argument", format!("{name} needs `{field}`")))
    };
    if name == "assembly.route" {
        let points = need("points")?
            .as_array()
            .ok_or_else(|| bad("`points` is a list of points"))?
            .iter()
            .map(|p| point(p, "points"))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Operation::Route {
            points,
            diameter: number(Some(need("diameter")?), "diameter")?,
            wall: number(args.get("wall"), "wall")?,
            bend: number(args.get("bend"), "bend")?,
        });
    }
    let bodies = need("bodies")?
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("`bodies` is a list of body ids"))?
        .iter()
        .map(|v| part(document, Some(v), "bodies"))
        .collect::<Result<Vec<_>, _>>()?;
    let mates = need("mates")?
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 12)
        .ok_or_else(|| bad("`mates` is a list of 1 to 12 mates"))?
        .iter()
        .map(|m| {
            let kind = m
                .get("kind")
                .and_then(Value::as_str)
                .and_then(MateKind::parse)
                .ok_or_else(|| bad("a mate needs a `kind`"))?;
            let to = part(document, m.get("to"), "to")?;
            if bodies.contains(&to) {
                return Err(bad("a part cannot be mated to itself"));
            }
            let at = |field: &str| point(m.get(field).unwrap_or(&Value::Null), field);
            Ok(MateRef {
                kind,
                at: at("at")?,
                to,
                to_at: at("to_at")?,
                value: number(m.get("value"), "value")?,
                flip: m.get("flip").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Operation::Mate { bodies, mates })
}

/// Moves the bodies of a mate step.
pub(crate) fn apply_mate(
    ids: &[StepId],
    mates: &[MateRef],
    before: &Bodies,
    after: &mut Bodies,
) -> Result<(), CoreError> {
    let body = |id: StepId| {
        before.get(&id).ok_or_else(|| {
            CoreError::new(
                ErrorKind::MissingBody,
                format!("body {} does not exist at this step", body_id(id)),
            )
        })
    };
    let first =
        body(*ids.first().ok_or_else(|| {
            CoreError::new(ErrorKind::InvalidInput, "a mate needs a body to move")
        })?)?;
    let constraints = mates
        .iter()
        .map(|m| {
            Ok(Constraint {
                kind: m.kind,
                moving: first.feature_at(m.at)?,
                fixed: body(m.to)?.feature_at(m.to_at)?,
                value: m.value,
                flip: m.flip,
            })
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    let pose = solve(&constraints)?;
    for id in ids {
        after.insert(*id, body(*id)?.posed(&pose)?);
    }
    Ok(())
}

/// One line of the bill of materials.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BomLine {
    /// The position number on a drawing, from 1.
    pub position: usize,
    pub name: String,
    pub material: String,
    /// Of one part, grams.
    pub mass_g: f64,
    pub count: usize,
    pub bodies: Vec<StepId>,
}

/// The name a part goes by: its own, without a trailing number, so that
/// "Screw 2" and "Screw 3" are one line.
fn family(name: &str) -> &str {
    // Only a number set apart counts: "M6" and "b1" stay whole.
    let trimmed = name
        .trim_end_matches(')')
        .trim_end_matches(|c: char| c.is_ascii_digit());
    let base = trimmed.trim_end_matches([' ', '_', '#', '(']);
    if base.is_empty() || base.len() == trimmed.len() || trimmed.len() == name.len() {
        name
    } else {
        base
    }
}

/// Bodies grouped by name, material and mass (to 0.1 g).
pub fn bill(document: &Document, bodies: &Bodies) -> Vec<BomLine> {
    let mut lines: Vec<BomLine> = Vec::new();
    for (id, body) in bodies {
        let look = document.looks.get(id);
        let name = look
            .map(|l| l.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| body_id(*id));
        let material = look.map_or("", |l| l.material.as_str());
        let mass_g = document
            .material_of(*id)
            .mass(body.mass_properties(0.05).volume);
        let same = lines.iter_mut().find(|l| {
            l.name == family(&name) && l.material == material && (l.mass_g - mass_g).abs() < 0.1
        });
        match same {
            Some(line) => {
                line.count += 1;
                line.bodies.push(*id);
            }
            None => lines.push(BomLine {
                position: lines.len() + 1,
                name: family(&name).to_owned(),
                material: material.to_owned(),
                mass_g,
                count: 1,
                bodies: vec![*id],
            }),
        }
    }
    lines
}

fn centre(body: &Body) -> [f64; 3] {
    let (min, max) = body.bounding_box();
    std::array::from_fn(|i| (min[i] + max[i]) / 2.0)
}

/// Where each part goes in an exploded view: away from the middle of the
/// assembly along the axis it already stands off on, `factor` times that
/// distance further.
pub fn explode(bodies: &Bodies, factor: f64) -> BTreeMap<StepId, [f64; 3]> {
    let centres: Vec<(StepId, [f64; 3])> = bodies.iter().map(|(id, b)| (*id, centre(b))).collect();
    let n = centres.len().max(1) as f64;
    let middle: [f64; 3] =
        std::array::from_fn(|i| centres.iter().map(|(_, c)| c[i]).sum::<f64>() / n);
    centres
        .iter()
        .map(|(id, c)| {
            let out: [f64; 3] = std::array::from_fn(|i| c[i] - middle[i]);
            let axis = (0..3).fold(2, |best, i| {
                if out[i].abs() > out[best].abs() + 1e-9 {
                    i
                } else {
                    best
                }
            });
            let mut offset = [0.0; 3];
            offset[axis] = out[axis] * factor.max(0.0);
            (*id, offset)
        })
        .collect()
}

/// The smallest gap between two parts, mm, from their meshes; 0 where they
/// touch or overlap.
pub fn gap(a: &Body, b: &Body) -> f64 {
    let (one, two) = (a.mesh(0.05), b.mesh(0.05));
    let soup = |m: &shapeit_core::Mesh| shapeit_mesh::Soup {
        points: m.positions.iter().map(|p| p.map(f64::from)).collect(),
        triangles: m.indices.as_chunks::<3>().0.to_vec(),
    };
    let (one, two) = (soup(&one), soup(&two));
    let mut best = f64::INFINITY;
    for (from, to) in [(&one, &two), (&two, &one)] {
        let near = shapeit_mesh::deviation::Distances::new(to);
        for p in &from.points {
            if let Some((d, _)) = near.closest(*p) {
                best = best.min(d);
            }
        }
    }
    if best < 1e-6 { 0.0 } else { best }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::regen::Model;
    use serde_json::json;

    fn run(document: &mut Document, name: &str, args: Value) -> StepId {
        let command = crate::commands::command(document, name, &args).unwrap();
        document.push(command.operation)
    }

    fn two_boxes() -> (Document, StepId, StepId) {
        let mut d = Document::default();
        let a = run(&mut d, "model.box", json!({"size": [40, 40, 10]}));
        let b = run(
            &mut d,
            "model.box",
            json!({"size": [10, 10, 10], "at": [70, 0, 0]}),
        );
        (d, a, b)
    }

    fn built(document: &Document) -> Bodies {
        let mut model = Model::new();
        model.rebuild_all(document);
        assert!(model.states().iter().all(|s| s.error.is_none()));
        model.bodies()
    }

    #[test]
    fn a_mate_step_follows_the_part_it_is_mated_to() {
        let (mut d, a, b) = two_boxes();
        run(
            &mut d,
            "assembly.mate",
            json!({"bodies": [body_id(b)], "mates": [
                {"kind": "coincident", "at": [75, 5, 0], "to": body_id(a), "to_at": [20, 20, 10]}
            ]}),
        );
        let bodies = built(&d);
        assert!((centre(&bodies[&b])[2] - 15.0).abs() < 0.2);
        let apart = gap(&bodies[&a], &bodies[&b]);
        // Face to face in height only: still 30 apart sideways.
        assert!((apart - 30.0).abs() < 0.2, "{apart}");
        assert!(
            crate::commands::command(
                &d,
                "assembly.mate",
                &json!({"bodies": [body_id(a)], "mates": [
                    {"kind": "coincident", "at": [0, 0, 0], "to": body_id(a), "to_at": [0, 0, 0]}
                ]}),
            )
            .is_err()
        );
    }

    #[test]
    fn the_bill_groups_equal_parts_and_the_explosion_moves_them_apart() {
        let (mut d, a, b) = two_boxes();
        let c = run(
            &mut d,
            "model.box",
            json!({"size": [10, 10, 10], "at": [-40, 0, 0]}),
        );
        for (id, name) in [(a, "Base"), (b, "Block 1"), (c, "Block 2")] {
            d.looks.entry(id).or_default().name = name.to_owned();
        }
        let bodies = built(&d);
        let lines = bill(&d, &bodies);
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[1].name.as_str(), lines[1].count), ("Block", 2));
        assert!(lines[1].mass_g > 0.5);
        let offsets = explode(&bodies, 1.0);
        assert!(offsets[&b][0] > 0.0 && offsets[&c][0] < 0.0);
        assert!((gap(&bodies[&a], &bodies[&b]) - 30.0).abs() < 0.2);
    }

    #[test]
    fn a_route_is_a_step_that_makes_a_pipe() {
        let mut d = Document::default();
        let pipe = run(
            &mut d,
            "assembly.route",
            json!({"points": [[0,0,0],[80,0,0],[80,50,0]], "diameter": 10, "wall": 1, "bend": 15}),
        );
        assert!(built(&d).contains_key(&pipe));
    }
}
