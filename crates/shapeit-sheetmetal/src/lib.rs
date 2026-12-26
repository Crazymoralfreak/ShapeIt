//! Sheet metal (phase 8): a part of constant thickness made of flat walls
//! joined by cylindrical bends. The part is kept as a tree: each wall is a
//! flat area in its own plane (its bottom face; the material goes up its
//! normal for the thickness), and each bend joins an edge of a parent wall
//! to a child wall at an angle and inner radius. From the tree come both
//! the body (walls extruded, bends revolved, joined) and the flat pattern
//! (walls laid out in the base wall's plane, each bend as a strip as wide as
//! its allowance `angle · (radius + k · thickness)`).

pub mod flat;
mod geometry;
pub mod nest;
pub mod rules;

use serde::{Deserialize, Serialize};
use shapeit_core::profile::{Extent, Profile, Segment};
use shapeit_core::{Body, Boolean, CoreError, ErrorKind, Result};

pub use flat::{BendRow, Flat};
use geometry::*;

/// The thinnest sheet, mm.
pub const MIN_THICKNESS: f64 = 0.1;
/// The thickest sheet, mm.
pub const MAX_THICKNESS: f64 = 50.0;

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

/// What a sheet is made of: thickness, the inner radius of its bends by
/// default, and where the neutral layer lies in the thickness (0 inside, 1
/// outside, 0.5 the middle).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gauge {
    pub thickness: f64,
    pub radius: f64,
    pub k_factor: f64,
}

impl Gauge {
    pub fn check(&self) -> Result<()> {
        if !(self.thickness.is_finite()
            && (MIN_THICKNESS..=MAX_THICKNESS).contains(&self.thickness))
        {
            return Err(invalid(format!(
                "a sheet is {MIN_THICKNESS}–{MAX_THICKNESS} mm thick, not {} mm",
                self.thickness
            )));
        }
        if !(self.radius.is_finite() && self.radius >= 0.0 && self.radius <= 1000.0) {
            return Err(invalid(format!("{} mm is not a bend radius", self.radius)));
        }
        if !(self.k_factor.is_finite() && (0.0..=1.0).contains(&self.k_factor)) {
            return Err(invalid(format!(
                "the k factor is between 0 and 1, not {}",
                self.k_factor
            )));
        }
        Ok(())
    }

    /// The length of the neutral layer through a bend of `angle` radians
    /// with inner `radius`.
    pub fn allowance(&self, angle: f64, radius: f64) -> f64 {
        angle.abs() * (radius + self.k_factor * self.thickness)
    }
}

/// The k factor of a material and thickness, from the usual tables for air
/// bending with an inner radius about the thickness.
pub fn k_factor(material: &str, thickness: f64, radius: f64) -> f64 {
    let ratio = if thickness > 0.0 {
        radius / thickness
    } else {
        1.0
    };
    let base: f64 = match material {
        "aluminium" | "aluminum" => 0.43,
        "copper" | "brass" => 0.42,
        "stainless" => 0.45,
        _ => 0.44,
    };
    // A tight bend pulls the neutral layer inward.
    if ratio < 1.0 {
        (base - 0.1 * (1.0 - ratio)).max(0.3)
    } else if ratio > 3.0 {
        0.5_f64.min(base + 0.02 * (ratio - 3.0))
    } else {
        base
    }
}

/// A flat wall: its area in its own plane's coordinates (outer loop
/// counter-clockwise, holes clockwise).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wall {
    pub outer: Vec<Segment>,
    #[serde(default)]
    pub holes: Vec<Vec<Segment>>,
}

/// A bend from an edge `a → b` of wall `parent` (counter-clockwise along it,
/// so the outside is on its right) to wall `child`. The child's own
/// coordinates start at `b`: x along `b → a`, y away from the bend.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bend {
    pub parent: usize,
    pub child: usize,
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// Radians: positive bends toward the parent's normal (the side its
    /// material is on), negative away from it.
    pub angle: f64,
    /// The inner radius.
    pub radius: f64,
}

