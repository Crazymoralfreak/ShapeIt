//! Requirements of the model (plan phase 5): checks the model must pass,
//! such as "fits the printer bed" or "volume ≤ 50 cm³". They live in the
//! document, are checked after every rebuild, and their limits may be
//! expressions of variables.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shapeit_core::{Boolean, Cancel, isolate};

use crate::commands::{CommandError, Spec, arg, optional};
use crate::model::{Document, StepId};
use crate::regen::Bodies;

/// A direction of the model's axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
}

/// What a requirement checks. Limits are expressions: numbers, or
/// variables (`2*wall`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Rule {
    /// Volume of one body, or of all, at most `limit` cm³.
    VolumeMax {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<StepId>,
        limit: String,
    },
    /// Volume at least `limit` cm³.
    VolumeMin {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<StepId>,
        limit: String,
    },
    /// Extent along `axis` at most `limit` mm.
    SizeMax {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<StepId>,
        axis: Axis,
        limit: String,
    },
    /// Everything fits in a box of `x` × `y` × `z` mm (a printer bed); X
    /// and Y may be swapped.
    FitsBed { x: String, y: String, z: String },
    /// At most `limit` bodies.
    BodiesMax { limit: String },
    /// No two bodies overlap.
    NoCollision,
    /// No two parts closer than this, mm.
    ClearanceMin { limit: String },
    /// The print of all parts costs at most `limit`, at `price` per
    /// kilogram of filament.
    PrintCostMax { limit: String, price: String },
    /// The print takes at most `limit` minutes, by the default profile.
    PrintTimeMax { limit: String },
    /// The parts use at most `limit` extruders.
    ColoursMax { limit: String },
    /// A result of the calculation of part step `step` (its name, such as
    /// `tension_safety`) is at least `limit`: a safety factor kept above 1.
    Calculation {
        step: StepId,
        result: String,
        limit: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Requirement {
    /// Unique in the document; never reused.
    pub id: u32,
    #[serde(flatten)]
    pub rule: Rule,
    /// What it is for; optional.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// The unit a measured value is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Mm,
    Cm3,
    Count,
    /// Of the room there is.
    Percent,
    /// A plain number: a safety factor, a result of a calculation.
    Factor,
    /// Money, in whatever the price per kilogram was given in.
    Money,
    Minutes,
}

/// How a requirement stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Pass {
        actual: f64,
        limit: f64,
        unit: Unit,
    },
    Fail {
        actual: f64,
        limit: f64,
        unit: Unit,
    },
    /// Bodies that overlap, by pairs.
    Collides(Vec<(StepId, StepId)>),
    NoCollision,
    /// Could not be checked, and why (a limit without a value, no bodies).
    Unknown(String),
}

impl Status {
    pub fn passed(&self) -> bool {
        matches!(self, Status::Pass { .. } | Status::NoCollision)
    }
}

/// Overlap smaller than this, in mm³, is touching, not a collision.
const TOUCH: f64 = 1e-3;

