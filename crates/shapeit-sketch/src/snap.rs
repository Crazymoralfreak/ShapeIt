//! What the pointer lands on while drawing (FR 4.10.4): ends and points,
//! midpoints, centres, crossings, a curve, the grid.

use crate::Sketch;
use crate::model::*;
use crate::regions::{intersections, segments_of};

/// What a snap found.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A point of the sketch: drawing there joins it.
    Point(PointId),
    /// The middle of a line.
    Midpoint(CurveId),
    /// The centre of a circle, arc or ellipse.
    Center(CurveId),
    /// Where two curves cross.
    Crossing(CurveId, CurveId),
    /// Somewhere on a curve.
    On(CurveId),
    /// The top, bottom or side of a circle or arc.
    Quadrant(CurveId),
    /// Something of the bodies round the sketch.
    Reference(Reference),
    /// Halfway between two centres.
    Between,
    /// Level with one point, upright over another, or both: each is the
    /// point a dashed guide runs from.
    Aligned {
        level: Option<[f64; 2]>,
        upright: Option<[f64; 2]>,
    },
    Grid,
}

/// A place of the model on the sketch's plane to draw to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    Origin,
    Vertex,
    EdgeMiddle,
    FaceCentre,
    CircleCentre,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub at: [f64; 2],
    pub target: Target,
}

impl Snap {
    /// The Fluent key naming what was snapped to, for the hint by the
    /// pointer and for screen readers.
    pub fn label_key(&self) -> &'static str {
        match self.target {
            Target::Point(_) => "snap-point",
            Target::Midpoint(_) => "snap-midpoint",
            Target::Center(_) => "snap-center",
            Target::Crossing(..) => "snap-crossing",
            Target::On(_) => "snap-on",
            Target::Quadrant(_) => "snap-quadrant",
            Target::Reference(Reference::Origin) => "snap-origin",
            Target::Reference(Reference::Vertex) => "snap-vertex",
            Target::Reference(Reference::EdgeMiddle) => "snap-edge-middle",
            Target::Reference(Reference::FaceCentre) => "snap-face-centre",
            Target::Reference(Reference::CircleCentre) => "snap-center",
            Target::Between => "snap-between",
            Target::Aligned { .. } => "snap-aligned",
            Target::Grid => "snap-grid",
        }
    }
}

/// Snapping settings.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// How near counts, in sketch units (the view converts pixels).
    pub radius: f64,
    /// The grid step; `None` turns the grid off.
    pub grid: Option<f64>,
    /// Points, middles, centres, crossings and curves.
    pub objects: bool,
    /// Level with and upright over other points.
    pub guides: bool,
}

/// The best snap for the pointer at `p`, leaving out points in `skip`
/// (the one being dragged).
pub fn snap(sketch: &Sketch, p: [f64; 2], options: Options, skip: &[PointId]) -> Option<Snap> {
    snap_with(sketch, p, options, skip, &[])
}

