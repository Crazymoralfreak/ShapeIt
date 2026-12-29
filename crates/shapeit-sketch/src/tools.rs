//! Drawing tools that make several curves at once, held as a person
//! would expect (FR 4.1.2): rectangles stay rectangles, polygons regular.

use std::f64::consts::TAU;

use crate::model::*;
use crate::snap::{Direction, implied_direction};
use crate::{Sketch, SketchError};

/// Where a drawn curve starts or ends: a point of the sketch, or a new one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Existing(PointId),
    New([f64; 2]),
}

impl Sketch {
    fn end(&mut self, end: End) -> Result<PointId, SketchError> {
        match end {
            End::Existing(id) => self
                .point(id)
                .map(|p| p.id)
                .ok_or_else(|| SketchError::Unknown(id.to_string())),
            End::New(at) => Ok(self.add_point(at)),
        }
    }

    /// A line; drawn within 2° of level or upright it is held so.
    pub fn draw_line(&mut self, a: End, b: End, infer: bool) -> Result<CurveId, SketchError> {
        let (a, b) = (self.end(a)?, self.end(b)?);
        if a == b {
            return Err(SketchError::Unsuitable {
                what: "line",
                to: "one point".into(),
            });
        }
        let line = self.add_curve(Geometry::Line { a, b })?;
        if infer {
            match implied_direction(self.at(a), self.at(b), 2.0) {
                Some(Direction::Horizontal) => {
                    self.add_constraint(Constraint::Horizontal { line })?;
                }
                Some(Direction::Vertical) => {
                    self.add_constraint(Constraint::Vertical { line })?;
                }
                None => {}
            }
        }
        Ok(line)
    }

    /// A rectangle by two corners: four lines, two level and two upright.
    pub fn draw_rectangle(
        &mut self,
        a: [f64; 2],
        b: [f64; 2],
    ) -> Result<Vec<CurveId>, SketchError> {
        if (a[0] - b[0]).abs() < 1e-9 || (a[1] - b[1]).abs() < 1e-9 {
            return Err(SketchError::BadValue("0".into()));
        }
        let corners = [a, [b[0], a[1]], b, [a[0], b[1]]].map(|p| self.add_point(p));
        let mut lines = Vec::new();
        for i in 0..4 {
            lines.push(self.add_curve(Geometry::Line {
                a: corners[i],
                b: corners[(i + 1) % 4],
            })?);
        }
        for (i, &line) in lines.iter().enumerate() {
            let c = if i % 2 == 0 {
                Constraint::Horizontal { line }
            } else {
                Constraint::Vertical { line }
            };
            self.add_constraint(c)?;
        }
        Ok(lines)
    }

    /// A rectangle around a centre: its diagonals (construction) meet there.
    pub fn draw_center_rectangle(
        &mut self,
        center: [f64; 2],
        corner: [f64; 2],
    ) -> Result<Vec<CurveId>, SketchError> {
        let other = [2.0 * center[0] - corner[0], 2.0 * center[1] - corner[1]];
        let lines = self.draw_rectangle(other, corner)?;
        let corners: Vec<PointId> = lines
            .iter()
            .filter_map(|l| match self.curve(*l).map(|c| &c.geometry) {
                Some(Geometry::Line { a, .. }) => Some(*a),
                _ => None,
            })
            .collect();
        let middle = self.add_point(center);
        let diagonal = self.add_curve(Geometry::Line {
            a: corners[0],
            b: corners[2],
        })?;
        self.set_construction(diagonal, true);
        self.add_constraint(Constraint::Midpoint {
            point: middle,
            line: diagonal,
        })?;
        Ok(lines)
    }