/// Checks every requirement against the built bodies.
pub fn check(document: &Document, bodies: &Bodies) -> Vec<(u32, Status)> {
    let (known, wrong) = crate::variables::values(document);
    let value = |text: &str| -> Result<f64, String> {
        shapeit_numbers::evaluate(text, &|n| known.get(n).copied()).map_err(|e| match &e {
            shapeit_numbers::ExpressionError::Unknown(n) => match wrong.get(n) {
                Some(inner) => format!("variable {n} has no value: {inner}"),
                None => format!("there is no variable {n}"),
            },
            other => other.to_string(),
        })
    };
    let mut volumes = BTreeMap::new();
    let mut volume = |id: StepId, body: &shapeit_core::Body| -> f64 {
        *volumes
            .entry(id)
            .or_insert_with(|| body.mass_properties(0.01).volume)
    };
    document
        .requirements
        .iter()
        .map(|r| {
            let picked: Vec<(StepId, &shapeit_core::Body)> = match rule_body(&r.rule) {
                Some(id) => bodies.get(&id).map(|b| (id, b)).into_iter().collect(),
                None => bodies.iter().map(|(id, b)| (*id, b)).collect(),
            };
            let measured = |limit: &str, actual: f64, unit: Unit, at_most: bool| match value(limit)
            {
                Ok(limit) => {
                    let ok = if at_most {
                        actual <= limit + 1e-9
                    } else {
                        actual >= limit - 1e-9
                    };
                    if ok {
                        Status::Pass {
                            actual,
                            limit,
                            unit,
                        }
                    } else {
                        Status::Fail {
                            actual,
                            limit,
                            unit,
                        }
                    }
                }
                Err(why) => Status::Unknown(why),
            };
            let status = match &r.rule {
                Rule::VolumeMax { body, limit } | Rule::VolumeMin { body, limit } => {
                    if picked.is_empty() {
                        Status::Unknown(missing(*body))
                    } else {
                        let mm3: f64 = picked.iter().map(|(id, b)| volume(*id, b)).sum();
                        let at_most = matches!(r.rule, Rule::VolumeMax { .. });
                        measured(limit, mm3 / 1000.0, Unit::Cm3, at_most)
                    }
                }
                Rule::SizeMax { body, axis, limit } => match extent(&picked) {
                    Some(size) => measured(limit, size[axis.index()], Unit::Mm, true),
                    None => Status::Unknown(missing(*body)),
                },
                Rule::FitsBed { x, y, z } => {
                    match (extent(&picked), value(x), value(y), value(z)) {
                        (None, ..) => Status::Unknown(missing(None)),
                        (_, Err(w), ..) | (_, _, Err(w), _) | (_, _, _, Err(w)) => {
                            Status::Unknown(w)
                        }
                        (Some(size), Ok(x), Ok(y), Ok(z)) => {
                            let fits = |a: f64, b: f64| {
                                size[0] <= a + 1e-9 && size[1] <= b + 1e-9 && size[2] <= z + 1e-9
                            };
                            // The worst ratio of size to room, in the better turn.
                            let ratio = |a: f64, b: f64| {
                                [size[0] / a, size[1] / b, size[2] / z]
                                    .into_iter()
                                    .fold(0.0_f64, f64::max)
                            };
                            let worst = ratio(x, y).min(ratio(y, x));
                            let largest = size.iter().copied().fold(0.0_f64, f64::max);
                            if fits(x, y) || fits(y, x) {
                                Status::Pass {
                                    actual: largest,
                                    limit: x.max(y).max(z),
                                    unit: Unit::Mm,
                                }
                            } else {
                                Status::Fail {
                                    actual: worst * 100.0,
                                    limit: 100.0,
                                    unit: Unit::Percent,
                                }
                            }
                        }
                    }
                }
                Rule::BodiesMax { limit } => {
                    #[allow(clippy::cast_precision_loss)]
                    let count = bodies.len() as f64;
                    measured(limit, count, Unit::Count, true)
                }
                Rule::NoCollision => collisions(bodies),
                Rule::ClearanceMin { limit } => match clearance(bodies) {
                    Some(apart) => measured(limit, apart, Unit::Mm, false),
                    None => Status::Unknown("fewer than two parts".to_owned()),
                },
                Rule::PrintCostMax { limit, price } => match value(price) {
                    Ok(price) => match printing(document, bodies, price) {
                        Ok(e) => measured(limit, e.cost, Unit::Money, true),
                        Err(why) => Status::Unknown(why),
                    },
                    Err(why) => Status::Unknown(why),
                },
                Rule::PrintTimeMax { limit } => match printing(document, bodies, 0.0) {
                    Ok(e) => measured(limit, e.time / 60.0, Unit::Minutes, true),
                    Err(why) => Status::Unknown(why),
                },
                Rule::ColoursMax { limit } => {
                    let used: std::collections::BTreeSet<u8> = printed(document, bodies)
                        .map(|(id, _)| document.looks.get(&id).map_or(0, |l| l.extruder).max(1))
                        .collect();
                    #[allow(clippy::cast_precision_loss)]
                    let count = used.len() as f64;
                    measured(limit, count, Unit::Count, true)
                }
                Rule::Calculation {
                    step,
                    result,
                    limit,
                } => match calculated(document, *step, result) {
                    Ok(actual) => measured(limit, actual, Unit::Factor, false),
                    Err(why) => Status::Unknown(why),
                },
            };
            (r.id, status)
        })
        .collect()
}