/// The same with places of the model to land on. Failing everything, the
/// pointer is brought level with or over a point it is nearly level with.
pub fn snap_with(
    sketch: &Sketch,
    p: [f64; 2],
    options: Options,
    skip: &[PointId],
    references: &[(Reference, [f64; 2])],
) -> Option<Snap> {
    let near = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    let mut best: Option<(u8, f64, Snap)> = None;
    let mut offer = |rank: u8, at: [f64; 2], target: Target| {
        if !options.objects && target != Target::Grid {
            return;
        }
        let d = near(at);
        if d <= options.radius {
            let better = match &best {
                None => true,
                Some((r, bd, _)) => rank < *r || (rank == *r && d < *bd),
            };
            if better {
                best = Some((rank, d, Snap { at, target }));
            }
        }
    };
    // Points that are the centre of something show as a centre.
    let centers: Vec<(PointId, CurveId)> = sketch
        .curves
        .iter()
        .filter_map(|c| match c.geometry {
            Geometry::Arc { center, .. }
            | Geometry::Circle { center, .. }
            | Geometry::Ellipse { center, .. } => Some((center, c.id)),
            _ => None,
        })
        .collect();
    for point in &sketch.points {
        if skip.contains(&point.id) {
            continue;
        }
        match centers.iter().find(|(c, _)| *c == point.id) {
            Some((_, curve)) => offer(1, point.at, Target::Center(*curve)),
            None => offer(0, point.at, Target::Point(point.id)),
        }
    }
    for &(kind, at) in references {
        let rank = if kind == Reference::FaceCentre { 1 } else { 0 };
        offer(rank, at, Target::Reference(kind));
    }
    let moving = |c: &Curve| c.geometry.points().iter().any(|q| skip.contains(q));
    for curve in sketch.curves.iter().filter(|c| !moving(c)) {
        if let Geometry::Line { a, b } = curve.geometry {
            let (a, b) = (sketch.at(a), sketch.at(b));
            offer(
                1,
                [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                Target::Midpoint(curve.id),
            );
        }
    }
    // Quadrants of circles, and the middle between any two centres.
    let mut middles: Vec<[f64; 2]> = references
        .iter()
        .filter(|(k, _)| *k == Reference::CircleCentre)
        .map(|(_, at)| *at)
        .collect();
    for curve in sketch.curves.iter().filter(|c| !moving(c)) {
        if let Geometry::Circle { center, radius } = curve.geometry {
            let c = sketch.at(center);
            middles.push(c);
            for (x, y) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                offer(
                    2,
                    [c[0] + x * radius, c[1] + y * radius],
                    Target::Quadrant(curve.id),
                );
            }
        }
    }
    for (i, a) in middles.iter().enumerate() {
        for b in &middles[i + 1..] {
            offer(
                2,
                [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                Target::Between,
            );
        }
    }
    let pieces: Vec<(CurveId, crate::regions::Segment)> = sketch
        .curves
        .iter()
        .filter(|c| !moving(c))
        .flat_map(|c| segments_of(sketch, c).into_iter().map(move |s| (c.id, s)))
        .collect();
    for (i, (ci, si)) in pieces.iter().enumerate() {
        for (cj, sj) in &pieces[i + 1..] {
            if ci == cj {
                continue;
            }
            for (u, _) in intersections(si, sj) {
                offer(2, si.point_at(u), Target::Crossing(*ci, *cj));
            }
        }
    }
    for (c, s) in &pieces {
        if let Some(q) = nearest_on(s, p) {
            offer(3, q, Target::On(*c));
        }
    }
    if let Some(step) = options.grid.filter(|s| *s > 0.0) {
        let g = [(p[0] / step).round() * step, (p[1] / step).round() * step];
        offer(4, g, Target::Grid);
    }
    if let Some((_, _, found)) = best {
        return Some(found);
    }
    if !options.guides {
        return None;
    }
    // Guides from the points and places of the model.
    let guides: Vec<[f64; 2]> = sketch
        .points
        .iter()
        .filter(|q| !skip.contains(&q.id))
        .map(|q| q.at)
        .chain(references.iter().map(|(_, at)| *at))
        .collect();
    let nearest = |axis: usize| {
        guides
            .iter()
            .copied()
            .filter(|g| (g[axis] - p[axis]).abs() <= options.radius * 0.6)
            .min_by(|a, b| {
                (a[axis] - p[axis])
                    .abs()
                    .total_cmp(&(b[axis] - p[axis]).abs())
            })
    };
    let (upright, level) = (nearest(0), nearest(1));
    if upright.is_none() && level.is_none() {
        return None;
    }
    let at = [upright.map_or(p[0], |g| g[0]), level.map_or(p[1], |g| g[1])];
    Some(Snap {
        at,
        target: Target::Aligned { level, upright },
    })
}

/// The nearest point of a segment to `p`.
pub fn nearest_on(s: &crate::regions::Segment, p: [f64; 2]) -> Option<[f64; 2]> {
    use crate::regions::Segment;
    match s {
        Segment::Line { a, b, .. } => {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            if l2 <= 0.0 {
                return None;
            }
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
            Some(s.point_at(t))
        }
        Segment::Arc {
            center,
            start,
            sweep,
            ..
        } => {
            let angle = (p[1] - center[1]).atan2(p[0] - center[0]);
            let d = ((angle - start) * sweep.signum()).rem_euclid(std::f64::consts::TAU);
            let t = if d <= sweep.abs() {
                d / sweep.abs()
            } else if (d - sweep.abs()) < (std::f64::consts::TAU - d) {
                1.0
            } else {
                0.0
            };
            Some(s.point_at(t))
        }
    }
}

/// A direction a line is drawn close to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Horizontal,
    Vertical,
}

/// The direction the drawing implies: a line drawn almost level is
/// horizontal, almost upright vertical (within `degrees`).
pub fn implied_direction(a: [f64; 2], b: [f64; 2], degrees: f64) -> Option<Direction> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if dx.hypot(dy) < 1e-9 {
        return None;
    }
    let angle = dy.atan2(dx).to_degrees().abs();
    let level = angle.min(180.0 - angle);
    let upright = (angle - 90.0).abs();
    if level <= degrees {
        Some(Direction::Horizontal)
    } else if upright <= degrees {
        Some(Direction::Vertical)
    } else {
        None
    }
}