    /// A rectangle with its corners rounded to `radius`.
    pub fn draw_rounded_rectangle(
        &mut self,
        a: [f64; 2],
        b: [f64; 2],
        radius: f64,
    ) -> Result<Vec<CurveId>, SketchError> {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        if !(radius > 0.0 && 2.0 * radius < (x1 - x0).min(y1 - y0)) {
            return Err(SketchError::BadValue(radius.to_string()));
        }
        let r = radius;
        // Counter-clockwise from the bottom edge.
        let p = |s: &mut Sketch, at: [f64; 2]| s.add_point(at);
        let b0 = p(self, [x0 + r, y0]);
        let b1 = p(self, [x1 - r, y0]);
        let r0 = p(self, [x1, y0 + r]);
        let r1 = p(self, [x1, y1 - r]);
        let t0 = p(self, [x1 - r, y1]);
        let t1 = p(self, [x0 + r, y1]);
        let l0 = p(self, [x0, y1 - r]);
        let l1 = p(self, [x0, y0 + r]);
        let centers = [
            [x1 - r, y0 + r],
            [x1 - r, y1 - r],
            [x0 + r, y1 - r],
            [x0 + r, y0 + r],
        ]
        .map(|c| self.add_point(c));
        let bottom = self.add_curve(Geometry::Line { a: b0, b: b1 })?;
        let right = self.add_curve(Geometry::Line { a: r0, b: r1 })?;
        let top = self.add_curve(Geometry::Line { a: t0, b: t1 })?;
        let left = self.add_curve(Geometry::Line { a: l0, b: l1 })?;
        let arcs = [
            (centers[0], b1, r0),
            (centers[1], r1, t0),
            (centers[2], t1, l0),
            (centers[3], l1, b0),
        ]
        .map(|(center, start, end)| self.add_curve(Geometry::Arc { center, start, end }));
        let arcs: Vec<CurveId> = arcs.into_iter().collect::<Result<_, _>>()?;
        self.add_constraint(Constraint::Horizontal { line: bottom })?;
        self.add_constraint(Constraint::Horizontal { line: top })?;
        self.add_constraint(Constraint::Vertical { line: right })?;
        self.add_constraint(Constraint::Vertical { line: left })?;
        let sides = [bottom, right, top, left];
        for (i, &arc) in arcs.iter().enumerate() {
            self.add_constraint(Constraint::Tangent {
                a: sides[i],
                b: arc,
            })?;
            self.add_constraint(Constraint::Tangent {
                a: sides[(i + 1) % 4],
                b: arc,
            })?;
            if i > 0 {
                self.add_constraint(Constraint::Equal { a: arcs[0], b: arc })?;
            }
        }
        Ok([sides.to_vec(), arcs].concat())
    }

    /// A regular polygon around `center` with a corner at `corner`.
    pub fn draw_polygon(
        &mut self,
        center: [f64; 2],
        corner: [f64; 2],
        sides: usize,
    ) -> Result<Vec<CurveId>, SketchError> {
        if !(3..=64).contains(&sides) {
            return Err(SketchError::BadValue(sides.to_string()));
        }
        let r = (corner[0] - center[0]).hypot(corner[1] - center[1]);
        if r < 1e-9 {
            return Err(SketchError::BadValue("0".into()));
        }
        let a0 = (corner[1] - center[1]).atan2(corner[0] - center[0]);
        let corners: Vec<PointId> = (0..sides)
            .map(|i| {
                let a = a0 + TAU * i as f64 / sides as f64;
                self.add_point([center[0] + r * a.cos(), center[1] + r * a.sin()])
            })
            .collect();
        let mut lines = Vec::new();
        for i in 0..sides {
            lines.push(self.add_curve(Geometry::Line {
                a: corners[i],
                b: corners[(i + 1) % sides],
            })?);
        }
        let circle = self.add_circle(center, r)?;
        self.set_construction(circle, true);
        for &c in &corners {
            self.add_constraint(Constraint::OnCurve {
                point: c,
                curve: circle,
            })?;
        }
        for &line in &lines[1..] {
            self.add_constraint(Constraint::Equal {
                a: lines[0],
                b: line,
            })?;
        }
        Ok(lines)
    }

    /// A circle through three points.
    pub fn draw_circle_3(
        &mut self,
        a: [f64; 2],
        b: [f64; 2],
        c: [f64; 2],
    ) -> Result<CurveId, SketchError> {
        let (center, r) = circumcircle(a, b, c).ok_or_else(|| SketchError::Unsuitable {
            what: "circle",
            to: "three points on a line".into(),
        })?;
        self.add_circle(center, r)
    }

    /// An arc from `a` through `through` to `b`.
    pub fn draw_arc_3(
        &mut self,
        a: End,
        through: [f64; 2],
        b: End,
    ) -> Result<CurveId, SketchError> {
        let (pa, pb) = (self.end(a)?, self.end(b)?);
        let (a, b) = (self.at(pa), self.at(pb));
        let (center, _) = circumcircle(a, through, b).ok_or_else(|| SketchError::Unsuitable {
            what: "arc",
            to: "three points on a line".into(),
        })?;
        // Counter-clockwise from a to b passes `through`, or it runs the
        // other way round.
        let angle = |p: [f64; 2]| (p[1] - center[1]).atan2(p[0] - center[0]);
        let ccw =
            (angle(through) - angle(a)).rem_euclid(TAU) < (angle(b) - angle(a)).rem_euclid(TAU);
        let center = self.add_point(center);
        let (start, end) = if ccw { (pa, pb) } else { (pb, pa) };
        self.add_curve(Geometry::Arc { center, start, end })
    }