/// The bodies that are printed: shown, and parts rather than modifiers.
fn printed<'a>(
    document: &'a Document,
    bodies: &'a Bodies,
) -> impl Iterator<Item = (StepId, &'a shapeit_core::Body)> {
    bodies
        .iter()
        .filter(|(id, _)| {
            !document
                .looks
                .get(id)
                .is_some_and(|l| l.hidden || !l.print.is_part())
        })
        .map(|(id, b)| (*id, b))
}

/// The estimate of printing all parts with the default profile in PLA.
fn printing(
    document: &Document,
    bodies: &Bodies,
    price: f64,
) -> Result<shapeit_analysis::Estimate, String> {
    let (mut volume, mut area, mut lo, mut hi) = (0.0, 0.0, f64::MAX, f64::MIN);
    for (_, body) in printed(document, bodies) {
        let m = body.mass_properties(0.05);
        volume += m.volume;
        area += m.area;
        lo = lo.min(m.min[2]);
        hi = hi.max(m.max[2]);
    }
    if volume <= 0.0 {
        return Err(missing(None));
    }
    let material = shapeit_analysis::Material {
        density: 1.24,
        price,
    };
    shapeit_analysis::estimate(
        volume,
        area,
        (hi - lo).max(0.1),
        &shapeit_analysis::Profile::default(),
        material,
    )
    .map_err(|_| "the print cannot be estimated".to_owned())
}

/// Result `result` of the calculation of part step `step`.
pub fn calculated(document: &Document, step: StepId, result: &str) -> Result<f64, String> {
    let Some(crate::model::Operation::Part { part, params, .. }) =
        document.step(step).map(|s| &s.operation)
    else {
        return Err(format!("step s{} is not a part", step.0));
    };
    let generator = shapeit_library::generator(part)
        .ok_or_else(|| format!("there is no part {part} in this version"))?;
    let outcomes = generator
        .calculate(params)
        .ok_or_else(|| format!("{part} has no calculation"))?
        .map_err(|e| e.detail)?;
    outcomes
        .iter()
        .find(|o| o.name == result)
        .map(|o| o.value)
        .ok_or_else(|| format!("the calculation of {part} has no result {result} with these loads"))
}

fn rule_body(rule: &Rule) -> Option<StepId> {
    match rule {
        Rule::VolumeMax { body, .. }
        | Rule::VolumeMin { body, .. }
        | Rule::SizeMax { body, .. } => *body,
        _ => None,
    }
}

fn missing(body: Option<StepId>) -> String {
    match body {
        Some(b) => format!("there is no body b{} now", b.0),
        None => "there are no bodies".to_owned(),
    }
}

/// The size of the box around the bodies.
fn extent(bodies: &[(StepId, &shapeit_core::Body)]) -> Option<[f64; 3]> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for (_, b) in bodies {
        let (a, z) = b.bounding_box();
        for i in 0..3 {
            lo[i] = lo[i].min(a[i]);
            hi[i] = hi[i].max(z[i]);
        }
    }
    (!bodies.is_empty()).then(|| [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])
}

