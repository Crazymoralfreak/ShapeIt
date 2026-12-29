//! What a sketch is made of, as the document stores it.

use serde::{Deserialize, Serialize};

/// A point of a sketch: `p<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PointId(pub u32);

/// A curve: `c<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CurveId(pub u32);

/// A constraint: `k<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConstraintId(pub u32);

/// A dimension: `d<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DimensionId(pub u32);

macro_rules! named {
    ($t:ty, $prefix:literal) => {
        impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }
        impl std::str::FromStr for $t {
            type Err = ();
            fn from_str(s: &str) -> Result<Self, ()> {
                s.strip_prefix($prefix)
                    .and_then(|n| n.parse().ok())
                    .map(Self)
                    .ok_or(())
            }
        }
        /// Written as its text id (`p3`); read from that or a bare number.
        impl Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                #[derive(Deserialize)]
                #[serde(untagged)]
                enum Raw {
                    Text(String),
                    Number(u32),
                }
                match Raw::deserialize(d)? {
                    Raw::Number(n) => Ok(Self(n)),
                    Raw::Text(t) => t.parse().map_err(|()| {
                        serde::de::Error::custom(format!(
                            concat!("`{}` is not an id like ", $prefix, "3"),
                            t
                        ))
                    }),
                }
            }
        }
    };
}
named!(PointId, "p");
named!(CurveId, "c");
named!(ConstraintId, "k");
named!(DimensionId, "d");

/// Where a sketch lies: a plane in space, and what it came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchPlane {
    pub source: PlaneSource,
    pub origin: [f64; 3],
    /// Unit direction of the sketch's x axis.
    pub x_axis: [f64; 3],
    /// Unit direction of the sketch's y axis, at a right angle to x.
    pub y_axis: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaneSource {
    Xy,
    Xz,
    Yz,
    /// A flat face of a body, by its id (`b1.f3`).
    Face {
        face: String,
        /// How far above the face the plane lies, along its normal.
        #[serde(default)]
        offset: f64,
    },
    /// A plane set by hand.
    Custom,
    /// A construction plane of the document, by its id (`d4`).
    Datum {
        datum: String,
    },
}

impl SketchPlane {
    pub fn xy() -> Self {
        Self {
            source: PlaneSource::Xy,
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
        }
    }

    /// The front plane: x to the right, z up; its normal is -y.
    pub fn xz() -> Self {
        Self {
            source: PlaneSource::Xz,
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
        }
    }