/// Where a wall lies in space: the bottom face's origin and axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub n: V3,
}

impl Frame {
    pub fn at(&self, p: [f64; 2]) -> V3 {
        add(self.origin, add(scale(self.u, p[0]), scale(self.v, p[1])))
    }

    /// `p` in this frame's coordinates, and its height along the normal.
    pub fn local(&self, p: V3) -> ([f64; 2], f64) {
        let d = sub(p, self.origin);
        ([dot(d, self.u), dot(d, self.v)], dot(d, self.n))
    }
}

/// A sheet metal part.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub gauge: Gauge,
    /// The base wall's frame; the others follow from the bends.
    pub base: Frame,
    pub walls: Vec<Wall>,
    pub bends: Vec<Bend>,
}

/// A flange on a straight edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flange {
    /// Degrees, 1–180; 180 folds the flange back flat (a hem).
    pub angle: f64,
    /// The flat length of the flange beyond its bend, mm.
    pub length: f64,
    /// The inner radius; `None`: the sheet's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// How far the flange stops short of each end of the edge, mm.
    #[serde(default)]
    pub inset: f64,
    /// Bends away from the side the material is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub down: bool,
}

impl Sheet {
    /// A sheet whose base wall is `profile`, the material on the side of
    /// its normal.
    pub fn base(profile: &Profile, gauge: Gauge) -> Result<Sheet> {
        gauge.check()?;
        let n = profile.normal();
        let frame = Frame {
            origin: profile.origin,
            u: unit(profile.x_axis),
            v: unit(profile.y_axis),
            n: unit(n),
        };
        let wall = Wall {
            outer: profile.outer.clone(),
            holes: profile.holes.clone(),
        };
        if area(&wall.outer) < 1e-6 {
            return Err(invalid("the base wall has no area"));
        }
        Ok(Sheet {
            gauge,
            base: frame,
            walls: vec![wall],
            bends: Vec::new(),
        })
    }

    /// The bend that made wall `w`, if it is not the base.
    fn bend_of(&self, w: usize) -> Option<&Bend> {
        self.bends.iter().find(|b| b.child == w)
    }

    /// Where each wall lies in space.
    pub fn frames(&self) -> Vec<Frame> {
        self.place(fold_frame)
    }

    /// Where each wall lies in the flat pattern, in the base wall's plane.
    pub fn flat_frames(&self) -> Vec<Frame> {
        self.place(unfold_frame)
    }

    fn place(&self, step: impl Fn(&Frame, &Bend, &Gauge) -> Frame) -> Vec<Frame> {
        let mut frames: Vec<Option<Frame>> = vec![None; self.walls.len()];
        if let Some(f) = frames.first_mut() {
            *f = Some(self.base);
        }
        // Parents come before children: walls are added in order.
        for w in 1..self.walls.len() {
            if let Some(bend) = self.bend_of(w)
                && let Some(Some(parent)) = frames.get(bend.parent).copied()
            {
                frames[w] = Some(step(&parent, bend, &self.gauge));
            }
        }
        frames.into_iter().map(|f| f.unwrap_or(self.base)).collect()
    }

    /// The straight edge of a wall nearest `at`, on its bottom or top face:
    /// (wall, segment index, distance).
    pub fn edge_near(&self, at: [f64; 3]) -> Option<(usize, usize, f64)> {
        let frames = self.frames();
        let t = self.gauge.thickness;
        let mut best: Option<(usize, usize, f64)> = None;
        for (w, wall) in self.walls.iter().enumerate() {
            let f = frames[w];
            let (p, h) = f.local(at);
            let height = h
                .min((h - t).abs())
                .max(0.0)
                .min(h.abs().min((h - t).abs()));
            for (i, s) in wall.outer.iter().enumerate() {
                if let Segment::Line { a, b } = *s {
                    let d = point_segment(p, a, b).hypot(height);
                    if best.is_none_or(|x| d < x.2) {
                        best = Some((w, i, d));
                    }
                }
            }
        }
        best
    }

