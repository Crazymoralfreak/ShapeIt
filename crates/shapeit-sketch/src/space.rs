//! Sketches in space (plan phase 3): lines, arcs and splines through
//! points anywhere, held by constraints. Frames (Д-21) follow their lines;
//! routes of pipes and cables (Д-27) run along them.

use serde::{Deserialize, Serialize};

use crate::model::{ConstraintId, CurveId, DimensionId, PointId};
use crate::{SketchError, Status};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point3 {
    pub id: PointId,
    pub at: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Geometry3 {
    Line {
        a: PointId,
        b: PointId,
    },
    /// From `start` through `through` to `end`.
    Arc {
        start: PointId,
        through: PointId,
        end: PointId,
    },
    /// Through its points.
    Spline {
        points: Vec<PointId>,
    },
}

impl Geometry3 {
    pub fn points(&self) -> Vec<PointId> {
        match self {
            Geometry3::Line { a, b } => vec![*a, *b],
            Geometry3::Arc {
                start,
                through,
                end,
            } => vec![*start, *through, *end],
            Geometry3::Spline { points } => points.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve3 {
    pub id: CurveId,
    #[serde(flatten)]
    pub geometry: Geometry3,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub construction: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Constraint3 {
    Coincident {
        a: PointId,
        b: PointId,
    },
    /// A line along an axis of the model.
    AlongAxis {
        line: CurveId,
        axis: Axis,
    },
    Parallel {
        a: CurveId,
        b: CurveId,
    },
    Perpendicular {
        a: CurveId,
        b: CurveId,
    },
    Fix {
        point: PointId,
        at: [f64; 3],
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Constrained3 {
    pub id: ConstraintId,
    #[serde(flatten)]
    pub constraint: Constraint3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Measure3 {
    Length {
        line: CurveId,
    },
    Distance {
        a: PointId,
        b: PointId,
    },
    /// Between two lines, in degrees.
    Angle {
        a: CurveId,
        b: CurveId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension3 {
    pub id: DimensionId,
    #[serde(flatten)]
    pub measure: Measure3,
    pub value: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sketch3 {
    #[serde(default)]
    pub points: Vec<Point3>,
    #[serde(default)]
    pub curves: Vec<Curve3>,
    #[serde(default)]
    pub constraints: Vec<Constrained3>,
    #[serde(default)]
    pub dimensions: Vec<Dimension3>,
    #[serde(default)]
    pub next: u32,
}

/// The outcome of [`Sketch3::solve`].
#[derive(Clone, Debug, PartialEq)]
pub struct Solved3 {
    pub status: Status,
    pub dof: usize,
    pub free_points: Vec<PointId>,
    pub conflicting_constraints: Vec<ConstraintId>,
    pub conflicting_dimensions: Vec<DimensionId>,
}

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

type Function = Box<dyn Fn(&[f64]) -> f64 + Send + Sync>;

struct Eq3 {
    vars: Vec<usize>,
    f: Function,
}

impl shapeit_solver::Equation for Eq3 {
    fn vars(&self) -> &[usize] {
        &self.vars
    }
    fn eval(&self, x: &[f64]) -> f64 {
        (self.f)(x)
    }
}

#[derive(Clone, Copy)]
struct P3(usize);

impl P3 {
    fn at(self, x: &[f64]) -> V3 {
        [x[self.0], x[self.0 + 1], x[self.0 + 2]]
    }
    fn vars(self) -> Vec<usize> {
        vec![self.0, self.0 + 1, self.0 + 2]
    }
}

impl Sketch3 {
    fn take_id(&mut self) -> u32 {
        let id = self.next.max(1);
        self.next = id + 1;
        id
    }

    pub fn at(&self, id: PointId) -> V3 {
        self.points
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.at)
            .unwrap_or_default()
    }

    pub fn curve(&self, id: CurveId) -> Option<&Curve3> {
        self.curves.iter().find(|c| c.id == id)
    }

    pub fn add_point(&mut self, at: V3) -> PointId {
        let id = PointId(self.take_id());
        self.points.push(Point3 { id, at });
        id
    }

    pub fn add_curve(&mut self, geometry: Geometry3) -> Result<CurveId, SketchError> {
        for p in geometry.points() {
            if !self.points.iter().any(|q| q.id == p) {
                return Err(SketchError::Unknown(p.to_string()));
            }
        }
        if let Geometry3::Spline { points } = &geometry
            && points.len() < 2
        {
            return Err(SketchError::Unsuitable {
                what: "spline",
                to: format!("{} points", points.len()),
            });
        }
        let id = CurveId(self.take_id());
        self.curves.push(Curve3 {
            id,
            geometry,
            construction: false,
        });
        Ok(id)
    }

    /// A chain of lines through the points, each sharing its end with the
    /// next one's start.
    pub fn add_polyline(&mut self, points: &[V3]) -> Result<Vec<CurveId>, SketchError> {
        let ids: Vec<PointId> = points.iter().map(|p| self.add_point(*p)).collect();
        ids.windows(2)
            .map(|w| self.add_curve(Geometry3::Line { a: w[0], b: w[1] }))
            .collect()
    }

    fn is_line(&self, id: CurveId) -> Result<(PointId, PointId), SketchError> {
        match self.curve(id).map(|c| &c.geometry) {
            Some(Geometry3::Line { a, b }) => Ok((*a, *b)),
            Some(_) => Err(SketchError::Unsuitable {
                what: "line constraint",
                to: id.to_string(),
            }),
            None => Err(SketchError::Unknown(id.to_string())),
        }
    }

    pub fn add_constraint(&mut self, constraint: Constraint3) -> Result<ConstraintId, SketchError> {
        match &constraint {
            Constraint3::AlongAxis { line, .. } => {
                self.is_line(*line)?;
            }
            Constraint3::Parallel { a, b } | Constraint3::Perpendicular { a, b } => {
                self.is_line(*a)?;
                self.is_line(*b)?;
            }
            Constraint3::Coincident { a, b } => {
                for p in [a, b] {
                    if !self.points.iter().any(|q| q.id == *p) {
                        return Err(SketchError::Unknown(p.to_string()));
                    }
                }
            }
            Constraint3::Fix { point, .. } => {
                if !self.points.iter().any(|q| q.id == *point) {
                    return Err(SketchError::Unknown(point.to_string()));
                }
            }
        }
        let id = ConstraintId(self.take_id());
        self.constraints.push(Constrained3 { id, constraint });
        Ok(id)
    }

    pub fn add_dimension(
        &mut self,
        measure: Measure3,
        value: f64,
    ) -> Result<DimensionId, SketchError> {
        match &measure {
            Measure3::Length { line } => {
                self.is_line(*line)?;
            }
            Measure3::Angle { a, b } => {
                self.is_line(*a)?;
                self.is_line(*b)?;
            }
            Measure3::Distance { .. } => {}
        }
        let fits = match measure {
            Measure3::Angle { .. } => value > 0.0 && value < 180.0,
            _ => value > 0.0,
        };
        if !(fits && value.is_finite()) {
            return Err(SketchError::BadValue(value.to_string()));
        }
        let id = DimensionId(self.take_id());
        self.dimensions.push(Dimension3 { id, measure, value });
        Ok(id)
    }

    /// Moves the points to satisfy every constraint and dimension.
    pub fn solve(&mut self) -> Solved3 {
        let mut x = Vec::new();
        let mut index = std::collections::HashMap::new();
        for p in &self.points {
            index.insert(p.id, P3(x.len()));
            x.extend(p.at);
        }
        let p = |id: PointId| index.get(&id).copied();
        let line = |id: CurveId| match self.curve(id).map(|c| &c.geometry) {
            Some(Geometry3::Line { a, b }) => Some((p(*a)?, p(*b)?)),
            _ => None,
        };
        let mut eqs: Vec<Eq3> = Vec::new();
        let mut sources: Vec<Option<Result<ConstraintId, DimensionId>>> = Vec::new();
        let mut push = |eqs: &mut Vec<Eq3>, src, vars: Vec<usize>, f: Function| {
            eqs.push(Eq3 { vars, f });
            sources.push(src);
        };
        for k in &self.constraints {
            let src = Some(Ok(k.id));
            match &k.constraint {
                Constraint3::Coincident { a, b } => {
                    if let (Some(a), Some(b)) = (p(*a), p(*b)) {
                        for i in 0..3 {
                            let (u, v) = (a.0 + i, b.0 + i);
                            push(&mut eqs, src, vec![u, v], Box::new(move |x| x[u] - x[v]));
                        }
                    }
                }
                Constraint3::AlongAxis { line: l, axis } => {
                    if let Some((a, b)) = line(*l) {
                        let keep = match axis {
                            Axis::X => 0,
                            Axis::Y => 1,
                            Axis::Z => 2,
                        };
                        for i in (0..3).filter(|i| *i != keep) {
                            let (u, v) = (a.0 + i, b.0 + i);
                            push(&mut eqs, src, vec![u, v], Box::new(move |x| x[u] - x[v]));
                        }
                    }
                }
                Constraint3::Parallel { a, b } => {
                    if let (Some((a0, a1)), Some((b0, b1))) = (line(*a), line(*b)) {
                        // The cross product's three parts; one of them
                        // repeats the others, which the solver counts as redundant.
                        let vars = [a0.vars(), a1.vars(), b0.vars(), b1.vars()].concat();
                        for i in 0..3 {
                            push(
                                &mut eqs,
                                src,
                                vars.clone(),
                                Box::new(move |x| {
                                    let (da, db) =
                                        (sub(a1.at(x), a0.at(x)), sub(b1.at(x), b0.at(x)));
                                    cross(da, db)[i] / (len(da) * len(db)).max(1e-12)
                                }),
                            );
                        }
                    }
                }
                Constraint3::Perpendicular { a, b } => {
                    if let (Some((a0, a1)), Some((b0, b1))) = (line(*a), line(*b)) {
                        let vars = [a0.vars(), a1.vars(), b0.vars(), b1.vars()].concat();
                        push(
                            &mut eqs,
                            src,
                            vars,
                            Box::new(move |x| {
                                let (da, db) = (sub(a1.at(x), a0.at(x)), sub(b1.at(x), b0.at(x)));
                                dot(da, db) / (len(da) * len(db)).max(1e-12)
                            }),
                        );
                    }
                }
                Constraint3::Fix { point, at } => {
                    if let Some(q) = p(*point) {
                        let at = *at;
                        for (i, value) in at.into_iter().enumerate() {
                            let u = q.0 + i;
                            push(&mut eqs, src, vec![u], Box::new(move |x| x[u] - value));
                        }
                    }
                }
            }
        }
        for d in &self.dimensions {
            let src = Some(Err(d.id));
            let value = d.value;
            match d.measure {
                Measure3::Length { line: l } => {
                    if let Some((a, b)) = line(l) {
                        push(
                            &mut eqs,
                            src,
                            [a.vars(), b.vars()].concat(),
                            Box::new(move |x| len(sub(b.at(x), a.at(x))) - value),
                        );
                    }
                }
                Measure3::Distance { a, b } => {
                    if let (Some(a), Some(b)) = (p(a), p(b)) {
                        push(
                            &mut eqs,
                            src,
                            [a.vars(), b.vars()].concat(),
                            Box::new(move |x| len(sub(b.at(x), a.at(x))) - value),
                        );
                    }
                }
                Measure3::Angle { a, b } => {
                    if let (Some((a0, a1)), Some((b0, b1))) = (line(a), line(b)) {
                        let target = value.to_radians();
                        push(
                            &mut eqs,
                            src,
                            [a0.vars(), a1.vars(), b0.vars(), b1.vars()].concat(),
                            Box::new(move |x| {
                                let (da, db) = (sub(a1.at(x), a0.at(x)), sub(b1.at(x), b0.at(x)));
                                10.0 * (len(cross(da, db)).atan2(dot(da, db)) - target)
                            }),
                        );
                    }
                }
            }
        }
        let refs: Vec<&dyn shapeit_solver::Equation> = eqs.iter().map(|e| e as _).collect();
        let solution = shapeit_solver::solve(&x, &refs, shapeit_solver::Options::default());
        for pt in &mut self.points {
            if let Some(q) = index.get(&pt.id) {
                pt.at = q.at(&solution.x);
            }
        }
        let free_points = self
            .points
            .iter()
            .filter(|pt| {
                index
                    .get(&pt.id)
                    .is_some_and(|q| (0..3).any(|i| solution.free[q.0 + i]))
            })
            .map(|pt| pt.id)
            .collect();
        let mut conflicting_constraints = Vec::new();
        let mut conflicting_dimensions = Vec::new();
        for &i in &solution.conflicting {
            match sources.get(i) {
                Some(Some(Ok(k))) => conflicting_constraints.push(*k),
                Some(Some(Err(d))) => conflicting_dimensions.push(*d),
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
        Solved3 {
            status,
            dof: solution.dof,
            free_points,
            conflicting_constraints,
            conflicting_dimensions,
        }
    }

    /// Points along a curve, for drawing it and for what follows it.
    pub fn polyline(&self, id: CurveId) -> Vec<V3> {
        let Some(curve) = self.curve(id) else {
            return Vec::new();
        };
        match &curve.geometry {
            Geometry3::Line { a, b } => vec![self.at(*a), self.at(*b)],
            Geometry3::Arc {
                start,
                through,
                end,
            } => arc_points(self.at(*start), self.at(*through), self.at(*end), 48),
            Geometry3::Spline { points } => {
                let pts: Vec<V3> = points.iter().map(|p| self.at(*p)).collect();
                catmull_rom(&pts, 16)
            }
        }
    }
}

/// Points on the arc from `a` through `m` to `c`; a straight line if the
/// three are on one.
pub fn arc_points(a: V3, m: V3, c: V3, n: usize) -> Vec<V3> {
    let (u, v) = (sub(m, a), sub(c, a));
    let w = cross(u, v);
    let ww = dot(w, w);
    if ww < 1e-18 {
        return vec![a, c];
    }
    // Circumcentre of the triangle.
    let t1 = cross(w, u);
    let t2 = cross(v, w);
    let k = 0.5 / ww;
    let center: V3 = std::array::from_fn(|i| a[i] + k * (dot(v, v) * t1[i] + dot(u, u) * t2[i]));
    let r = len(sub(a, center));
    let e1 = sub(a, center).map(|x| x / r);
    let wl = ww.sqrt();
    let normal = w.map(|x| x / wl);
    let e2 = cross(normal, e1);
    let angle = |p: V3| {
        let d = sub(p, center);
        dot(d, e2)
            .atan2(dot(d, e1))
            .rem_euclid(std::f64::consts::TAU)
    };
    let sweep = angle(c);
    (0..=n)
        .map(|i| {
            let t = sweep * i as f64 / n as f64;
            std::array::from_fn(|k| center[k] + r * (t.cos() * e1[k] + t.sin() * e2[k]))
        })
        .collect()
}

fn catmull_rom(pts: &[V3], steps: usize) -> Vec<V3> {
    let n = pts.len();
    if n < 2 {
        return pts.to_vec();
    }
    let get = |i: isize| pts[i.clamp(0, n as isize - 1) as usize];
    let mut out = Vec::new();
    for i in 0..(n - 1) as isize {
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            out.push(std::array::from_fn(|k| {
                0.5 * (2.0 * p1[k]
                    + (-p0[k] + p2[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3)
            }));
        }
    }
    out.push(pts[n - 1]);
    out
}
