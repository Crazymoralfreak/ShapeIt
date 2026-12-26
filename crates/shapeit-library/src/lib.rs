//! Engineering parts (plan phase 6): standard fasteners, bearings, gears,
//! pulleys and sprockets, springs, cams, knurls, bars of standard sections
//! and features of plastic parts. Each part is built from its parameters
//! into a body standing on the xy plane at the origin, its axis along +z;
//! parts that carry loads also have an engineering calculation (Д-24).
//!
//! The sizes come from the standards in [`standards`]; threads are plain
//! cylinders of the nominal diameter (a cosmetic thread), which is how a
//! drawing shows them.

use std::collections::BTreeMap;

use serde_json::Value;
use shapeit_core::{Body, CoreError, Result};

mod calc;
pub mod enclosure;
mod fasteners;
pub mod frames;
mod gears;
mod motion;
mod plastic;
mod sections;
mod shapes;
pub mod standards;

pub use calc::Outcome;
pub use sections::section;

/// A group of the parts panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Fasteners,
    Shafts,
    Gears,
    Springs,
    Profiles,
    Plastic,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Fasteners,
        Category::Shafts,
        Category::Gears,
        Category::Springs,
        Category::Profiles,
        Category::Plastic,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Category::Fasteners => "part-group-fasteners",
            Category::Shafts => "part-group-shafts",
            Category::Gears => "part-group-gears",
            Category::Springs => "part-group-springs",
            Category::Profiles => "part-group-profiles",
            Category::Plastic => "part-group-plastic",
        }
    }
}

/// What a parameter holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A length in mm.
    Length { min: f64, max: f64 },
    /// An angle in degrees.
    Angle { min: f64, max: f64 },
    /// A whole number.
    Count { min: u32, max: u32 },
    /// A number without a unit.
    Ratio { min: f64, max: f64 },
    /// One of these names.
    Choice(&'static [&'static str]),
    /// An input of the calculation only, in `unit`: it does not change the
    /// shape.
    Load {
        unit: &'static str,
        min: f64,
        max: f64,
    },
}

/// A parameter of a part.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub label_key: &'static str,
    pub kind: Kind,
    /// The value when it is not given: a number, or one of the choices.
    pub default: &'static str,
}

impl Param {
    /// Whether it only feeds the calculation.
    pub fn is_load(&self) -> bool {
        matches!(self.kind, Kind::Load { .. })
    }
}

pub(crate) const fn length(
    name: &'static str,
    label_key: &'static str,
    default: &'static str,
    min: f64,
    max: f64,
) -> Param {
    Param {
        name,
        label_key,
        kind: Kind::Length { min, max },
        default,
    }
}

pub(crate) const fn angle(
    name: &'static str,
    label_key: &'static str,
    default: &'static str,
    min: f64,
    max: f64,
) -> Param {
    Param {
        name,
        label_key,
        kind: Kind::Angle { min, max },
        default,
    }
}

pub(crate) const fn count(
    name: &'static str,
    label_key: &'static str,
    default: &'static str,
    min: u32,
    max: u32,
) -> Param {
    Param {
        name,
        label_key,
        kind: Kind::Count { min, max },
        default,
    }
}

pub(crate) const fn ratio(
    name: &'static str,
    label_key: &'static str,
    default: &'static str,
    min: f64,
    max: f64,
) -> Param {
    Param {
        name,
        label_key,
        kind: Kind::Ratio { min, max },
        default,
    }
}

pub(crate) const fn choice(
    name: &'static str,
    label_key: &'static str,
    default: &'static str,
    options: &'static [&'static str],
) -> Param {
    Param {
        name,
        label_key,
        kind: Kind::Choice(options),
        default,
    }
}

pub(crate) const fn load(
    name: &'static str,
    label_key: &'static str,
    unit: &'static str,
    default: &'static str,
    min: f64,
    max: f64,
) -> Param {
    Param {
        name,
        label_key,
        kind: Kind::Load { unit, min, max },
        default,
    }
}

type Build = fn(&Values) -> Result<Body>;
type Calculate = fn(&Values) -> Result<Vec<Outcome>>;

/// A kind of part.
pub struct Generator {
    /// Its name in commands: `part.<id>`.
    pub id: &'static str,
    pub label_key: &'static str,
    pub category: Category,
    /// The standards it follows.
    pub standard: &'static str,
    /// One line for MCP and the chat.
    pub summary: &'static str,
    pub params: &'static [Param],
    build: Build,
    calculate: Option<Calculate>,
}

impl std::fmt::Debug for Generator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Generator").field("id", &self.id).finish()
    }
}

/// The values of a part's parameters: those given, the defaults for the
/// rest.
pub struct Values<'a> {
    generator: &'a Generator,
    given: &'a BTreeMap<String, Value>,
}