    /// Whether edge `i` of wall `w` already has a bend on it.
    fn edge_used(&self, w: usize, a: [f64; 2], b: [f64; 2]) -> bool {
        self.bends.iter().any(|bend| {
            bend.parent == w
                && point_segment(bend.a, a, b) < 1e-6
                && point_segment(bend.b, a, b) < 1e-6
        }) || self.bend_of(w).is_some_and(|bend| {
            // The edge the wall hangs from.
            let len = dist2(bend.a, bend.b);
            a[1].abs() < 1e-6 && b[1].abs() < 1e-6 && (a[0].min(b[0]) < len - 1e-6)
        })
    }

    /// Adds a flange on the straight edge nearest `at`.
    pub fn flange(&mut self, at: [f64; 3], flange: &Flange) -> Result<usize> {
        let t = self.gauge.thickness;
        if !(flange.angle.is_finite() && (1.0..=180.0).contains(&flange.angle)) {
            return Err(invalid(format!(
                "a flange bends 1–180°, not {}°",
                flange.angle
            )));
        }
        if !(flange.length.is_finite() && flange.length >= t && flange.length <= 10_000.0) {
            return Err(invalid(format!(
                "the flange is {} mm long; it needs at least the thickness, {t} mm",
                flange.length
            )));
        }
        let radius = flange.radius.unwrap_or(self.gauge.radius);
        if !(radius.is_finite() && (0.0..=1000.0).contains(&radius)) {
            return Err(invalid(format!("{radius} mm is not a bend radius")));
        }
        let (w, i, d) = self
            .edge_near(at)
            .ok_or_else(|| invalid("the sheet has no straight edge for a flange"))?;
        let size = self.size();
        if d > (size * 0.05).max(3.0 * t).max(1.0) {
            return Err(invalid(format!(
                "no edge of the sheet is near the point; the nearest is {d:.2} mm away"
            )));
        }
        let Segment::Line { a, b } = self.walls[w].outer[i] else {
            return Err(invalid("a flange needs a straight edge"));
        };
        if self.edge_used(w, a, b) {
            return Err(invalid("that edge already has a bend"));
        }
        let len = dist2(a, b);
        let inset = flange.inset;
        if !(inset.is_finite() && inset >= 0.0 && len - 2.0 * inset >= t) {
            return Err(invalid(format!(
                "the edge is {len:.2} mm long: an inset of {inset} mm on each end leaves too little"
            )));
        }
        let dir = scale2(sub2(b, a), 1.0 / len);
        let a2 = add2(a, scale2(dir, inset));
        let b2 = sub2(b, scale2(dir, inset));
        let width = len - 2.0 * inset;
        let child = self.walls.len();
        self.walls.push(Wall {
            outer: rectangle(width, flange.length),
            holes: Vec::new(),
        });
        let sign = if flange.down { -1.0 } else { 1.0 };
        self.bends.push(Bend {
            parent: w,
            child,
            a: a2,
            b: b2,
            angle: sign * flange.angle.to_radians(),
            radius,
        });
        Ok(child)
    }

