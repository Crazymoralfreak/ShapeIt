//! A sketch as equations for the solver.

use std::collections::HashMap;

use crate::Sketch;
use crate::model::*;

/// Where each unknown of the sketch is in the solver's vector.
pub(crate) struct Vars {
    pub values: Vec<f64>,
    points: HashMap<PointId, [usize; 2]>,
    /// The radius of a circle, the minor semi-axis of an ellipse.
    scalars: HashMap<CurveId, usize>,
}

impl Vars {
    pub fn of(sketch: &Sketch) -> Self {
        let mut values = Vec::new();
        let mut points = HashMap::new();
        for p in &sketch.points {
            points.insert(p.id, [values.len(), values.len() + 1]);
            values.extend(p.at);
        }
        let mut scalars = HashMap::new();
        for c in &sketch.curves {
            let scalar = match c.geometry {
                Geometry::Circle { radius, .. } => Some(radius),
                Geometry::Ellipse { minor, .. } => Some(minor),
                _ => None,
            };
            if let Some(s) = scalar {
                scalars.insert(c.id, values.len());
                values.push(s);
            }
        }
        Self {
            values,
            points,
            scalars,
        }
    }

    pub fn point(&self, id: PointId) -> Option<[usize; 2]> {
        self.points.get(&id).copied()
    }

    pub fn scalar(&self, id: CurveId) -> Option<usize> {
        self.scalars.get(&id).copied()
    }

    pub fn write_back(&self, sketch: &mut Sketch, x: &[f64]) {
        for p in &mut sketch.points {
            if let Some([i, j]) = self.point(p.id) {
                p.at = [x[i], x[j]];
            }
        }
        for c in &mut sketch.curves {
            if let Some(i) = self.scalar(c.id) {
                match &mut c.geometry {
                    Geometry::Circle { radius, .. } => *radius = x[i].abs(),
                    Geometry::Ellipse { minor, .. } => *minor = x[i].abs(),
                    _ => {}
                }
            }
        }
    }
}

/// What an equation came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Geometry,
    Constraint(ConstraintId),
    Dimension(DimensionId),
    Pull,
}

type Function = Box<dyn Fn(&[f64]) -> f64 + Send + Sync>;

pub(crate) struct Eq {
    vars: Vec<usize>,
    weight: f64,
    f: Function,
}

impl shapeit_solver::Equation for Eq {
    fn vars(&self) -> &[usize] {
        &self.vars
    }
    fn eval(&self, x: &[f64]) -> f64 {
        (self.f)(x)
    }
    fn weight(&self) -> f64 {
        self.weight
    }
}

/// A point's unknowns, read from a vector.
#[derive(Clone, Copy)]
struct P([usize; 2]);

impl P {
    fn at(self, x: &[f64]) -> [f64; 2] {
        [x[self.0[0]], x[self.0[1]]]
    }
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}
fn sign(v: f64) -> f64 {
    if v < 0.0 { -1.0 } else { 1.0 }
}

/// How the unknowns of a curve are read.
#[derive(Clone)]
enum Shape {
    Line(P, P),
    /// Center, and a point on the circle or the radius' unknown.
    Round(P, Radius),
    Ellipse(P, P, usize),
    Other,
}

#[derive(Clone, Copy)]
enum Radius {
    Var(usize),
    Through(P),
}

impl Radius {
    fn at(self, center: [f64; 2], x: &[f64]) -> f64 {
        match self {
            Radius::Var(i) => x[i],
            Radius::Through(p) => len(sub(p.at(x), center)),
        }
    }
    fn vars(self) -> Vec<usize> {
        match self {
            Radius::Var(i) => vec![i],
            Radius::Through(p) => p.0.to_vec(),
        }
    }
}

fn shape(sketch: &Sketch, vars: &Vars, id: CurveId) -> Option<Shape> {
    let p = |id: PointId| vars.point(id).map(P);
    let curve = sketch.curve(id)?;
    Some(match &curve.geometry {
        Geometry::Line { a, b } => Shape::Line(p(*a)?, p(*b)?),
        Geometry::Arc { center, start, .. } => {
            Shape::Round(p(*center)?, Radius::Through(p(*start)?))
        }
        Geometry::Circle { center, .. } => Shape::Round(p(*center)?, Radius::Var(vars.scalar(id)?)),
        Geometry::Ellipse { center, major, .. } => {
            Shape::Ellipse(p(*center)?, p(*major)?, vars.scalar(id)?)
        }
        _ => Shape::Other,
    })
}

