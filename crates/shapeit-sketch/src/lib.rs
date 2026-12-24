//! Sketches (plan phase 3): points and curves on a plane, held by
//! constraints and dimensions, solved by `shapeit-solver`.
//!
//! - [`Sketch`] is what the document stores; [`Sketch::solve`] moves its
//!   points to satisfy everything and says what is still free.
//! - Statuses (MY-82 rule 30, never by colour alone): a sketch or a point is
//!   [`Status::Defined`], [`Status::Under`] defined or in [`Status::Conflict`].
//! - [`regions`] finds the closed areas extrusion takes; [`snap`] what the
//!   pointer lands on; [`tools`] builds rectangles, polygons and the rest;
//!   [`edit`] trims, offsets, mirrors and patterns.

pub mod edit;
mod equations;
pub mod model;
pub mod regions;
pub mod snap;
pub mod space;
pub mod tools;

pub use model::*;

use serde::{Deserialize, Serialize};

/// A sketch on a plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    pub plane: SketchPlane,
    #[serde(default)]
    pub points: Vec<Point>,
    #[serde(default)]
    pub curves: Vec<Curve>,
    #[serde(default)]
    pub constraints: Vec<Constrained>,
    #[serde(default)]
    pub dimensions: Vec<Dimension>,
    /// The next number for a new id.
    #[serde(default)]
    pub next: u32,
    /// Outlines inside outlines are holes: a circle in a plate is a hole in
    /// it, and the middle of an "O" stays open. Sketches kept from before
    /// this was so are read without it and sweep every region.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub even_odd: bool,
}

/// What a sketch can refuse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SketchError {
    /// An id that is not in the sketch.
    Unknown(String),
    /// A constraint or dimension that does not apply to what it names.
    Unsuitable { what: &'static str, to: String },
    /// A value that is not a positive length, or not an angle.
    BadValue(String),
}

impl std::fmt::Display for SketchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SketchError::Unknown(id) => write!(f, "{id} is not in the sketch"),
            SketchError::Unsuitable { what, to } => write!(f, "{what} does not apply to {to}"),
            SketchError::BadValue(v) => write!(f, "{v} is not a usable value"),
        }
    }
}

impl std::error::Error for SketchError {}

/// How much is decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nothing can move: shown green, with a check mark.
    Defined,
    /// Something can still move: shown blue, with an open circle.
    Under,
    /// Constraints contradict each other: shown red, with a cross.
    Conflict,
}

impl Status {
    /// The Fluent key of the status' name, for screen readers and labels.
    pub fn label_key(self) -> &'static str {
        match self {
            Status::Defined => "sketch-status-defined",
            Status::Under => "sketch-status-under",
            Status::Conflict => "sketch-status-conflict",
        }
    }
}

/// The outcome of [`Sketch::solve`].
#[derive(Clone, Debug, PartialEq)]
pub struct Solved {
    pub status: Status,
    /// Degrees of freedom left.
    pub dof: usize,
    /// Points that can still move.
    pub free_points: Vec<PointId>,
    /// Curves that can still change (a free point, or a free radius).
    pub free_curves: Vec<CurveId>,
    pub conflicting_constraints: Vec<ConstraintId>,
    pub conflicting_dimensions: Vec<DimensionId>,
}

impl Sketch {
    pub fn new(plane: SketchPlane) -> Self {
        Self {
            plane,
            points: Vec::new(),
            curves: Vec::new(),
            constraints: Vec::new(),
            dimensions: Vec::new(),
            next: 1,
            even_odd: true,
        }
    }

    fn take_id(&mut self) -> u32 {
        let id = self.next.max(1);
        self.next = id + 1;
        id
    }

    pub fn point(&self, id: PointId) -> Option<&Point> {
        self.points.iter().find(|p| p.id == id)
    }

    pub fn at(&self, id: PointId) -> [f64; 2] {
        self.point(id).map(|p| p.at).unwrap_or_default()
    }

    pub fn curve(&self, id: CurveId) -> Option<&Curve> {
        self.curves.iter().find(|c| c.id == id)
    }