    /// Folds the wall the line `from → to` lies on along that line by
    /// `degrees` (positive toward the material's side). The part on the
    /// left of the line, looking along it from the top of the wall, moves;
    /// `flip` moves the other part. The line is the middle of the bend.
    pub fn fold(
        &mut self,
        from: [f64; 3],
        to: [f64; 3],
        degrees: f64,
        radius: Option<f64>,
        flip: bool,
    ) -> Result<usize> {
        if !(degrees.is_finite() && degrees.abs() >= 1.0 && degrees.abs() <= 180.0) {
            return Err(invalid(format!("a fold bends 1–180°, not {degrees}°")));
        }
        let radius = radius.unwrap_or(self.gauge.radius);
        let frames = self.frames();
        let t = self.gauge.thickness;
        // The wall the line lies on, on its bottom or top face.
        let w = (0..self.walls.len())
            .find(|&w| {
                let (_, h1) = frames[w].local(from);
                let (_, h2) = frames[w].local(to);
                let on = |h: f64| h.abs() < 1e-3 || (h - t).abs() < 1e-3;
                let (p1, _) = frames[w].local(from);
                let (p2, _) = frames[w].local(to);
                on(h1) && on(h2) && inside(&self.walls[w], mid2(p1, p2))
            })
            .ok_or_else(|| invalid("the fold line does not lie on a wall of the sheet"))?;
        let (mut p, _) = frames[w].local(from);
        let (mut q, _) = frames[w].local(to);
        if flip {
            std::mem::swap(&mut p, &mut q);
        }
        if dist2(p, q) < 1e-6 {
            return Err(invalid("the fold line has no length"));
        }
        let wall = self.walls[w].clone();
        if wall
            .outer
            .iter()
            .chain(wall.holes.iter().flatten())
            .any(|s| matches!(s, Segment::Arc { .. }))
        {
            return Err(invalid(
                "folding a wall with round edges is not supported yet: fold before rounding",
            ));
        }
        let allowance = self.gauge.allowance(degrees.to_radians(), radius);
        let dir = unit2(sub2(q, p));
        let left = [-dir[1], dir[0]];
        let d = |x: [f64; 2]| dot2(sub2(x, p), left);
        let outer = line_points(&wall.outer);
        // The fixed part: right of the strip; the moving one: left of it.
        let fixed = clip(&outer, |x| d(x) + allowance / 2.0);
        let moving = clip(&outer, |x| allowance / 2.0 - d(x));
        if area_points(&fixed) < 1e-6 || area_points(&moving) < 1e-6 {
            return Err(invalid("the fold line must cross the wall"));
        }
        for hole in &wall.holes {
            let pts = line_points(hole);
            let ds: Vec<f64> = pts.iter().map(|&x| d(x)).collect();
            let all_fixed = ds.iter().all(|&v| v <= -allowance / 2.0);
            let all_moving = ds.iter().all(|&v| v >= allowance / 2.0);
            if !all_fixed && !all_moving {
                return Err(invalid(
                    "a cut crosses the bend of the fold; move the cut or the fold",
                ));
            }
        }
        // The bend's edge: the fixed part's side on the strip's near line.
        let on_line: Vec<usize> = (0..fixed.len())
            .filter(|&i| {
                let (a, b) = (fixed[i], fixed[(i + 1) % fixed.len()]);
                (d(a) + allowance / 2.0).abs() < 1e-7
                    && (d(b) + allowance / 2.0).abs() < 1e-7
                    && dist2(a, b) > 1e-9
            })
            .collect();
        if on_line.len() != 1 {
            return Err(invalid(
                "the fold line crosses the wall more than once; fold a simpler wall",
            ));
        }
        let i = on_line[0];
        let (a, b) = (fixed[i], fixed[(i + 1) % fixed.len()]);
        let child = self.walls.len();
        // The moving part in the child's coordinates: origin b, x toward a,
        // y away from the bend.
        let x_axis = unit2(sub2(a, b));
        let to_child = |x: [f64; 2]| [dot2(sub2(x, b), x_axis), d(x) - allowance / 2.0];
        let child_outer: Vec<[f64; 2]> = moving.iter().map(|&x| to_child(x)).collect();
        let mut child_holes = Vec::new();
        let mut fixed_holes = Vec::new();
        for hole in &wall.holes {
            let pts = line_points(hole);
            if pts.iter().all(|&x| d(x) >= allowance / 2.0) {
                child_holes.push(segments(
                    &pts.iter().map(|&x| to_child(x)).collect::<Vec<_>>(),
                ));
            } else {
                fixed_holes.push(hole.clone());
            }
        }
        self.walls[w] = Wall {
            outer: segments(&fixed),
            holes: fixed_holes,
        };
        self.walls.push(Wall {
            outer: segments(&child_outer),
            holes: child_holes,
        });
        // Bends that hung from the moving part hang from the child now.
        for bend in &mut self.bends {
            if bend.parent == w {
                let (da, db) = (d(bend.a), d(bend.b));
                if da >= allowance / 2.0 - 1e-9 && db >= allowance / 2.0 - 1e-9 {
                    bend.parent = child;
                    bend.a = to_child(bend.a);
                    bend.b = to_child(bend.b);
                } else if da > -allowance / 2.0 + 1e-9 || db > -allowance / 2.0 + 1e-9 {
                    return Err(invalid("a flange's edge crosses the fold line"));
                }
            }
        }
        self.bends.push(Bend {
            parent: w,
            child,
            a,
            b,
            angle: degrees.to_radians(),
            radius,
        });
        // A wall and its subtree must come after their parent: the new
        // child is last, but walls moved under it are older; reorder.
        self.reorder();
        Ok(child)
    }