pub(crate) struct System {
    pub equations: Vec<Eq>,
    pub sources: Vec<Source>,
}

impl System {
    fn push(&mut self, source: Source, vars: Vec<usize>, f: Function) {
        self.equations.push(Eq {
            vars,
            weight: if source == Source::Pull { 1e-2 } else { 1.0 },
            f,
        });
        self.sources.push(source);
    }

    pub fn build(sketch: &Sketch, vars: &Vars, pulls: &[(PointId, [f64; 2])]) -> Self {
        let mut system = System {
            equations: Vec::new(),
            sources: Vec::new(),
        };
        let x0 = &vars.values;
        // The arc's end stays on its circle.
        for curve in &sketch.curves {
            if let Geometry::Arc { center, start, end } = curve.geometry
                && let (Some(c), Some(s), Some(e)) =
                    (vars.point(center), vars.point(start), vars.point(end))
            {
                let (c, s, e) = (P(c), P(s), P(e));
                system.push(
                    Source::Geometry,
                    [c.0, s.0, e.0].concat(),
                    Box::new(move |x| len(sub(s.at(x), c.at(x))) - len(sub(e.at(x), c.at(x)))),
                );
            }
        }
        for constrained in &sketch.constraints {
            let source = Source::Constraint(constrained.id);
            constraint(
                &mut system,
                sketch,
                vars,
                x0,
                source,
                &constrained.constraint,
            );
        }
        for dimension in sketch.dimensions.iter().filter(|d| d.driving) {
            let source = Source::Dimension(dimension.id);
            if let Some((v, f)) =
                measure_equation(sketch, vars, x0, &dimension.measure, dimension.value)
            {
                system.push(source, v, f);
            }
        }
        for (point, to) in pulls {
            if let Some(p) = vars.point(*point) {
                let to = *to;
                for k in 0..2 {
                    let i = p[k];
                    system.push(Source::Pull, vec![i], Box::new(move |x| x[i] - to[k]));
                }
            }
        }
        system
    }
}