/// The smallest gap between any two bodies, mm.
fn clearance(bodies: &Bodies) -> Option<f64> {
    let list: Vec<&shapeit_core::Body> = bodies.values().collect();
    let mut best: Option<f64> = None;
    for (i, a) in list.iter().enumerate() {
        for b in &list[i + 1..] {
            let ((lo1, hi1), (lo2, hi2)) = (a.bounding_box(), b.bounding_box());
            // Boxes further apart than what is found cannot matter.
            let boxes = (0..3)
                .map(|k| (lo1[k] - hi2[k]).max(lo2[k] - hi1[k]).max(0.0).powi(2))
                .sum::<f64>()
                .sqrt();
            if best.is_none_or(|best| boxes < best) {
                let apart = crate::assembly::gap(a, b);
                best = Some(best.map_or(apart, |best| best.min(apart)));
            }
        }
    }
    best
}

fn collisions(bodies: &Bodies) -> Status {
    let list: Vec<(StepId, shapeit_core::Body)> =
        bodies.iter().map(|(id, b)| (*id, b.clone())).collect();
    let mut pairs = Vec::new();
    for (i, (a, ba)) in list.iter().enumerate() {
        for (b, bb) in &list[i + 1..] {
            let (amin, amax) = ba.bounding_box();
            let (bmin, bmax) = bb.bounding_box();
            if (0..3).any(|k| amax[k] <= bmin[k] || bmax[k] <= amin[k]) {
                continue;
            }
            let (one, two) = (ba.clone(), bb.clone());
            let overlap = isolate::run(Duration::from_secs(10), &Cancel::new(), move || {
                one.boolean(Boolean::Intersection, &two)
            });
            match overlap {
                Ok(common) if common.mass_properties(0.01).volume > TOUCH => {
                    pairs.push((*a, *b));
                }
                Ok(_) => {}
                // Kernels often refuse touching bodies: nothing in common.
                Err(_) => {}
            }
        }
    }
    if pairs.is_empty() {
        Status::NoCollision
    } else {
        Status::Collides(pairs)
    }
}

/// Why a requirement change was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum RequirementError {
    NotFound(u32),
    /// The limit's text and why it has no value.
    BadLimit(String, String),
}

impl std::fmt::Display for RequirementError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequirementError::NotFound(id) => write!(f, "there is no requirement {id}"),
            RequirementError::BadLimit(limit, why) => write!(f, "{limit}: {why}"),
        }
    }
}

impl Document {
    /// Adds a requirement and returns its id.
    pub fn add_requirement(&mut self, rule: Rule, note: &str) -> Result<u32, RequirementError> {
        check_limits(self, &rule)?;
        let id = self.requirements.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.requirements.push(Requirement {
            id,
            rule,
            note: note.to_owned(),
        });
        Ok(id)
    }

    /// Puts `rule` in place of requirement `id`'s.
    pub fn set_requirement(&mut self, id: u32, rule: Rule) -> Result<(), RequirementError> {
        check_limits(self, &rule)?;
        let r = self
            .requirements
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or(RequirementError::NotFound(id))?;
        r.rule = rule;
        Ok(())
    }

    pub fn delete_requirement(&mut self, id: u32) -> Result<(), RequirementError> {
        let before = self.requirements.len();
        self.requirements.retain(|r| r.id != id);
        if self.requirements.len() == before {
            return Err(RequirementError::NotFound(id));
        }
        Ok(())
    }
}

