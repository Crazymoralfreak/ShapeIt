//! The assembly (plan phase 13): mates and pipe routes as history steps,
//! the bill of materials, the exploded view and the clearance between
//! parts. Every body is a part; its name, material and mass group the bill.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shapeit_core::mate::{Constraint, MateKind, Pose, solve};
use shapeit_core::measure::{Element, FaceShape, Measure};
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

/// Metric sizes a fastener is chosen from, by the diameter, mm.
const SIZES: [(f64, &str); 9] = [
    (3.0, "M3"),
    (4.0, "M4"),
    (5.0, "M5"),
    (6.0, "M6"),
    (8.0, "M8"),
    (10.0, "M10"),
    (12.0, "M12"),
    (16.0, "M16"),
    (20.0, "M20"),
];

/// A screw chosen for a hole: the step that makes it and, once the step has
/// its number, the step that mates it in.
pub struct Fastener {
    pub size: &'static str,
    pub length: f64,
    pub part: Operation,
    body: StepId,
    mates: Vec<MateRef>,
}

impl Fastener {
    /// The mate step for the screw made as `screw`.
    pub fn mate(&self, screw: StepId) -> Operation {
        Operation::Mate {
            bodies: vec![screw],
            mates: self.mates.clone(),
        }
    }

    /// The body with the hole.
    pub fn body(&self) -> StepId {
        self.body
    }
}

/// A cylinder wall found: how far the point misses it, then its base, axis,
/// radius and height.
type Round = (f64, [f64; 3], [f64; 3], f64, f64);