fn constraint(
    system: &mut System,
    sketch: &Sketch,
    vars: &Vars,
    x0: &[f64],
    source: Source,
    constraint: &Constraint,
) {
    let p = |id: PointId| vars.point(id).map(P);
    let s = |id: CurveId| shape(sketch, vars, id);
    match constraint {
        Constraint::Coincident { a, b } => {
            if let (Some(a), Some(b)) = (p(*a), p(*b)) {
                for k in 0..2 {
                    let (i, j) = (a.0[k], b.0[k]);
                    system.push(source, vec![i, j], Box::new(move |x| x[i] - x[j]));
                }
            }
        }
        Constraint::Horizontal { line } | Constraint::Vertical { line } => {
            let k = usize::from(matches!(constraint, Constraint::Horizontal { .. }));
            if let Some(Shape::Line(a, b)) = s(*line) {
                let (i, j) = (a.0[k], b.0[k]);
                system.push(source, vec![i, j], Box::new(move |x| x[i] - x[j]));
            }
        }
        Constraint::HorizontalPoints { a, b } | Constraint::VerticalPoints { a, b } => {
            let k = usize::from(matches!(constraint, Constraint::HorizontalPoints { .. }));
            if let (Some(a), Some(b)) = (p(*a), p(*b)) {
                let (i, j) = (a.0[k], b.0[k]);
                system.push(source, vec![i, j], Box::new(move |x| x[i] - x[j]));
            }
        }
        Constraint::Parallel { a, b } | Constraint::Perpendicular { a, b } => {
            if let (Some(Shape::Line(a0, a1)), Some(Shape::Line(b0, b1))) = (s(*a), s(*b)) {
                let parallel = matches!(constraint, Constraint::Parallel { .. });
                let v = [a0.0, a1.0, b0.0, b1.0].concat();
                system.push(
                    source,
                    v,
                    Box::new(move |x| {
                        let (da, db) = (sub(a1.at(x), a0.at(x)), sub(b1.at(x), b0.at(x)));
                        let n = (len(da) * len(db)).max(1e-12);
                        if parallel {
                            cross(da, db) / n
                        } else {
                            dot(da, db) / n
                        }
                    }),
                );
            }
        }
        Constraint::Tangent { a, b } => tangent(system, source, x0, s(*a), s(*b)),
        Constraint::Equal { a, b } => match (s(*a), s(*b)) {
            (Some(Shape::Line(a0, a1)), Some(Shape::Line(b0, b1))) => system.push(
                source,
                [a0.0, a1.0, b0.0, b1.0].concat(),
                Box::new(move |x| len(sub(a1.at(x), a0.at(x))) - len(sub(b1.at(x), b0.at(x)))),
            ),
            (Some(Shape::Round(ca, ra)), Some(Shape::Round(cb, rb))) => system.push(
                source,
                [ca.0.to_vec(), ra.vars(), cb.0.to_vec(), rb.vars()].concat(),
                Box::new(move |x| ra.at(ca.at(x), x) - rb.at(cb.at(x), x)),
            ),
            _ => {}
        },
        Constraint::Symmetric { a, b, axis } => {
            if let (Some(a), Some(b), Some(Shape::Line(l0, l1))) = (p(*a), p(*b), s(*axis)) {
                let v = [a.0, b.0, l0.0, l1.0].concat();
                system.push(
                    source,
                    v.clone(),
                    Box::new(move |x| {
                        let (pa, pb, q0, q1) = (a.at(x), b.at(x), l0.at(x), l1.at(x));
                        let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                        let d = sub(q1, q0);
                        cross(d, sub(mid, q0)) / len(d).max(1e-12)
                    }),
                );
                system.push(
                    source,
                    v,
                    Box::new(move |x| {
                        let d = sub(l1.at(x), l0.at(x));
                        dot(d, sub(b.at(x), a.at(x))) / len(d).max(1e-12)
                    }),
                );
            }
        }
        Constraint::Fix { point, at } => {
            if let Some(q) = p(*point) {
                let at = *at;
                for k in 0..2 {
                    let i = q.0[k];
                    system.push(source, vec![i], Box::new(move |x| x[i] - at[k]));
                }
            }
        }
        Constraint::Concentric { a, b } => {
            let center = |shape: Option<Shape>| match shape {
                Some(Shape::Round(c, _) | Shape::Ellipse(c, _, _)) => Some(c),
                _ => None,
            };
            if let (Some(a), Some(b)) = (center(s(*a)), center(s(*b))) {
                for k in 0..2 {
                    let (i, j) = (a.0[k], b.0[k]);
                    system.push(source, vec![i, j], Box::new(move |x| x[i] - x[j]));
                }
            }
        }
        Constraint::Midpoint { point, line } => {
            if let (Some(q), Some(Shape::Line(a, b))) = (p(*point), s(*line)) {
                for k in 0..2 {
                    let (i, j, l) = (q.0[k], a.0[k], b.0[k]);
                    system.push(
                        source,
                        vec![i, j, l],
                        Box::new(move |x| x[i] - (x[j] + x[l]) / 2.0),
                    );
                }
            }
        }
        Constraint::OnCurve { point, curve } => {
            let Some(q) = p(*point) else { return };
            match s(*curve) {
                Some(Shape::Line(a, b)) => system.push(
                    source,
                    [q.0, a.0, b.0].concat(),
                    Box::new(move |x| {
                        let d = sub(b.at(x), a.at(x));
                        cross(d, sub(q.at(x), a.at(x))) / len(d).max(1e-12)
                    }),
                ),
                Some(Shape::Round(c, r)) => system.push(
                    source,
                    [q.0.to_vec(), c.0.to_vec(), r.vars()].concat(),
                    Box::new(move |x| {
                        let center = c.at(x);
                        len(sub(q.at(x), center)) - r.at(center, x)
                    }),
                ),
                Some(Shape::Ellipse(c, m, k)) => system.push(
                    source,
                    [q.0.to_vec(), c.0.to_vec(), m.0.to_vec(), vec![k]].concat(),
                    Box::new(move |x| {
                        let center = c.at(x);
                        let axis = sub(m.at(x), center);
                        let major = len(axis).max(1e-12);
                        let u = [axis[0] / major, axis[1] / major];
                        let d = sub(q.at(x), center);
                        let (a, b) = (dot(d, u) / major, cross(u, d) / x[k].abs().max(1e-12));
                        major * (a * a + b * b - 1.0) / 2.0
                    }),
                ),
                _ => {}
            }
        }
    }
}