    pub fn add_point(&mut self, at: [f64; 2]) -> PointId {
        let id = PointId(self.take_id());
        self.points.push(Point { id, at });
        id
    }

    pub fn add_curve(&mut self, geometry: Geometry) -> Result<CurveId, SketchError> {
        for p in geometry.points() {
            self.need_point(p)?;
        }
        match &geometry {
            Geometry::Circle { radius, .. } if !(radius.is_finite() && *radius > 0.0) => {
                return Err(SketchError::BadValue(radius.to_string()));
            }
            Geometry::Ellipse { minor, .. } if !(minor.is_finite() && *minor > 0.0) => {
                return Err(SketchError::BadValue(minor.to_string()));
            }
            Geometry::Spline { points, .. } if points.len() < 2 => {
                return Err(SketchError::Unsuitable {
                    what: "spline",
                    to: format!("{} points", points.len()),
                });
            }
            _ => {}
        }
        let id = CurveId(self.take_id());
        self.curves.push(Curve {
            id,
            geometry,
            construction: false,
        });
        Ok(id)
    }

    /// A line between two new points.
    pub fn add_line(&mut self, a: [f64; 2], b: [f64; 2]) -> CurveId {
        let (a, b) = (self.add_point(a), self.add_point(b));
        self.push_curve(Geometry::Line { a, b })
    }

    pub fn add_circle(&mut self, center: [f64; 2], radius: f64) -> Result<CurveId, SketchError> {
        let center = self.add_point(center);
        self.add_curve(Geometry::Circle { center, radius })
    }

    /// An arc around `center` from `start`, counter-clockwise to the ray
    /// through `end`; `end` is moved onto the circle.
    pub fn add_arc(&mut self, center: [f64; 2], start: [f64; 2], end: [f64; 2]) -> CurveId {
        let r = (start[0] - center[0]).hypot(start[1] - center[1]);
        let angle = (end[1] - center[1]).atan2(end[0] - center[0]);
        let end = [center[0] + r * angle.cos(), center[1] + r * angle.sin()];
        let (c, s, e) = (
            self.add_point(center),
            self.add_point(start),
            self.add_point(end),
        );
        self.push_curve(Geometry::Arc {
            center: c,
            start: s,
            end: e,
        })
    }

    fn push_curve(&mut self, geometry: Geometry) -> CurveId {
        let id = CurveId(self.take_id());
        self.curves.push(Curve {
            id,
            geometry,
            construction: false,
        });
        id
    }

    fn need_point(&self, id: PointId) -> Result<(), SketchError> {
        self.point(id)
            .map(|_| ())
            .ok_or_else(|| SketchError::Unknown(id.to_string()))
    }

    fn need_curve(&self, id: CurveId) -> Result<&Curve, SketchError> {
        self.curve(id)
            .ok_or_else(|| SketchError::Unknown(id.to_string()))
    }

    fn need_kind(
        &self,
        id: CurveId,
        what: &'static str,
        kinds: &[&str],
    ) -> Result<(), SketchError> {
        let curve = self.need_curve(id)?;
        if kinds.contains(&curve.geometry.kind()) {
            Ok(())
        } else {
            Err(SketchError::Unsuitable {
                what,
                to: format!("{id} ({})", curve.geometry.kind()),
            })
        }
    }