    /// Puts walls in an order where every parent comes before its
    /// children, renumbering the bends.
    fn reorder(&mut self) {
        let mut order = vec![0usize];
        let mut i = 0;
        while i < order.len() {
            let w = order[i];
            let mut kids: Vec<usize> = self
                .bends
                .iter()
                .filter(|b| b.parent == w)
                .map(|b| b.child)
                .collect();
            kids.sort_unstable();
            order.extend(kids);
            i += 1;
        }
        if order.len() != self.walls.len() {
            return;
        }
        let mut new_index = vec![0usize; self.walls.len()];
        for (new, &old) in order.iter().enumerate() {
            new_index[old] = new;
        }
        let walls = order.iter().map(|&o| self.walls[o].clone()).collect();
        self.walls = walls;
        for b in &mut self.bends {
            b.parent = new_index[b.parent];
            b.child = new_index[b.child];
        }
        self.bends.sort_by_key(|b| b.child);
    }

    /// Cuts `profile` through the wall whose top or bottom face it lies on.
    pub fn cut(&mut self, profile: &Profile) -> Result<()> {
        let frames = self.frames();
        let t = self.gauge.thickness;
        let n = unit(profile.normal());
        let w = (0..self.walls.len())
            .find(|&w| {
                let f = frames[w];
                let (_, h) = f.local(profile.origin);
                dot(n, f.n).abs() > 1.0 - 1e-6 && (h.abs() < 1e-3 || (h - t).abs() < 1e-3)
            })
            .ok_or_else(|| invalid("the cut's sketch is not on a face of a wall: sketch on the wall's top or bottom"))?;
        let f = frames[w];
        let map = |p: [f64; 2]| -> [f64; 2] {
            let x = add(
                profile.origin,
                add(scale(profile.x_axis, p[0]), scale(profile.y_axis, p[1])),
            );
            f.local(x).0
        };
        // The cut's direction in the wall: mirrored when the sketch faces
        // the other way.
        let mirrored = dot(n, f.n) < 0.0;
        let mut loops = vec![profile.outer.clone()];
        loops.extend(profile.holes.iter().cloned());
        for (k, lp) in loops.iter().enumerate() {
            let mut mapped: Vec<Segment> =
                lp.iter().map(|s| map_segment(*s, &map, mirrored)).collect();
            // A hole of the wall turns clockwise; an island of the cut is
            // left alone (cut rings are not cut out).
            if k > 0 {
                continue;
            }
            if signed_area(&mapped) > 0.0 {
                mapped = reverse(&mapped);
            }
            for s in &mapped {
                for t2 in [0.0, 0.5, 1.0] {
                    let p = segment_point(s, t2);
                    if !inside(&self.walls[w], p) {
                        return Err(invalid(
                            "the cut runs off the wall: keep it inside, away from its edges",
                        ));
                    }
                }
            }
            self.walls[w].holes.push(mapped);
        }
        Ok(())
    }