    /// An arc that leaves the end `from` of a line or arc along it, to `to`.
    pub fn draw_tangent_arc(
        &mut self,
        after: CurveId,
        from: PointId,
        to: [f64; 2],
    ) -> Result<CurveId, SketchError> {
        let curve = self.need_curve(after)?.clone();
        let p = self.at(from);
        // The direction the chain runs in at `from`.
        let direction = match curve.geometry {
            Geometry::Line { a, b } => {
                let (pa, pb) = (self.at(a), self.at(b));
                if b == from {
                    [pb[0] - pa[0], pb[1] - pa[1]]
                } else {
                    [pa[0] - pb[0], pa[1] - pb[1]]
                }
            }
            Geometry::Arc { center, start, end } => {
                let c = self.at(center);
                let r = [p[0] - c[0], p[1] - c[1]];
                if end == from {
                    [-r[1], r[0]]
                } else if start == from {
                    [r[1], -r[0]]
                } else {
                    return Err(SketchError::Unsuitable {
                        what: "tangent arc",
                        to: from.to_string(),
                    });
                }
            }
            _ => {
                return Err(SketchError::Unsuitable {
                    what: "tangent arc",
                    to: after.to_string(),
                });
            }
        };
        let len = direction[0].hypot(direction[1]);
        let t = [direction[0] / len, direction[1] / len];
        // The centre is on the normal at `from`, equally far from both ends.
        let n = [-t[1], t[0]];
        let d = [to[0] - p[0], to[1] - p[1]];
        let dn = d[0] * n[0] + d[1] * n[1];
        if dn.abs() < 1e-9 {
            return self.draw_line(End::Existing(from), End::New(to), false);
        }
        let k = (d[0] * d[0] + d[1] * d[1]) / (2.0 * dn);
        let center = [p[0] + k * n[0], p[1] + k * n[1]];
        let c = self.add_point(center);
        let end = self.add_point(to);
        // Turning left (k > 0) the arc runs counter-clockwise from `from`.
        let arc = if k > 0.0 {
            self.add_curve(Geometry::Arc {
                center: c,
                start: from,
                end,
            })?
        } else {
            self.add_curve(Geometry::Arc {
                center: c,
                start: end,
                end: from,
            })?
        };
        self.add_constraint(Constraint::Tangent { a: after, b: arc })?;
        Ok(arc)
    }

    /// An ellipse around `center` with its major axis to `major`.
    pub fn draw_ellipse(
        &mut self,
        center: [f64; 2],
        major: [f64; 2],
        minor: f64,
    ) -> Result<CurveId, SketchError> {
        let (c, m) = (self.add_point(center), self.add_point(major));
        self.add_curve(Geometry::Ellipse {
            center: c,
            major: m,
            minor,
        })
    }

    pub fn draw_spline(
        &mut self,
        points: &[[f64; 2]],
        spline: SplineKind,
        closed: bool,
    ) -> Result<CurveId, SketchError> {
        let points: Vec<PointId> = points.iter().map(|p| self.add_point(*p)).collect();
        self.add_curve(Geometry::Spline {
            points,
            spline,
            closed,
        })
    }

    /// A point on its own.
    pub fn draw_point(&mut self, at: [f64; 2]) -> CurveId {
        let point = self.add_point(at);
        self.push_point_curve(point)
    }

    fn push_point_curve(&mut self, point: PointId) -> CurveId {
        match self.add_curve(Geometry::Point { point }) {
            Ok(id) => id,
            Err(_) => CurveId(0),
        }
    }

    pub fn set_construction(&mut self, curve: CurveId, construction: bool) {
        if let Some(c) = self.curves.iter_mut().find(|c| c.id == curve) {
            c.construction = construction;
        }
    }
}

/// The circle through three points, if they are not on a line.
pub fn circumcircle(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    let scale = [a, b, c]
        .iter()
        .map(|p| p[0].abs().max(p[1].abs()))
        .fold(1.0, f64::max);
    if d.abs() < 1e-12 * scale * scale {
        return None;
    }
    let sq = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
    let ux = (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d;
    let uy = (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d;
    let r = (a[0] - ux).hypot(a[1] - uy);
    Some(([ux, uy], r))
}