impl Values<'_> {
    fn param(&self, name: &str) -> Result<&'static Param> {
        self.generator
            .params
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| shapes::bad(format!("{} has no parameter {name}", self.generator.id)))
    }

    /// A number: given as a number or as text, or the default.
    pub fn number(&self, name: &str) -> Result<f64> {
        let param = self.param(name)?;
        let value = match self.given.get(name) {
            Some(Value::Number(n)) => n.as_f64(),
            Some(Value::String(s)) => shapeit_core_number(s),
            Some(_) => None,
            None => shapeit_core_number(param.default),
        };
        value.ok_or_else(|| shapes::bad(format!("`{name}` is not a number")))
    }

    pub fn count(&self, name: &str) -> Result<u32> {
        let n = self.number(name)?;
        if n.fract() != 0.0 || !(0.0..=1.0e6).contains(&n) {
            return Err(shapes::bad(format!("`{name}` must be a whole number")));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Ok(n as u32)
    }

    /// One of the choices.
    pub fn text(&self, name: &str) -> Result<&str> {
        let param = self.param(name)?;
        Ok(match self.given.get(name) {
            Some(Value::String(s)) => s.as_str(),
            Some(_) => {
                return Err(shapes::bad(format!("`{name}` must be one of the names")));
            }
            None => param.default,
        })
    }
}

fn shapeit_core_number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok()
}

impl Generator {
    /// The parameter `name`.
    pub fn param(&self, name: &str) -> Option<&'static Param> {
        self.params.iter().find(|p| p.name == name)
    }

    /// Whether the part has a calculation.
    pub fn has_calculation(&self) -> bool {
        self.calculate.is_some()
    }

    /// Unknown names, numbers out of range and names that are not choices.
    pub fn check(&self, given: &BTreeMap<String, Value>) -> Result<()> {
        if let Some(extra) = given.keys().find(|k| self.param(k).is_none()) {
            return Err(shapes::bad(format!(
                "part.{} has no parameter `{extra}`",
                self.id
            )));
        }
        let values = Values {
            generator: self,
            given,
        };
        for p in self.params {
            let range = match p.kind {
                Kind::Length { min, max }
                | Kind::Angle { min, max }
                | Kind::Ratio { min, max }
                | Kind::Load { min, max, .. } => Some((min, max)),
                Kind::Count { min, max } => {
                    values.count(p.name)?;
                    Some((f64::from(min), f64::from(max)))
                }
                Kind::Choice(options) => {
                    let text = values.text(p.name)?;
                    if !options.contains(&text) {
                        return Err(shapes::bad(format!(
                            "`{}` is {text}; it must be one of {}",
                            p.name,
                            options.join(", ")
                        )));
                    }
                    None
                }
            };
            if let Some((min, max)) = range {
                let n = values.number(p.name)?;
                if !(n.is_finite() && n >= min && n <= max) {
                    return Err(shapes::bad(format!(
                        "`{}` is {n}; it must be from {min} to {max}",
                        p.name
                    )));
                }
            }
        }
        Ok(())
    }

    /// The part with `given` parameters, its origin moved to `at`.
    pub fn build(&self, given: &BTreeMap<String, Value>, at: [f64; 3]) -> Result<Body> {
        self.check(given)?;
        shapeit_core::body::check_position(at)?;
        let body = (self.build)(&Values {
            generator: self,
            given,
        })?;
        Ok(body.translated(at))
    }

    /// The results of its calculation, when it has one.
    pub fn calculate(&self, given: &BTreeMap<String, Value>) -> Option<Result<Vec<Outcome>>> {
        let calculate = self.calculate?;
        Some(self.check(given).and_then(|()| {
            calculate(&Values {
                generator: self,
                given,
            })
        }))
    }

    /// Default values of the parameters that change the shape.
    pub fn defaults(&self) -> BTreeMap<String, Value> {
        self.params
            .iter()
            .map(|p| {
                let value = match p.kind {
                    Kind::Choice(_) => Value::String(p.default.to_owned()),
                    _ => shapeit_core_number(p.default)
                        .and_then(serde_json::Number::from_f64)
                        .map_or(Value::Null, Value::Number),
                };
                (p.name.to_owned(), value)
            })
            .collect()
    }
}

/// Every part, by group.
pub static GENERATORS: &[Generator] = &[
    fasteners::BOLT_SOCKET,
    fasteners::BOLT_HEX,
    fasteners::SET_SCREW,
    fasteners::NUT_HEX,
    fasteners::WASHER,
    fasteners::SPRING_WASHER,
    fasteners::KEY,
    gears::BEARING,
    gears::SHAFT,
    gears::BUSHING,
    gears::SPUR_GEAR,
    gears::TIMING_PULLEY,
    gears::SPROCKET,
    motion::CAM,
    motion::SPRING_COMPRESSION,
    motion::SPRING_EXTENSION,
    motion::SPRING_TORSION,
    sections::PROFILE_BAR,
    sections::KNURL,
    plastic::BOSS,
    plastic::RIB,
    plastic::SNAP_HOOK,
    plastic::VENT,
    plastic::LIP,
];

/// The part `id` (with or without `part.`).
pub fn generator(id: &str) -> Option<&'static Generator> {
    let id = id.strip_prefix("part.").unwrap_or(id);
    GENERATORS.iter().find(|g| g.id == id)
}

/// The error of a part that cannot be made with these numbers.
pub(crate) fn impossible(message: impl Into<String>) -> CoreError {
    shapes::bad(message)
}

#[cfg(test)]
mod tests;