    /// Checks that a constraint names what it can hold.
    pub fn check_constraint(&self, constraint: &Constraint) -> Result<(), SketchError> {
        for p in constraint.points() {
            self.need_point(p)?;
        }
        let what = constraint.kind();
        const ROUND: &[&str] = &["circle", "arc"];
        match constraint {
            Constraint::Horizontal { line } | Constraint::Vertical { line } => {
                self.need_kind(*line, what, &["line"])
            }
            Constraint::Parallel { a, b } | Constraint::Perpendicular { a, b } => {
                self.need_kind(*a, what, &["line"])?;
                self.need_kind(*b, what, &["line"])
            }
            Constraint::Tangent { a, b } => {
                self.need_kind(*a, what, &["line", "circle", "arc"])?;
                self.need_kind(*b, what, &["line", "circle", "arc"])?;
                let both_lines = [a, b]
                    .iter()
                    .all(|c| self.curve(**c).is_some_and(|c| c.geometry.kind() == "line"));
                if both_lines {
                    return Err(SketchError::Unsuitable {
                        what,
                        to: "two lines".into(),
                    });
                }
                Ok(())
            }
            Constraint::Equal { a, b } => {
                let ka = self.need_curve(*a)?.geometry.kind();
                let kb = self.need_curve(*b)?.geometry.kind();
                let fits =
                    (ka == "line" && kb == "line") || (ROUND.contains(&ka) && ROUND.contains(&kb));
                if fits {
                    Ok(())
                } else {
                    Err(SketchError::Unsuitable {
                        what,
                        to: format!("{a} ({ka}) and {b} ({kb})"),
                    })
                }
            }
            Constraint::Symmetric { axis, .. } | Constraint::Midpoint { line: axis, .. } => {
                self.need_kind(*axis, what, &["line"])
            }
            Constraint::Concentric { a, b } => {
                self.need_kind(*a, what, &["circle", "arc", "ellipse"])?;
                self.need_kind(*b, what, &["circle", "arc", "ellipse"])
            }
            Constraint::OnCurve { curve, .. } => {
                self.need_kind(*curve, what, &["line", "circle", "arc", "ellipse"])
            }
            Constraint::Coincident { .. }
            | Constraint::HorizontalPoints { .. }
            | Constraint::VerticalPoints { .. }
            | Constraint::Fix { .. } => Ok(()),
        }
    }

    pub fn add_constraint(&mut self, constraint: Constraint) -> Result<ConstraintId, SketchError> {
        self.check_constraint(&constraint)?;
        let id = ConstraintId(self.take_id());
        self.constraints.push(Constrained { id, constraint });
        Ok(id)
    }

    /// What a measure reads now.
    pub fn measure(&self, measure: &Measure) -> Result<f64, SketchError> {
        self.check_measure(measure)?;
        let x = equations::Vars::of(self);
        Ok(equations::measure(self, &x, measure, &x.values))
    }

    pub fn check_measure(&self, measure: &Measure) -> Result<(), SketchError> {
        for p in measure.points() {
            self.need_point(p)?;
        }
        let what = measure.kind();
        match measure {
            Measure::Distance { a, b, .. } if a == b => Err(SketchError::Unsuitable {
                what,
                to: format!("{a} and itself"),
            }),
            Measure::PointLine { line, .. } | Measure::Length { line } => {
                self.need_kind(*line, what, &["line"])
            }
            Measure::Angle { a, b } => {
                self.need_kind(*a, what, &["line"])?;
                self.need_kind(*b, what, &["line"])
            }
            Measure::Radius { curve } | Measure::Diameter { curve } => {
                self.need_kind(*curve, what, &["circle", "arc"])
            }
            Measure::Distance { .. } => Ok(()),
        }
    }

    /// Adds a driving dimension at `value`; an `expression` is kept with it.
    pub fn add_dimension(
        &mut self,
        measure: Measure,
        value: f64,
        expression: Option<String>,
    ) -> Result<DimensionId, SketchError> {
        self.check_measure(&measure)?;
        check_value(&measure, value)?;
        let id = DimensionId(self.take_id());
        self.dimensions.push(Dimension {
            id,
            measure,
            value,
            expression,
            driving: true,
            tolerance: None,
            offset: [0.0, 0.0],
        });
        Ok(id)
    }

    /// Adds a dimension at what it measures now.
    pub fn add_dimension_here(&mut self, measure: Measure) -> Result<DimensionId, SketchError> {
        let value = self.measure(&measure)?;
        self.add_dimension(measure, value, None)
    }

    /// Changes a dimension's value; text is a number or an expression
    /// with a decimal comma or point (`12,5`, `40/2`).
    pub fn set_dimension(&mut self, id: DimensionId, text: &str) -> Result<(), SketchError> {
        self.set_dimension_with(id, text, &|_| None)
    }