/// The screw for the round hole of `body` whose wall holds `at`, its head on
/// the end of the hole nearer `at` (plan phase 13: fasteners that mate
/// themselves). The size is the largest that goes through; the length, when
/// not given, the depth of the hole and a diameter more.
pub fn fastener(
    bodies: &Bodies,
    body: StepId,
    at: [f64; 3],
    socket: bool,
    length: Option<f64>,
) -> Result<Fastener, CommandError> {
    let shape = bodies
        .get(&body)
        .ok_or_else(|| CommandError::new("unknown_body", "there is no such body"))?;
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let add = |a: [f64; 3], b: [f64; 3], k: f64| std::array::from_fn(|i| a[i] + b[i] * k);
    let faces = shape.mesh(0.02).faces.len();
    // The cylinder whose wall is nearest the point.
    let mut best: Option<Round> = None;
    for face in 0..faces {
        let Ok(measured) = shape.measure(Element::Face(face)) else {
            continue;
        };
        let Measure::Face {
            shape:
                FaceShape::Cylinder {
                    base,
                    axis,
                    radius,
                    height,
                },
            ..
        } = measured.measure
        else {
            continue;
        };
        let from: [f64; 3] = add(at, base, -1.0);
        let along = dot(from, axis);
        let off: [f64; 3] = add(from, axis, -along);
        let miss =
            (dot(off, off).sqrt() - radius).abs() + (-along).max(0.0) + (along - height).max(0.0);
        if miss < 0.5 && best.is_none_or(|b| miss < b.0) {
            best = Some((miss, base, axis, radius, height));
        }
    }
    let (_, base, axis, radius, height) =
        best.ok_or_else(|| bad("that is not the wall of a round hole"))?;
    let &(diameter, size) = SIZES
        .iter()
        .rfind(|(d, _)| *d <= radius * 2.0 + 0.01)
        .ok_or_else(|| bad("the hole is too small for a screw (M3 is the smallest)"))?;
    // The end of the hole the person pointed at, and the way out of it.
    let along = dot(add(at, base, -1.0), axis);
    let (end, out) = if along > height / 2.0 {
        (add(base, axis, height), axis)
    } else {
        (base, axis.map(|v| -v))
    };
    let length = match length {
        Some(l) if l.is_finite() && (2.0..=500.0).contains(&l) => l,
        Some(_) => return Err(bad("the length goes from 2 to 500 mm")),
        None => (((height + diameter) / 5.0).ceil() * 5.0).clamp(5.0, 500.0),
    };
    // Any direction across the axis.
    let other = if out[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let across: [f64; 3] = add(other, out, -dot(other, out));
    let across = across.map(|v| v / dot(across, across).sqrt());
    // The screw is made standing on the point, its shank down -z, and the
    // mates bring it to the hole.
    let start: [f64; 3] = add(end, out, 1.0);
    let part = Operation::Part {
        part: if socket { "bolt_socket" } else { "bolt_hex" }.to_owned(),
        params: BTreeMap::from([
            ("size".to_owned(), Value::from(size)),
            ("length".to_owned(), Value::from(length)),
        ]),
        at: start,
    };
    let mates = vec![
        MateRef {
            kind: MateKind::Concentric,
            at: add(start, [diameter / 2.0, 0.0, -length / 2.0], 1.0),
            to: body,
            to_at: add(add(end, out, -height / 2.0), across, radius),
            value: 0.0,
            flip: false,
        },
        MateRef {
            kind: MateKind::Coincident,
            at: add(start, [diameter * 0.65, 0.0, 0.0], 1.0),
            to: body,
            to_at: add(end, across, radius + diameter * 0.15),
            value: 0.0,
            flip: false,
        },
    ];
    Ok(Fastener {
        size,
        length,
        part,
        body,
        mates,
    })
}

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

/// How a mate step moves its bodies.
pub(crate) fn pose(ids: &[StepId], mates: &[MateRef], before: &Bodies) -> Result<Pose, CoreError> {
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
    solve(&constraints)
}

/// Moves the bodies of a mate step.
pub(crate) fn apply_mate(
    ids: &[StepId],
    mates: &[MateRef],
    before: &Bodies,
    after: &mut Bodies,
) -> Result<(), CoreError> {
    let pose = pose(ids, mates, before)?;
    for id in ids {
        let body = before.get(id).ok_or_else(|| {
            CoreError::new(
                ErrorKind::MissingBody,
                format!("body {} does not exist at this step", body_id(*id)),
            )
        })?;
        after.insert(*id, body.posed(&pose)?);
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
    // "Pistons 1 and 6" lists which ones they are: that number is no copy's.
    let lists_numbers = base.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        !word.is_empty() && word.chars().all(|c| c.is_ascii_digit())
    });
    if base.is_empty()
        || lists_numbers
        || base.len() == trimmed.len()
        || trimmed.len() == name.len()
    {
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
    gaps_within(&[a, b], f64::INFINITY)
        .first()
        .map_or(f64::INFINITY, |&(_, _, apart)| apart)
}

/// The pairs of `bodies` no farther apart than `limit`, as indices into the
/// slice with the gap. Each body is meshed once, and a search gives up as
/// soon as it cannot beat what is already known.
#[must_use]
pub fn gaps_within(bodies: &[&Body], limit: f64) -> Vec<(usize, usize, f64)> {
    let soups: Vec<_> = bodies
        .iter()
        .map(|body| {
            let m = body.mesh(0.05);
            shapeit_mesh::Soup {
                points: m.positions.iter().map(|p| p.map(f64::from)).collect(),
                triangles: m.indices.as_chunks::<3>().0.to_vec(),
            }
        })
        .collect();
    let boxes: Vec<_> = soups
        .iter()
        .map(|s| shapeit_mesh::bounds(&s.points))
        .collect();
    let near: Vec<_> = soups
        .iter()
        .map(shapeit_mesh::deviation::Distances::new)
        .collect();
    // A mesh repeats a corner for every triangle round it; once is enough.
    let corners: Vec<Vec<[f64; 3]>> = soups
        .iter()
        .map(|s| {
            let mut points = s.points.clone();
            points.sort_by(|a, b| {
                a[0].total_cmp(&b[0])
                    .then(a[1].total_cmp(&b[1]))
                    .then(a[2].total_cmp(&b[2]))
            });
            points.dedup();
            points
        })
        .collect();
    let mut found = Vec::new();
    for i in 0..soups.len() {
        for j in i + 1..soups.len() {
            let (Some(one), Some(two)) = (boxes[i], boxes[j]) else {
                continue;
            };
            if (0..3).any(|k| one.0[k] - two.1[k] > limit || two.0[k] - one.1[k] > limit) {
                continue;
            }
            let mut best = f64::INFINITY;
            for (from, to, (lo, hi)) in [(i, j, two), (j, i, one)] {
                for p in &corners[from] {
                    let reach = best.min(limit);
                    if reach <= 1e-6 {
                        break;
                    }
                    if (0..3).any(|k| lo[k] - p[k] > reach || p[k] - hi[k] > reach) {
                        continue;
                    }
                    if let Some((d, _)) = near[to].closest_within(*p, reach) {
                        best = best.min(d);
                    }
                }
            }
            if best.is_finite() {
                found.push((i, j, if best < 1e-6 { 0.0 } else { best }));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_a_number_that_marks_a_copy_is_cut_off_a_name() {
        for (name, base) in [
            ("Screw 2", "Screw"),
            ("Screw (3)", "Screw"),
            ("M6 screw 2", "M6 screw"),
            ("M6", "M6"),
            ("Pistons 1 and 6", "Pistons 1 and 6"),
            ("Шатуны 3 и 4", "Шатуны 3 и 4"),
            ("Gears 1, 2", "Gears 1, 2"),
        ] {
            assert_eq!(family(name), base);
        }
    }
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
        assert!(
            model.states().iter().all(|s| s.error.is_none()),
            "{:?}",
            model.errors()
        );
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
    fn only_the_pairs_within_the_limit_are_reported() {
        let (mut d, a, b) = two_boxes();
        let c = run(
            &mut d,
            "model.box",
            json!({"size": [10, 10, 10], "at": [40.5, 0, 0]}),
        );
        let bodies = built(&d);
        let list = [&bodies[&a], &bodies[&b], &bodies[&c]];
        let near = gaps_within(&list, 1.0);
        assert_eq!(near.len(), 1, "{near:?}");
        assert_eq!((near[0].0, near[0].1), (0, 2));
        assert!((near[0].2 - 0.5).abs() < 0.01, "{near:?}");
        assert_eq!(gaps_within(&list, f64::INFINITY).len(), 3);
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

    #[test]
    fn a_screw_picks_its_size_and_sits_in_the_hole() {
        let mut d = Document::default();
        let plate = run(&mut d, "model.box", json!({"size": [40, 40, 10]}));
        d.push(Operation::Hole {
            body: plate,
            at: [20.0, 20.0, 10.0],
            hole: shapeit_core::Hole {
                diameter: 6.6,
                depth: None,
                flat: false,
                head: None,
            },
        });
        let bodies = built(&d);
        let screw = fastener(&bodies, plate, [23.3, 20.0, 9.0], true, None).unwrap();
        assert_eq!((screw.size, screw.length), ("M6", 20.0));
        let id = d.push(screw.part.clone());
        d.push(screw.mate(id));
        let bodies = built(&d);
        let (min, max) = bodies[&id].bounding_box();
        // Head on the top face, shank down through the plate, on the axis.
        assert!((max[2] - 16.0).abs() < 0.2, "{max:?}");
        assert!((min[2] + 10.0).abs() < 0.2, "{min:?}");
        assert!(
            ((min[0] + max[0]) / 2.0 - 20.0).abs() < 0.2,
            "{min:?} {max:?}"
        );
        assert!(fastener(&bodies, plate, [0.0, 0.0, 5.0], true, None).is_err());
    }
}
