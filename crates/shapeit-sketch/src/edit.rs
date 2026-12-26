//! Editing what is drawn: move, rotate, copy, mirror, patterns, trim,
//! offset, rounding a corner, projecting edges.

use std::collections::HashMap;
use std::f64::consts::TAU;

use crate::model::*;
use crate::regions::{Segment, intersections, segments_of};
use crate::{Sketch, SketchError};

impl Sketch {
    /// The points the curves are made of, each once.
    pub fn points_of(&self, curves: &[CurveId]) -> Vec<PointId> {
        let mut out = Vec::new();
        for c in curves {
            if let Some(curve) = self.curve(*c) {
                for p in curve.geometry.points() {
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
        out
    }

    /// Moves points by `delta`; fixed points move with them.
    pub fn translate(&mut self, points: &[PointId], delta: [f64; 2]) {
        self.transform(points, |p| [p[0] + delta[0], p[1] + delta[1]]);
    }

    /// Turns points by `degrees` around `about`.
    pub fn rotate(&mut self, points: &[PointId], about: [f64; 2], degrees: f64) {
        let (s, c) = degrees.to_radians().sin_cos();
        self.transform(points, |p| {
            let d = [p[0] - about[0], p[1] - about[1]];
            [
                about[0] + c * d[0] - s * d[1],
                about[1] + s * d[0] + c * d[1],
            ]
        });
    }

    /// Moves, turns and scales whole curves about `about`. Sizes of what
    /// is scaled are scaled with it; lines turned off level stop being
    /// held level or upright.
    pub fn transform_curves(
        &mut self,
        curves: &[CurveId],
        by: [f64; 2],
        degrees: f64,
        factor: f64,
        about: Option<[f64; 2]>,
    ) -> Result<(), SketchError> {
        for c in curves {
            self.need_curve(*c)?;
        }
        if curves.is_empty()
            || ![by[0], by[1], degrees, factor]
                .iter()
                .all(|v| v.is_finite())
            || !(1e-4..=1e4).contains(&factor)
        {
            return Err(SketchError::BadValue(
                "a move, turn or scale by nothing finite, or of no curves".to_owned(),
            ));
        }
        let points = self.points_of(curves);
        let about = about.unwrap_or_else(|| {
            let mut min = [f64::INFINITY; 2];
            let mut max = [f64::NEG_INFINITY; 2];
            for p in &points {
                let at = self.at(*p);
                for i in 0..2 {
                    min[i] = min[i].min(at[i]);
                    max[i] = max[i].max(at[i]);
                }
            }
            [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0]
        });
        let (s, c) = degrees.to_radians().sin_cos();
        self.transform(&points, |p| {
            let d = [(p[0] - about[0]) * factor, (p[1] - about[1]) * factor];
            [
                about[0] + c * d[0] - s * d[1] + by[0],
                about[1] + s * d[0] + c * d[1] + by[1],
            ]
        });
        for curve in self.curves.iter_mut().filter(|k| curves.contains(&k.id)) {
            match &mut curve.geometry {
                Geometry::Circle { radius, .. } => *radius *= factor,
                Geometry::Ellipse { minor, .. } => *minor *= factor,
                _ => {}
            }
        }
        let turned = (degrees.rem_euclid(180.0)).min(180.0 - degrees.rem_euclid(180.0)) > 1e-9;
        if turned {
            self.constraints.retain(|k| match &k.constraint {
                Constraint::Horizontal { line } | Constraint::Vertical { line } => {
                    !curves.contains(line)
                }
                Constraint::HorizontalPoints { a, b } | Constraint::VerticalPoints { a, b } => {
                    !(points.contains(a) && points.contains(b))
                }
                _ => true,
            });
        }
        if (factor - 1.0).abs() > 1e-12 {
            for d in &mut self.dimensions {
                let inside = match d.measure {
                    Measure::Distance { a, b, .. } => points.contains(&a) && points.contains(&b),
                    Measure::PointLine { point, line } => {
                        points.contains(&point) && curves.contains(&line)
                    }
                    Measure::Length { line } => curves.contains(&line),
                    Measure::Radius { curve } | Measure::Diameter { curve } => {
                        curves.contains(&curve)
                    }
                    Measure::Angle { .. } => false,
                };
                if inside {
                    d.value *= factor;
                    d.expression = None;
                }
            }
        }
        Ok(())
    }

    fn transform(&mut self, points: &[PointId], f: impl Fn([f64; 2]) -> [f64; 2]) {
        for p in &mut self.points {
            if points.contains(&p.id) {
                p.at = f(p.at);
            }
        }
        for k in &mut self.constraints {
            if let Constraint::Fix { point, at } = &mut k.constraint
                && points.contains(point)
            {
                *at = f(*at);
            }
        }
    }

    /// Copies curves through `f`; the copies share points as the
    /// originals do. Returns the new curves, in order, and the point map.
    pub fn copy_curves(
        &mut self,
        curves: &[CurveId],
        f: impl Fn([f64; 2]) -> [f64; 2],
        flips: bool,
    ) -> Result<(Vec<CurveId>, HashMap<PointId, PointId>), SketchError> {
        let mut map = HashMap::new();
        for p in self.points_of(curves) {
            let at = f(self.at(p));
            map.insert(p, self.add_point(at));
        }
        let mut made = Vec::new();
        for c in curves {
            let curve = self.need_curve(*c)?.clone();
            let m = |p: &PointId| map.get(p).copied().unwrap_or(*p);
            let geometry = match curve.geometry {
                Geometry::Line { a, b } => Geometry::Line { a: m(&a), b: m(&b) },
                // A mirror turns counter-clockwise into clockwise.
                Geometry::Arc { center, start, end } if flips => Geometry::Arc {
                    center: m(&center),
                    start: m(&end),
                    end: m(&start),
                },
                Geometry::Arc { center, start, end } => Geometry::Arc {
                    center: m(&center),
                    start: m(&start),
                    end: m(&end),
                },
                Geometry::Circle { center, radius } => Geometry::Circle {
                    center: m(&center),
                    radius,
                },
                Geometry::Ellipse {
                    center,
                    major,
                    minor,
                } => Geometry::Ellipse {
                    center: m(&center),
                    major: m(&major),
                    minor,
                },
                Geometry::Spline {
                    points,
                    spline,
                    closed,
                } => Geometry::Spline {
                    points: points.iter().map(m).collect(),
                    spline,
                    closed,
                },
                Geometry::Point { point } => Geometry::Point { point: m(&point) },
            };
            let id = self.add_curve(geometry)?;
            self.set_construction(id, curve.construction);
            made.push(id);
        }
        Ok((made, map))
    }

    /// Mirrors curves across the line `axis`; each copied point is held
    /// symmetric to its original.
    pub fn mirror(
        &mut self,
        curves: &[CurveId],
        axis: CurveId,
    ) -> Result<Vec<CurveId>, SketchError> {
        let Some(Geometry::Line { a, b }) = self.curve(axis).map(|c| c.geometry.clone()) else {
            return Err(SketchError::Unsuitable {
                what: "mirror",
                to: axis.to_string(),
            });
        };
        let (a, b) = (self.at(a), self.at(b));
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        let reflect = move |p: [f64; 2]| {
            let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2;
            let foot = [a[0] + t * d[0], a[1] + t * d[1]];
            [2.0 * foot[0] - p[0], 2.0 * foot[1] - p[1]]
        };
        let curves: Vec<CurveId> = curves.iter().copied().filter(|c| *c != axis).collect();
        let (made, map) = self.copy_curves(&curves, reflect, true)?;
        let mut pairs: Vec<(PointId, PointId)> = map.into_iter().collect();
        pairs.sort();
        for (original, copy) in pairs {
            self.add_constraint(Constraint::Symmetric {
                a: original,
                b: copy,
                axis,
            })?;
        }
        Ok(made)
    }

    /// `count` copies in all (the original first), `step` apart.
    pub fn linear_pattern(
        &mut self,
        curves: &[CurveId],
        step: [f64; 2],
        count: usize,
    ) -> Result<Vec<CurveId>, SketchError> {
        if !(2..=1000).contains(&count) {
            return Err(SketchError::BadValue(count.to_string()));
        }
        let mut made = Vec::new();
        for i in 1..count {
            let k = i as f64;
            let (copy, _) =
                self.copy_curves(curves, |p| [p[0] + k * step[0], p[1] + k * step[1]], false)?;
            made.extend(copy);
        }
        Ok(made)
    }

    /// `count` copies around `center`, evenly over `degrees` (360 closes
    /// the circle).
    pub fn circular_pattern(
        &mut self,
        curves: &[CurveId],
        center: [f64; 2],
        count: usize,
        degrees: f64,
    ) -> Result<Vec<CurveId>, SketchError> {
        if !(2..=1000).contains(&count) || !(degrees > 0.0 && degrees <= 360.0) {
            return Err(SketchError::BadValue(count.to_string()));
        }
        let full = (degrees - 360.0).abs() < 1e-9;
        let step = degrees.to_radians()
            / if full {
                count as f64
            } else {
                (count - 1) as f64
            };
        let mut made = Vec::new();
        for i in 1..count {
            let (s, c) = (step * i as f64).sin_cos();
            let (copy, _) = self.copy_curves(
                curves,
                |p| {
                    let d = [p[0] - center[0], p[1] - center[1]];
                    [
                        center[0] + c * d[0] - s * d[1],
                        center[1] + s * d[0] + c * d[1],
                    ]
                },
                false,
            )?;
            made.extend(copy);
        }
        Ok(made)
    }

    /// Removes the piece of a curve between the crossings around `at`
    /// (FR "обрезка"): a line or arc is cut short or split in two, a
    /// circle opens into an arc. Returns what is left of it.
    pub fn trim(&mut self, curve: CurveId, at: [f64; 2]) -> Result<Vec<CurveId>, SketchError> {
        let target = self.need_curve(curve)?.clone();
        let mine = segments_of(self, &target);
        let [segment] = mine.as_slice() else {
            return Err(SketchError::Unsuitable {
                what: "trim",
                to: format!("{curve} ({})", target.geometry.kind()),
            });
        };
        let closed = matches!(target.geometry, Geometry::Circle { .. });
        let mut crossings = Vec::new();
        for other in self.curves.iter().filter(|c| c.id != curve) {
            for s in segments_of(self, other) {
                for (u, _) in intersections(segment, &s) {
                    // A circle's parameter 1 is its 0.
                    crossings.push(if closed && u >= 1.0 - 1e-9 { 0.0 } else { u });
                }
            }
        }
        crossings.sort_by(f64::total_cmp);
        crossings.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let t = param_near(segment, at);
        let (t0, t1) = if closed {
            if crossings.len() < 2 {
                self.remove(&[curve.to_string()])?;
                return Ok(Vec::new());
            }
            let before = crossings.iter().rev().find(|c| **c <= t).copied();
            let after = crossings.iter().find(|c| **c > t).copied();
            (
                before.unwrap_or(crossings[crossings.len() - 1] - 1.0),
                after.unwrap_or(crossings[0] + 1.0),
            )
        } else {
            let mut cuts = vec![0.0, 1.0];
            cuts.extend(crossings.iter().copied());
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            let i = cuts
                .windows(2)
                .position(|w| t >= w[0] && t <= w[1])
                .unwrap_or(0);
            (cuts[i], cuts[i + 1])
        };
        if !closed && t0 <= 1e-9 && t1 >= 1.0 - 1e-9 {
            // Nothing crosses it: the whole curve goes.
            self.remove(&[curve.to_string()])?;
            return Ok(Vec::new());
        }
        let mut keep = Vec::new();
        match (&target.geometry, segment) {
            (Geometry::Line { a, b }, Segment::Line { .. }) => {
                let (a, b) = (*a, *b);
                if t0 > 1e-9 {
                    let p = self.add_point(segment.point_at(t0));
                    keep.push(self.add_curve(Geometry::Line { a, b: p })?);
                }
                if t1 < 1.0 - 1e-9 {
                    let p = self.add_point(segment.point_at(t1));
                    keep.push(self.add_curve(Geometry::Line { a: p, b })?);
                }
            }
            (Geometry::Arc { center, start, end }, Segment::Arc { .. }) => {
                let (center, start, end) = (*center, *start, *end);
                if t0 > 1e-9 {
                    let p = self.add_point(segment.point_at(t0));
                    keep.push(self.add_curve(Geometry::Arc {
                        center,
                        start,
                        end: p,
                    })?);
                }
                if t1 < 1.0 - 1e-9 {
                    let p = self.add_point(segment.point_at(t1));
                    keep.push(self.add_curve(Geometry::Arc {
                        center,
                        start: p,
                        end,
                    })?);
                }
            }
            (Geometry::Circle { center, .. }, Segment::Arc { .. }) => {
                // What stays runs from the cut's end round to its start.
                let center = *center;
                let (s, e) = (segment.point_at(t1), segment.point_at(t0));
                let (s, e) = (self.add_point(s), self.add_point(e));
                keep.push(self.add_curve(Geometry::Arc {
                    center,
                    start: s,
                    end: e,
                })?);
            }
            _ => {}
        }
        // The trimmed curve goes; its constraints go with it, its points
        // stay where the remaining pieces use them.
        self.curves.retain(|c| c.id != curve);
        self.constraints
            .retain(|k| !k.constraint.curves().contains(&curve));
        self.dimensions
            .retain(|d| !d.measure.curves().contains(&curve));
        let used: Vec<PointId> = self
            .curves
            .iter()
            .flat_map(|c| c.geometry.points())
            .collect();
        let orphans: Vec<PointId> = target
            .geometry
            .points()
            .into_iter()
            .filter(|p| !used.contains(p))
            .collect();
        self.points.retain(|p| !orphans.contains(&p.id));
        self.constraints
            .retain(|k| !k.constraint.points().iter().any(|p| orphans.contains(p)));
        self.dimensions
            .retain(|d| !d.measure.points().iter().any(|p| orphans.contains(p)));
        Ok(keep)
    }

    /// Copies of curves `distance` to their left (negative: right); lines
    /// of one chain stay joined where they met.
    pub fn offset(
        &mut self,
        curves: &[CurveId],
        distance: f64,
    ) -> Result<Vec<CurveId>, SketchError> {
        if !distance.is_finite() || distance == 0.0 {
            return Err(SketchError::BadValue(distance.to_string()));
        }
        // New places per original point, per curve.
        let mut made = Vec::new();
        // Per original corner: the offset line, its end there, its direction.
        type Ends = HashMap<PointId, Vec<(CurveId, [f64; 2], [f64; 2])>>;
        let mut ends: Ends = HashMap::new();
        for c in curves {
            let curve = self.need_curve(*c)?.clone();
            match curve.geometry {
                Geometry::Line { a, b } => {
                    let (pa, pb) = (self.at(a), self.at(b));
                    let d = [pb[0] - pa[0], pb[1] - pa[1]];
                    let l = d[0].hypot(d[1]);
                    let n = [-d[1] / l * distance, d[0] / l * distance];
                    let (qa, qb) = ([pa[0] + n[0], pa[1] + n[1]], [pb[0] + n[0], pb[1] + n[1]]);
                    let (na, nb) = (self.add_point(qa), self.add_point(qb));
                    let id = self.add_curve(Geometry::Line { a: na, b: nb })?;
                    self.add_constraint(Constraint::Parallel { a: *c, b: id })?;
                    ends.entry(a).or_default().push((id, qa, d));
                    ends.entry(b).or_default().push((id, qb, d));
                    made.push(id);
                }
                Geometry::Circle { center, radius } => {
                    let r = radius - distance;
                    if r <= 0.0 {
                        return Err(SketchError::BadValue(distance.to_string()));
                    }
                    let id = self.add_curve(Geometry::Circle { center, radius: r })?;
                    made.push(id);
                }
                Geometry::Arc { center, start, end } => {
                    let c0 = self.at(center);
                    let scale = |p: [f64; 2]| {
                        let d = [p[0] - c0[0], p[1] - c0[1]];
                        let r = d[0].hypot(d[1]);
                        let k = (r - distance) / r;
                        [c0[0] + d[0] * k, c0[1] + d[1] * k]
                    };
                    let (s, e) = (scale(self.at(start)), scale(self.at(end)));
                    if (s[0] - c0[0]).hypot(s[1] - c0[1]) <= 1e-9 {
                        return Err(SketchError::BadValue(distance.to_string()));
                    }
                    let (s, e) = (self.add_point(s), self.add_point(e));
                    let id = self.add_curve(Geometry::Arc {
                        center,
                        start: s,
                        end: e,
                    })?;
                    made.push(id);
                }
                _ => {
                    return Err(SketchError::Unsuitable {
                        what: "offset",
                        to: format!("{c} ({})", curve.geometry.kind()),
                    });
                }
            }
        }
        // Where two offset lines came from one corner, they meet again.
        for (_, list) in ends {
            if let [(l1, p1, d1), (l2, p2, d2)] = list.as_slice() {
                let den = d1[0] * d2[1] - d1[1] * d2[0];
                if den.abs() < 1e-12 {
                    continue;
                }
                let w = [p2[0] - p1[0], p2[1] - p1[1]];
                let t = (w[0] * d2[1] - w[1] * d2[0]) / den;
                let corner = [p1[0] + t * d1[0], p1[1] + t * d1[1]];
                let (e1, e2) = (self.end_near(*l1, *p1), self.end_near(*l2, *p2));
                if let (Some(e1), Some(e2)) = (e1, e2) {
                    self.translate(&[e1], [corner[0] - p1[0], corner[1] - p1[1]]);
                    self.translate(&[e2], [corner[0] - p2[0], corner[1] - p2[1]]);
                    self.add_constraint(Constraint::Coincident { a: e1, b: e2 })?;
                }
            }
        }
        Ok(made)
    }

    fn end_near(&self, line: CurveId, p: [f64; 2]) -> Option<PointId> {
        let Some(Geometry::Line { a, b }) = self.curve(line).map(|c| &c.geometry) else {
            return None;
        };
        let d = |q: PointId| {
            let at = self.at(q);
            (at[0] - p[0]).hypot(at[1] - p[1])
        };
        Some(if d(*a) <= d(*b) { *a } else { *b })
    }

    /// Rounds the corner where two lines share `corner` with an arc of
    /// `radius` tangent to both.
    pub fn fillet(&mut self, corner: PointId, radius: f64) -> Result<CurveId, SketchError> {
        if !(radius.is_finite() && radius > 0.0) {
            return Err(SketchError::BadValue(radius.to_string()));
        }
        let lines: Vec<(CurveId, PointId)> = self
            .curves
            .iter()
            .filter_map(|c| match c.geometry {
                Geometry::Line { a, b } if a == corner => Some((c.id, b)),
                Geometry::Line { a, b } if b == corner => Some((c.id, a)),
                _ => None,
            })
            .collect();
        let [(l1, far1), (l2, far2)] = lines.as_slice() else {
            return Err(SketchError::Unsuitable {
                what: "fillet",
                to: format!("{corner} ({} lines)", lines.len()),
            });
        };
        let p = self.at(corner);
        let unit = |q: [f64; 2]| {
            let d = [q[0] - p[0], q[1] - p[1]];
            let l = d[0].hypot(d[1]);
            ([d[0] / l, d[1] / l], l)
        };
        let ((u1, len1), (u2, len2)) = (unit(self.at(*far1)), unit(self.at(*far2)));
        let half = (u1[0] * u2[0] + u1[1] * u2[1]).clamp(-1.0, 1.0).acos() / 2.0;
        if half < 1e-6 || (std::f64::consts::FRAC_PI_2 - half) < 1e-6 {
            return Err(SketchError::Unsuitable {
                what: "fillet",
                to: "lines on one line".into(),
            });
        }
        let back = radius / half.tan();
        if back >= len1 || back >= len2 {
            return Err(SketchError::BadValue(radius.to_string()));
        }
        let t1 = [p[0] + u1[0] * back, p[1] + u1[1] * back];
        let t2 = [p[0] + u2[0] * back, p[1] + u2[1] * back];
        let bis = [u1[0] + u2[0], u1[1] + u2[1]];
        let bl = bis[0].hypot(bis[1]);
        let reach = radius / half.sin();
        let center = [p[0] + bis[0] / bl * reach, p[1] + bis[1] / bl * reach];
        // The corner point stays for the first line; the second gets its own.
        let e1 = corner;
        let e2 = self.add_point(t2);
        if let Some(c) = self.curves.iter_mut().find(|c| c.id == *l2)
            && let Geometry::Line { a, b } = &mut c.geometry
        {
            if *a == corner {
                *a = e2;
            } else {
                *b = e2;
            }
        }
        if let Some(pt) = self.points.iter_mut().find(|q| q.id == e1) {
            pt.at = t1;
        }
        // Constraints that held the corner of two lines no longer apply.
        self.constraints
            .retain(|k| !matches!(k.constraint, Constraint::Fix { point, .. } if point == corner));
        let c = self.add_point(center);
        let cross = u1[0] * u2[1] - u1[1] * u2[0];
        let arc = if cross > 0.0 {
            // From line 1 round to line 2 is clockwise seen from the corner.
            self.add_curve(Geometry::Arc {
                center: c,
                start: e2,
                end: e1,
            })?
        } else {
            self.add_curve(Geometry::Arc {
                center: c,
                start: e1,
                end: e2,
            })?
        };
        self.add_constraint(Constraint::Tangent { a: *l1, b: arc })?;
        self.add_constraint(Constraint::Tangent { a: *l2, b: arc })?;
        self.add_dimension(Measure::Radius { curve: arc }, radius, None)?;
        Ok(arc)
    }

    /// Lines of edges in space put onto the plane, fixed where they land
    /// (FR "проекция рёбер"). Edges seen end-on are left out.
    pub fn project_edges(&mut self, edges: &[[[f64; 3]; 2]]) -> Result<Vec<CurveId>, SketchError> {
        let mut made = Vec::new();
        for [a, b] in edges {
            let (pa, pb) = (self.plane.to_sketch(*a), self.plane.to_sketch(*b));
            if (pa[0] - pb[0]).hypot(pa[1] - pb[1]) < 1e-9 {
                continue;
            }
            let line = self.add_line(pa, pb);
            for p in self.points_of(&[line]) {
                let at = self.at(p);
                self.add_constraint(Constraint::Fix { point: p, at })?;
            }
            made.push(line);
        }
        Ok(made)
    }
}

/// The parameter on a segment nearest to `p`.
fn param_near(s: &Segment, p: [f64; 2]) -> f64 {
    match s {
        Segment::Line { a, b, .. } => {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-300);
            (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
        }
        Segment::Arc {
            center,
            start,
            sweep,
            ..
        } => {
            let angle = (p[1] - center[1]).atan2(p[0] - center[0]);
            (((angle - start) * sweep.signum()).rem_euclid(TAU) / sweep.abs()).clamp(0.0, 1.0)
        }
    }
}