    /// Like [`Sketch::set_dimension`], where the text may also name
    /// variables (`width/2`) that `known` gives the values of.
    pub fn set_dimension_with(
        &mut self,
        id: DimensionId,
        text: &str,
        known: &dyn Fn(&str) -> Option<f64>,
    ) -> Result<(), SketchError> {
        let value = shapeit_numbers::evaluate(text, known)
            .map_err(|_| SketchError::BadValue(text.to_owned()))?;
        let dimension = self
            .dimensions
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| SketchError::Unknown(id.to_string()))?;
        check_value(&dimension.measure, value)?;
        dimension.value = value;
        let plain = shapeit_numbers::parse(text).is_ok();
        dimension.expression = (!plain).then(|| text.trim().to_owned());
        Ok(())
    }

    /// Works out the dimensions written as expressions again, with the
    /// values `known` gives now. Says whether any value changed; the
    /// caller then solves. A dimension that has no value keeps the old one.
    pub fn reevaluate(&mut self, known: &dyn Fn(&str) -> Option<f64>) -> Result<bool, SketchError> {
        let mut changed = false;
        for dimension in &mut self.dimensions {
            let Some(text) = &dimension.expression else {
                continue;
            };
            let value = shapeit_numbers::evaluate(text, known)
                .map_err(|e| SketchError::BadValue(format!("{text}: {e}")))?;
            check_value(&dimension.measure, value)?;
            if (dimension.value - value).abs() > 1e-9 {
                dimension.value = value;
                changed = true;
            }
        }
        Ok(changed)
    }

    /// Removes points, curves, constraints or dimensions by id, and what
    /// depends on them.
    pub fn remove(&mut self, ids: &[String]) -> Result<(), SketchError> {
        let mut points = Vec::new();
        let mut curves = Vec::new();
        let mut constraints = Vec::new();
        let mut dimensions = Vec::new();
        for id in ids {
            if let Ok(p) = id.parse::<PointId>() {
                self.need_point(p)?;
                points.push(p);
            } else if let Ok(c) = id.parse::<CurveId>() {
                self.need_curve(c)?;
                curves.push(c);
            } else if let Ok(k) = id.parse::<ConstraintId>() {
                if !self.constraints.iter().any(|c| c.id == k) {
                    return Err(SketchError::Unknown(id.clone()));
                }
                constraints.push(k);
            } else if let Ok(d) = id.parse::<DimensionId>() {
                if !self.dimensions.iter().any(|x| x.id == d) {
                    return Err(SketchError::Unknown(id.clone()));
                }
                dimensions.push(d);
            } else {
                return Err(SketchError::Unknown(id.clone()));
            }
        }
        // A curve goes with any of its points; its points go with it unless
        // another curve uses them.
        for curve in &self.curves {
            if curve.geometry.points().iter().any(|p| points.contains(p)) {
                curves.push(curve.id);
            }
        }
        let used_elsewhere = |p: &PointId, curves: &[CurveId], sketch: &Sketch| {
            sketch
                .curves
                .iter()
                .any(|c| !curves.contains(&c.id) && c.geometry.points().contains(p))
        };
        for curve in self.curves.clone() {
            if curves.contains(&curve.id) {
                for p in curve.geometry.points() {
                    if !used_elsewhere(&p, &curves, self) && !points.contains(&p) {
                        points.push(p);
                    }
                }
            }
        }
        self.curves.retain(|c| !curves.contains(&c.id));
        self.points.retain(|p| !points.contains(&p.id));
        self.constraints.retain(|c| {
            !constraints.contains(&c.id)
                && !c.constraint.points().iter().any(|p| points.contains(p))
                && !c.constraint.curves().iter().any(|k| curves.contains(k))
        });
        self.dimensions.retain(|d| {
            !dimensions.contains(&d.id)
                && !d.measure.points().iter().any(|p| points.contains(p))
                && !d.measure.curves().iter().any(|k| curves.contains(k))
        });
        Ok(())
    }

    /// Curves that have shrunk to nothing: a line with both ends together,
    /// a circle or arc without radius. Constraints that only hold that way
    /// are as good as contradicting each other.
    pub fn collapsed(&self) -> Vec<CurveId> {
        const NOTHING: f64 = 1e-6;
        let gap = |a: PointId, b: PointId| {
            let (p, q) = (self.at(a), self.at(b));
            (p[0] - q[0]).hypot(p[1] - q[1])
        };
        self.curves
            .iter()
            .filter(|c| match &c.geometry {
                Geometry::Line { a, b } => gap(*a, *b) < NOTHING,
                Geometry::Arc { center, start, end } => {
                    gap(*center, *start) < NOTHING || gap(*start, *end) < NOTHING
                }
                Geometry::Circle { radius, .. } => *radius < NOTHING,
                Geometry::Ellipse {
                    center,
                    major,
                    minor,
                } => gap(*center, *major) < NOTHING || *minor < NOTHING,
                Geometry::Spline { .. } | Geometry::Point { .. } => false,
            })
            .map(|c| c.id)
            .collect()
    }

    /// Moves the points to satisfy every constraint and driving dimension,
    /// changing as little as it must, and updates reference dimensions.
    pub fn solve(&mut self) -> Solved {
        self.solve_pulled(&[])
    }

    /// Like [`Sketch::solve`], with points pulled toward where the person
    /// drags them: held points stay, free ones follow.
    pub fn drag(&mut self, pulls: &[(PointId, [f64; 2])]) -> Solved {
        self.solve_pulled(pulls)
    }

    fn solve_pulled(&mut self, pulls: &[(PointId, [f64; 2])]) -> Solved {
        let vars = equations::Vars::of(self);
        let system = equations::System::build(self, &vars, pulls);
        let refs: Vec<&dyn shapeit_solver::Equation> =
            system.equations.iter().map(|e| e as _).collect();
        let solution =
            shapeit_solver::solve(&vars.values, &refs, shapeit_solver::Options::default());
        vars.write_back(self, &solution.x);
        // Reference dimensions show what the geometry is now.
        let now = equations::Vars::of(self);
        for i in 0..self.dimensions.len() {
            if !self.dimensions[i].driving {
                let value =
                    equations::measure(self, &now, &self.dimensions[i].measure, &now.values);
                self.dimensions[i].value = value;
            }
        }
        let free_var = |v: usize| solution.free.get(v).copied().unwrap_or(false);
        let free_points: Vec<PointId> = self
            .points
            .iter()
            .filter(|p| {
                vars.point(p.id)
                    .is_some_and(|[x, y]| free_var(x) || free_var(y))
            })
            .map(|p| p.id)
            .collect();
        let free_curves: Vec<CurveId> = self
            .curves
            .iter()
            .filter(|c| {
                c.geometry.points().iter().any(|p| free_points.contains(p))
                    || vars.scalar(c.id).is_some_and(free_var)
            })
            .map(|c| c.id)
            .collect();
        let mut conflicting_constraints = Vec::new();
        let mut conflicting_dimensions = Vec::new();
        for &i in &solution.conflicting {
            match system.sources.get(i) {
                Some(equations::Source::Constraint(id)) => conflicting_constraints.push(*id),
                Some(equations::Source::Dimension(id)) => conflicting_dimensions.push(*id),
                _ => {}
            }
        }
        conflicting_constraints.dedup();
        conflicting_dimensions.dedup();
        let status = if !solution.solved {
            Status::Conflict
        } else if solution.dof > 0 {
            Status::Under
        } else {
            Status::Defined
        };
        Solved {
            status,
            dof: solution.dof,
            free_points,
            free_curves,
            conflicting_constraints,
            conflicting_dimensions,
        }
    }
}

fn check_value(measure: &Measure, value: f64) -> Result<(), SketchError> {
    let fits = match measure {
        Measure::Angle { .. } => value.is_finite() && value > 0.0 && value < 180.0,
        Measure::PointLine { .. } => value.is_finite() && value >= 0.0,
        _ => value.is_finite() && value > 0.0,
    };
    if fits {
        Ok(())
    } else {
        Err(SketchError::BadValue(value.to_string()))
    }
}

#[cfg(test)]
mod tests;