    /// The right plane: y to the right, z up; its normal is x.
    pub fn yz() -> Self {
        Self {
            source: PlaneSource::Yz,
            origin: [0.0; 3],
            x_axis: [0.0, 1.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
        }
    }

    pub fn normal(&self) -> [f64; 3] {
        cross(self.x_axis, self.y_axis)
    }

    /// A plane set by hand through `origin` facing `normal`; its x axis
    /// is as level as it can be.
    pub fn from_normal(origin: [f64; 3], normal: [f64; 3]) -> Self {
        let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        let n = if len > 0.0 {
            normal.map(|v| v / len)
        } else {
            [0.0, 0.0, 1.0]
        };
        let up = if n[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let x = cross(up, n);
        let xl = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
        let x = x.map(|v| v / xl);
        Self {
            source: PlaneSource::Custom,
            origin,
            x_axis: x,
            y_axis: cross(n, x),
        }
    }

    /// A sketch point in space.
    pub fn to_world(&self, p: [f64; 2]) -> [f64; 3] {
        std::array::from_fn(|i| self.origin[i] + p[0] * self.x_axis[i] + p[1] * self.y_axis[i])
    }

    /// A point in space, put onto the plane.
    pub fn to_sketch(&self, p: [f64; 3]) -> [f64; 2] {
        let d: [f64; 3] = std::array::from_fn(|i| p[i] - self.origin[i]);
        [dot(d, self.x_axis), dot(d, self.y_axis)]
    }
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub id: PointId,
    pub at: [f64; 2],
}

/// How a spline follows its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplineKind {
    /// Passes through every point.
    Through,
    /// The points are its control polygon.
    Control,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Geometry {
    Line {
        a: PointId,
        b: PointId,
    },
    /// Counter-clockwise from `start` to `end` around `center`.
    Arc {
        center: PointId,
        start: PointId,
        end: PointId,
    },
    Circle {
        center: PointId,
        radius: f64,
    },
    /// `major` is the end of the major semi-axis; `minor` the minor
    /// semi-axis' length.
    Ellipse {
        center: PointId,
        major: PointId,
        minor: f64,
    },
    Spline {
        points: Vec<PointId>,
        spline: SplineKind,
        #[serde(default)]
        closed: bool,
    },
    /// A point drawn on its own.
    Point {
        point: PointId,
    },
}

impl Geometry {
    /// The points the curve is defined by.
    pub fn points(&self) -> Vec<PointId> {
        match self {
            Geometry::Line { a, b } => vec![*a, *b],
            Geometry::Arc { center, start, end } => vec![*center, *start, *end],
            Geometry::Circle { center, .. } => vec![*center],
            Geometry::Ellipse { center, major, .. } => vec![*center, *major],
            Geometry::Spline { points, .. } => points.clone(),
            Geometry::Point { point } => vec![*point],
        }
    }

    /// The kind's name, as tools and messages use it.
    pub fn kind(&self) -> &'static str {
        match self {
            Geometry::Line { .. } => "line",
            Geometry::Arc { .. } => "arc",
            Geometry::Circle { .. } => "circle",
            Geometry::Ellipse { .. } => "ellipse",
            Geometry::Spline { .. } => "spline",
            Geometry::Point { .. } => "point",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub id: CurveId,
    #[serde(flatten)]
    pub geometry: Geometry,
    /// Helps to draw, but makes no region and no edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub construction: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Constraint {
    Coincident {
        a: PointId,
        b: PointId,
    },
    Horizontal {
        line: CurveId,
    },
    Vertical {
        line: CurveId,
    },
    /// Two points on one horizontal line.
    HorizontalPoints {
        a: PointId,
        b: PointId,
    },
    VerticalPoints {
        a: PointId,
        b: PointId,
    },
    Parallel {
        a: CurveId,
        b: CurveId,
    },
    Perpendicular {
        a: CurveId,
        b: CurveId,
    },
    Tangent {
        a: CurveId,
        b: CurveId,
    },
    /// Equal length of lines, or equal radius of circles and arcs.
    Equal {
        a: CurveId,
        b: CurveId,
    },
    /// `a` and `b` mirror each other across the line `axis`.
    Symmetric {
        a: PointId,
        b: PointId,
        axis: CurveId,
    },
    Fix {
        point: PointId,
        at: [f64; 2],
    },
    Concentric {
        a: CurveId,
        b: CurveId,
    },
    Midpoint {
        point: PointId,
        line: CurveId,
    },
    OnCurve {
        point: PointId,
        curve: CurveId,
    },
}

impl Constraint {
    pub fn kind(&self) -> &'static str {
        match self {
            Constraint::Coincident { .. } => "coincident",
            Constraint::Horizontal { .. } => "horizontal",
            Constraint::Vertical { .. } => "vertical",
            Constraint::HorizontalPoints { .. } => "horizontal_points",
            Constraint::VerticalPoints { .. } => "vertical_points",
            Constraint::Parallel { .. } => "parallel",
            Constraint::Perpendicular { .. } => "perpendicular",
            Constraint::Tangent { .. } => "tangent",
            Constraint::Equal { .. } => "equal",
            Constraint::Symmetric { .. } => "symmetric",
            Constraint::Fix { .. } => "fix",
            Constraint::Concentric { .. } => "concentric",
            Constraint::Midpoint { .. } => "midpoint",
            Constraint::OnCurve { .. } => "on_curve",
        }
    }

    pub fn points(&self) -> Vec<PointId> {
        match self {
            Constraint::Coincident { a, b }
            | Constraint::HorizontalPoints { a, b }
            | Constraint::VerticalPoints { a, b }
            | Constraint::Symmetric { a, b, .. } => vec![*a, *b],
            Constraint::Fix { point, .. }
            | Constraint::Midpoint { point, .. }
            | Constraint::OnCurve { point, .. } => vec![*point],
            _ => Vec::new(),
        }
    }

    pub fn curves(&self) -> Vec<CurveId> {
        match self {
            Constraint::Horizontal { line } | Constraint::Vertical { line } => vec![*line],
            Constraint::Parallel { a, b }
            | Constraint::Perpendicular { a, b }
            | Constraint::Tangent { a, b }
            | Constraint::Equal { a, b }
            | Constraint::Concentric { a, b } => vec![*a, *b],
            Constraint::Symmetric { axis, .. } => vec![*axis],
            Constraint::Midpoint { line, .. } => vec![*line],
            Constraint::OnCurve { curve, .. } => vec![*curve],
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Constrained {
    pub id: ConstraintId,
    #[serde(flatten)]
    pub constraint: Constraint,
}

/// Which way a distance between two points is measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Along {
    #[default]
    Aligned,
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Measure {
    Distance {
        a: PointId,
        b: PointId,
        #[serde(default)]
        along: Along,
    },
    PointLine {
        point: PointId,
        line: CurveId,
    },
    Length {
        line: CurveId,
    },
    /// Between two lines, in degrees.
    Angle {
        a: CurveId,
        b: CurveId,
    },
    Radius {
        curve: CurveId,
    },
    Diameter {
        curve: CurveId,
    },
}

impl Measure {
    pub fn kind(&self) -> &'static str {
        match self {
            Measure::Distance { .. } => "distance",
            Measure::PointLine { .. } => "point_line",
            Measure::Length { .. } => "length",
            Measure::Angle { .. } => "angle",
            Measure::Radius { .. } => "radius",
            Measure::Diameter { .. } => "diameter",
        }
    }

    pub fn points(&self) -> Vec<PointId> {
        match self {
            Measure::Distance { a, b, .. } => vec![*a, *b],
            Measure::PointLine { point, .. } => vec![*point],
            _ => Vec::new(),
        }
    }

    pub fn curves(&self) -> Vec<CurveId> {
        match self {
            Measure::PointLine { line, .. } | Measure::Length { line } => vec![*line],
            Measure::Angle { a, b } => vec![*a, *b],
            Measure::Radius { curve } | Measure::Diameter { curve } => vec![*curve],
            Measure::Distance { .. } => Vec::new(),
        }
    }
}

/// A tolerance on a dimension: it does not change the sketch; fits,
/// dimension chains and drawings read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tolerance {
    Deviations {
        upper: f64,
        lower: f64,
    },
    /// An ISO 286 tolerance class, such as `H7`.
    Class {
        class: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub id: DimensionId,
    #[serde(flatten)]
    pub measure: Measure,
    /// Millimetres, or degrees for an angle.
    pub value: f64,
    /// What the person typed, when it was more than a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    /// A driving dimension sets the geometry; a reference one only shows it.
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    pub driving: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Tolerance>,
    /// Where the label sits, from its automatic place.
    #[serde(default)]
    pub offset: [f64; 2],
}

fn yes() -> bool {
    true
}