/// A limit must have a value now.
fn check_limits(document: &Document, rule: &Rule) -> Result<(), RequirementError> {
    let limits: Vec<&String> = match rule {
        Rule::VolumeMax { limit, .. }
        | Rule::VolumeMin { limit, .. }
        | Rule::SizeMax { limit, .. }
        | Rule::BodiesMax { limit }
        | Rule::ClearanceMin { limit }
        | Rule::ColoursMax { limit }
        | Rule::PrintTimeMax { limit }
        | Rule::Calculation { limit, .. } => vec![limit],
        Rule::PrintCostMax { limit, price } => vec![limit, price],
        Rule::FitsBed { x, y, z } => vec![x, y, z],
        Rule::NoCollision => Vec::new(),
    };
    let (known, _) = crate::variables::values(document);
    for limit in limits {
        match shapeit_numbers::evaluate(limit, &|n| known.get(n).copied()) {
            Ok(v) if v.is_finite() && v > 0.0 => {}
            Ok(v) => {
                return Err(RequirementError::BadLimit(
                    limit.clone(),
                    format!("{v} is not a positive size"),
                ));
            }
            Err(e) => return Err(RequirementError::BadLimit(limit.clone(), e.to_string())),
        }
    }
    Ok(())
}

/// Commands that change the requirements rather than add a step.
pub const SPECS: &[Spec] = &[
    Spec {
        name: "req.add",
        summary: "Adds a requirement checked after every change. `rule`: {\"kind\": \"volume_max\"|\"volume_min\", \"limit\": cm³, \"body\"?}, {\"kind\": \"size_max\", \"axis\": \"x\"|\"y\"|\"z\", \"limit\": mm, \"body\"?}, {\"kind\": \"fits_bed\", \"x\", \"y\", \"z\"} mm, {\"kind\": \"bodies_max\", \"limit\"}, {\"kind\": \"print_cost_max\", \"limit\", \"price\": per kg}, {\"kind\": \"print_time_max\", \"limit\": minutes}, {\"kind\": \"colours_max\", \"limit\": extruders}, {\"kind\": \"no_collision\"}, {\"kind\": \"clearance_min\", \"limit\": mm} or {\"kind\": \"calculation\", \"step\": part step, \"result\": result name, \"limit\"} (the result at least the limit). Limits may be expressions of variables.",
        args: &[
            arg("rule", "object", ""),
            optional("note", "text", "", "\"\""),
        ],
    },
    Spec {
        name: "req.delete",
        summary: "Removes requirement `id`.",
        args: &[arg("id", "integer", "")],
    },
];

pub fn is_requirement_command(name: &str) -> bool {
    name.starts_with("req.")
}

/// Runs a requirement command; returns the requirement's id.
pub fn change(document: &mut Document, name: &str, args: &Value) -> Result<u32, CommandError> {
    let wrong = |e: RequirementError| CommandError::new("bad_requirement", e.to_string());
    match name {
        "req.add" => {
            let mut rule = args
                .get("rule")
                .cloned()
                .ok_or_else(|| CommandError::new("missing_argument", "req.add needs `rule`"))?;
            // Numbers given as numbers are kept as their text.
            if let Some(object) = rule.as_object_mut() {
                for key in ["limit", "x", "y", "z"] {
                    if let Some(v) = object.get_mut(key)
                        && let Some(n) = v.as_f64()
                    {
                        *v = Value::String(n.to_string());
                    }
                }
                for (key, prefix) in [("body", 'b'), ("step", 's')] {
                    if let Some(id) = object.get_mut(key)
                        && let Some(text) = id.as_str()
                        && let Some(n) = text
                            .strip_prefix(prefix)
                            .or_else(|| text.strip_prefix('b'))
                            .and_then(|n| n.parse::<u64>().ok())
                    {
                        *id = serde_json::json!(n);
                    }
                }
            }
            let rule: Rule = serde_json::from_value(rule)
                .map_err(|e| CommandError::new("bad_argument", format!("`rule`: {e}")))?;
            let note = args.get("note").and_then(Value::as_str).unwrap_or("");
            document.add_requirement(rule, note).map_err(wrong)
        }
        "req.delete" => {
            let id = args
                .get("id")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| CommandError::new("missing_argument", "req.delete needs `id`"))?;
            document.delete_requirement(id).map_err(wrong)?;
            Ok(id)
        }
        _ => Err(CommandError::new(
            "unknown_command",
            format!("there is no command {name}"),
        )),
    }
}