    /// The size of the part's box, for tolerances.
    pub fn size(&self) -> f64 {
        let frames = self.frames();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (w, wall) in self.walls.iter().enumerate() {
            for p in line_points(&wall.outer) {
                let x = frames[w].at(p);
                for i in 0..3 {
                    lo[i] = lo[i].min(x[i]);
                    hi[i] = hi[i].max(x[i]);
                }
            }
        }
        (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max)
    }

    /// The body: walls extruded by the thickness, bends revolved, joined.
    pub fn body(&self) -> Result<Body> {
        let t = self.gauge.thickness;
        let frames = self.frames();
        let mut pieces = Vec::new();
        for (w, wall) in self.walls.iter().enumerate() {
            let f = frames[w];
            let profile = Profile {
                origin: f.origin,
                x_axis: f.u,
                y_axis: f.v,
                outer: wall.outer.clone(),
                holes: wall.holes.clone(),
            };
            pieces.push(profile.extrude(Extent::Distance { distance: t })?);
        }
        for bend in &self.bends {
            let f = frames[bend.parent];
            let len = dist2(bend.a, bend.b);
            let x = unit(sub(f.at(bend.b), f.at(bend.a)));
            // The wall's end face at the edge, in the plane of the edge and
            // the normal; the bend is that face turned about its axis.
            let profile = Profile {
                origin: f.at(bend.a),
                x_axis: x,
                y_axis: f.n,
                outer: rectangle_at(len, t),
                holes: Vec::new(),
            };
            let up = bend.angle > 0.0;
            let (axis, direction) = if up {
                ([0.0, t + bend.radius], [-1.0, 0.0])
            } else {
                ([0.0, -bend.radius], [1.0, 0.0])
            };
            pieces.push(profile.revolve(axis, direction, bend.angle.abs().to_degrees())?);
        }
        let mut iter = pieces.into_iter();
        let mut body = iter
            .next()
            .ok_or_else(|| invalid("the sheet has no walls"))?;
        for piece in iter {
            body = body.boolean(Boolean::Union, &piece)?;
        }
        Ok(body)
    }

    /// The flat pattern.
    pub fn flat(&self) -> Flat {
        flat::flatten(self)
    }
}

/// The frame of the child of `bend` from its parent's, folded.
fn fold_frame(parent: &Frame, bend: &Bend, gauge: &Gauge) -> Frame {
    let t = gauge.thickness;
    let a = parent.at(bend.a);
    let b = parent.at(bend.b);
    let edge = unit(sub(b, a));
    let out = cross(edge, parent.n);
    let up = bend.angle > 0.0;
    let axis_point = if up {
        add(b, scale(parent.n, t + bend.radius))
    } else {
        sub(b, scale(parent.n, bend.radius))
    };
    let axis = if up { scale(edge, -1.0) } else { edge };
    let theta = bend.angle.abs();
    let rotate = |v: V3| rodrigues(v, axis, theta);
    let origin = add(axis_point, rotate(sub(b, axis_point)));
    let v = rotate(out);
    let n = rotate(parent.n);
    Frame {
        origin,
        u: scale(edge, -1.0),
        v,
        n,
    }
}

/// The frame of the child of `bend` from its parent's, laid flat.
fn unfold_frame(parent: &Frame, bend: &Bend, gauge: &Gauge) -> Frame {
    let a = parent.at(bend.a);
    let b = parent.at(bend.b);
    let edge = unit(sub(b, a));
    let out = cross(edge, parent.n);
    let allowance = gauge.allowance(bend.angle, bend.radius);
    Frame {
        origin: add(b, scale(out, allowance)),
        u: scale(edge, -1.0),
        v: out,
        n: parent.n,
    }
}

#[cfg(test)]
mod tests;