fn tangent(system: &mut System, source: Source, x0: &[f64], a: Option<Shape>, b: Option<Shape>) {
    match (a, b) {
        (Some(Shape::Line(l0, l1)), Some(Shape::Round(c, r)))
        | (Some(Shape::Round(c, r)), Some(Shape::Line(l0, l1))) => {
            let side = move |x: &[f64]| {
                let d = sub(l1.at(x), l0.at(x));
                cross(d, sub(c.at(x), l0.at(x))) / len(d).max(1e-12)
            };
            let s = sign(side(x0));
            system.push(
                source,
                [l0.0.to_vec(), l1.0.to_vec(), c.0.to_vec(), r.vars()].concat(),
                Box::new(move |x| s * side(x) - r.at(c.at(x), x)),
            );
        }
        (Some(Shape::Round(ca, ra)), Some(Shape::Round(cb, rb))) => {
            let (d0, r0a, r0b) = (
                len(sub(cb.at(x0), ca.at(x0))),
                ra.at(ca.at(x0), x0),
                rb.at(cb.at(x0), x0),
            );
            // Inside each other or side by side, as they are drawn.
            let inside = d0 < r0a.max(r0b);
            let s = sign(r0a - r0b);
            system.push(
                source,
                [ca.0.to_vec(), ra.vars(), cb.0.to_vec(), rb.vars()].concat(),
                Box::new(move |x| {
                    let (pa, pb) = (ca.at(x), cb.at(x));
                    let (ra, rb) = (ra.at(pa, x), rb.at(pb, x));
                    let d = len(sub(pb, pa));
                    if inside {
                        d - s * (ra - rb)
                    } else {
                        d - (ra + rb)
                    }
                }),
            );
        }
        _ => {}
    }
}

/// The equation of a driving dimension, signed as the sketch is drawn.
fn measure_equation(
    sketch: &Sketch,
    vars: &Vars,
    x0: &[f64],
    measure: &Measure,
    value: f64,
) -> Option<(Vec<usize>, Function)> {
    let p = |id: PointId| vars.point(id).map(P);
    let s = |id: CurveId| shape(sketch, vars, id);
    Some(match measure {
        Measure::Distance { a, b, along } => {
            let (a, b) = (p(*a)?, p(*b)?);
            let v = [a.0, b.0].concat();
            match along {
                Along::Aligned => (v, Box::new(move |x| len(sub(b.at(x), a.at(x))) - value)),
                Along::Horizontal | Along::Vertical => {
                    let k = usize::from(*along == Along::Vertical);
                    let s = sign(b.at(x0)[k] - a.at(x0)[k]);
                    (v, Box::new(move |x| s * (b.at(x)[k] - a.at(x)[k]) - value))
                }
            }
        }
        Measure::PointLine { point, line } => {
            let q = p(*point)?;
            let Some(Shape::Line(a, b)) = s(*line) else {
                return None;
            };
            let side = move |x: &[f64]| {
                let d = sub(b.at(x), a.at(x));
                cross(d, sub(q.at(x), a.at(x))) / len(d).max(1e-12)
            };
            let s = sign(side(x0));
            (
                [q.0, a.0, b.0].concat(),
                Box::new(move |x| s * side(x) - value),
            )
        }
        Measure::Length { line } => {
            let Some(Shape::Line(a, b)) = s(*line) else {
                return None;
            };
            (
                [a.0, b.0].concat(),
                Box::new(move |x| len(sub(b.at(x), a.at(x))) - value),
            )
        }
        Measure::Angle { a, b } => {
            let (Some(Shape::Line(a0, a1)), Some(Shape::Line(b0, b1))) = (s(*a), s(*b)) else {
                return None;
            };
            let angle = move |x: &[f64]| {
                let (da, db) = (sub(a1.at(x), a0.at(x)), sub(b1.at(x), b0.at(x)));
                cross(da, db).atan2(dot(da, db))
            };
            let s = sign(angle(x0));
            let target = value.to_radians();
            // Scaled to millimetres at a 10 mm arm, so angles and lengths
            // weigh alike.
            (
                [a0.0, a1.0, b0.0, b1.0].concat(),
                Box::new(move |x| 10.0 * (s * angle(x) - target)),
            )
        }
        Measure::Radius { curve } | Measure::Diameter { curve } => {
            let Some(Shape::Round(c, r)) = s(*curve) else {
                return None;
            };
            let factor = if matches!(measure, Measure::Diameter { .. }) {
                2.0
            } else {
                1.0
            };
            (
                [c.0.to_vec(), r.vars()].concat(),
                Box::new(move |x| factor * r.at(c.at(x), x) - value),
            )
        }
    })
}

/// What a measure reads at `x`: a positive length, or degrees.
pub(crate) fn measure(sketch: &Sketch, vars: &Vars, measure: &Measure, x: &[f64]) -> f64 {
    match measure_equation(sketch, vars, x, measure, 0.0) {
        Some((_, f)) => {
            let v = f(x);
            if matches!(measure, Measure::Angle { .. }) {
                (v / 10.0).to_degrees().abs()
            } else {
                v.abs()
            }
        }
        None => 0.0,
    }
}
