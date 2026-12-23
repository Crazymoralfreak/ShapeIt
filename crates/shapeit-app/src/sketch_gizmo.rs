//! The handles round what is chosen in a sketch: drag inside to move it,
//! a corner to scale it, the knob above to turn it; and the grid of the
//! sketch's plane.

use eframe::egui;
use shapeit_sketch::regions;
use shapeit_sketch::{CurveId, Sketch};
use shapeit_ui_kit::Palette;

use crate::sketch_mode::{Frame, curve_points};

/// The curves the handles act on: the chosen ones, else those round the
/// chosen regions.
pub fn targets(sketch: &Sketch, selected: &[String], chosen: &[[f64; 2]]) -> Vec<CurveId> {
    let mut out: Vec<CurveId> = selected
        .iter()
        .filter_map(|id| id.parse().ok())
        .filter(|c| sketch.curve(*c).is_some())
        .collect();
    if selected.is_empty() {
        let found = regions::regions(sketch);
        for at in chosen {
            let Some(region) = regions::region_at(&found, *at).and_then(|i| found.get(i)) else {
                continue;
            };
            for ring in std::iter::once(&region.outer).chain(&region.holes) {
                for segment in &ring.segments {
                    if !out.contains(&segment.curve()) {
                        out.push(segment.curve());
                    }
                }
            }
        }
    }
    out
}

/// Every curve joined to `start` through shared points.
pub fn joined(sketch: &Sketch, start: CurveId) -> Vec<CurveId> {
    let mut out = vec![start];
    let mut points = sketch.points_of(&out);
    loop {
        let next: Vec<CurveId> = sketch
            .curves
            .iter()
            .filter(|c| !out.contains(&c.id))
            .filter(|c| c.geometry.points().iter().any(|p| points.contains(p)))
            .map(|c| c.id)
            .collect();
        if next.is_empty() {
            return out;
        }
        out.extend(next);
        points = sketch.points_of(&out);
    }
}

/// The box of the curves in the sketch.
pub fn bounds(sketch: &Sketch, curves: &[CurveId]) -> Option<([f64; 2], [f64; 2])> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for curve in sketch.curves.iter().filter(|c| curves.contains(&c.id)) {
        for p in curve_points(sketch, curve) {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
    }
    (min[0] <= max[0]).then_some((min, max))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Move,
    Turn,
    /// Scales about the opposite corner.
    Scale {
        anchor: [f64; 2],
    },
}

/// A handle being dragged: which, from where, about what.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    pub grip: Grip,
    pub curves: Vec<CurveId>,
    pub from: [f64; 2],
    pub centre: [f64; 2],
}

/// What a drag has come to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Amount {
    pub by: [f64; 2],
    pub degrees: f64,
    pub factor: f64,
    pub about: [f64; 2],
}

impl Drag {
    /// The pointer at `to`; moves land on `step`, turns on `angle`
    /// degrees (0: anywhere).
    pub fn amount(&self, to: [f64; 2], step: f64, angle: f64) -> Amount {
        let still = Amount {
            by: [0.0, 0.0],
            degrees: 0.0,
            factor: 1.0,
            about: self.centre,
        };
        let land = |v: f64, step: f64| {
            if step > 0.0 {
                (v / step).round() * step
            } else {
                v
            }
        };
        match self.grip {
            Grip::Move => Amount {
                by: [
                    land(to[0] - self.from[0], step),
                    land(to[1] - self.from[1], step),
                ],
                ..still
            },
            Grip::Turn => {
                let at = |p: [f64; 2]| (p[1] - self.centre[1]).atan2(p[0] - self.centre[0]);
                let turned = (at(to) - at(self.from)).to_degrees();
                let turned = (turned + 540.0).rem_euclid(360.0) - 180.0;
                Amount {
                    degrees: land(turned, angle),
                    ..still
                }
            }
            Grip::Scale { anchor } => {
                let far = |p: [f64; 2]| (p[0] - anchor[0]).hypot(p[1] - anchor[1]);
                let factor = far(to) / far(self.from).max(1e-9);
                Amount {
                    factor: land(factor, 0.01).max(0.01),
                    about: anchor,
                    ..still
                }
            }
        }
    }
}

/// Where the handles are on the screen.
pub struct Handles {
    /// The corners of the box, with the corner across from each.
    pub corners: Vec<(egui::Pos2, [f64; 2])>,
    pub turn: egui::Pos2,
    pub shift: egui::Pos2,
    top: egui::Pos2,
}

const GRAB: f32 = 9.0;
/// How far the box stands off the curves, in points.
const MARGIN: f64 = 10.0;

pub fn handles(
    frame: Frame<'_>,
    min: [f64; 2],
    max: [f64; 2],
    units_per_point: f64,
) -> Option<Handles> {
    let m = MARGIN * units_per_point;
    let (min, max) = ([min[0] - m, min[1] - m], [max[0] + m, max[1] + m]);
    let ends = [
        ([min[0], min[1]], [max[0], max[1]]),
        ([max[0], min[1]], [min[0], max[1]]),
        ([max[0], max[1]], [min[0], min[1]]),
        ([min[0], max[1]], [max[0], min[1]]),
    ];
    let corners = ends
        .into_iter()
        .map(|(at, across)| Some((frame.to_screen(at)?, across)))
        .collect::<Option<Vec<_>>>()?;
    let mid = |x: f64, y: f64| frame.to_screen([x, y]);
    let top = mid((min[0] + max[0]) / 2.0, max[1])?;
    Some(Handles {
        corners,
        turn: mid((min[0] + max[0]) / 2.0, max[1] + 22.0 * units_per_point)?,
        // Beside the knob, clear of the sizes written on the shape.
        shift: mid(
            (min[0] + max[0]) / 2.0 - 24.0 * units_per_point,
            max[1] + 22.0 * units_per_point,
        )?,
        top,
    })
}

impl Handles {
    /// The corner or knob under `at`.
    pub fn grip_at(&self, at: egui::Pos2) -> Option<Grip> {
        if self.turn.distance(at) <= GRAB {
            return Some(Grip::Turn);
        }
        if self.shift.distance(at) <= GRAB {
            return Some(Grip::Move);
        }
        self.corners
            .iter()
            .find(|(c, _)| c.distance(at) <= GRAB)
            .map(|(_, anchor)| Grip::Scale { anchor: *anchor })
    }

    pub fn draw(&self, painter: &egui::Painter, palette: &Palette) {
        let line = egui::Stroke::new(1.0, palette.accent.gamma_multiply(0.8));
        let mut ring: Vec<egui::Pos2> = self.corners.iter().map(|c| c.0).collect();
        ring.extend(ring.first().copied());
        painter.extend(egui::Shape::dashed_line(&ring, line, 6.0, 4.0));
        painter.line_segment([self.top, self.turn], line);
        let edge = egui::Stroke::new(1.5, palette.accent);
        for (corner, _) in &self.corners {
            let square = egui::Rect::from_center_size(*corner, egui::vec2(9.0, 9.0));
            painter.rect(
                square,
                2.0,
                palette.surface_raised,
                edge,
                egui::StrokeKind::Middle,
            );
        }
        painter.circle(self.turn, 6.0, palette.surface_raised, edge);
        // A cross of arrows: here the whole of it moves.
        painter.circle(self.shift, 9.0, palette.surface_raised, edge);
        for way in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let out = egui::vec2(way.0, way.1);
            let side = egui::vec2(way.1, way.0) * 2.0;
            let tip = self.shift + out * 6.0;
            painter.line_segment([self.shift, tip], edge);
            painter.line_segment([tip, tip - out * 2.0 + side], edge);
            painter.line_segment([tip, tip - out * 2.0 - side], edge);
        }
    }
}

/// The grid of the sketch's plane over the view: squares of a round size
/// some 24 points across, or of `step` when that is wide enough to see.
pub fn draw_grid(
    painter: &egui::Painter,
    frame: Frame<'_>,
    units_per_point: f64,
    step: Option<f64>,
    palette: &Palette,
) {
    let wanted = 24.0 * units_per_point;
    let size = step
        .filter(|s| *s >= 8.0 * units_per_point)
        .unwrap_or_else(|| {
            let decade = 10f64.powf(wanted.log10().floor());
            [1.0, 2.0, 5.0, 10.0]
                .into_iter()
                .map(|k| k * decade)
                .find(|s| *s >= wanted)
                .unwrap_or(decade * 10.0)
        });
    if !size.is_finite() || size <= 0.0 {
        return;
    }
    // What of the plane is in sight, within reason.
    let r = frame.rect;
    let reach = 1.5 * units_per_point * f64::from(r.width().max(r.height()));
    let Some(mid) = frame.to_sketch(r.center()) else {
        return;
    };
    let mut min = mid;
    let mut max = mid;
    for corner in [
        r.left_top(),
        r.right_top(),
        r.left_bottom(),
        r.right_bottom(),
    ] {
        let Some(p) = frame.to_sketch(corner) else {
            continue;
        };
        for i in 0..2 {
            let held = p[i].clamp(mid[i] - reach, mid[i] + reach);
            min[i] = min[i].min(held);
            max[i] = max[i].max(held);
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    for axis in 0..2 {
        let other = 1 - axis;
        let first = (min[axis] / size).floor() as i64;
        let last = (max[axis] / size).ceil() as i64;
        for k in first..=last.min(first + 200) {
            let stroke = if k == 0 {
                egui::Stroke::new(1.5, palette.accent.gamma_multiply(0.7))
            } else if k % 5 == 0 {
                egui::Stroke::new(1.0, palette.viewport.grid_major.gamma_multiply(0.55))
            } else {
                egui::Stroke::new(1.0, palette.viewport.grid_minor.gamma_multiply(0.35))
            };
            // In pieces, so that a line going behind the eye still shows.
            let at = |t: f64| {
                let mut p = [0.0; 2];
                p[axis] = k as f64 * size;
                p[other] = min[other] + (max[other] - min[other]) * t;
                frame.to_screen(p)
            };
            for piece in 0..8 {
                let ends = (at(f64::from(piece) / 8.0), at(f64::from(piece + 1) / 8.0));
                if let (Some(a), Some(b)) = ends {
                    painter.line_segment([a, b], stroke);
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_moves_turns_and_scales_in_steps() {
        let drag = |grip| Drag {
            grip,
            curves: Vec::new(),
            from: [10.0, 0.0],
            centre: [0.0, 0.0],
        };
        let moved = drag(Grip::Move).amount([13.4, 2.6], 1.0, 15.0);
        assert_eq!(moved.by, [3.0, 3.0]);
        let turned = drag(Grip::Turn).amount([0.3, 10.0], 0.0, 15.0);
        assert!((turned.degrees - 90.0).abs() < 1e-9);
        let scaled = drag(Grip::Scale { anchor: [0.0, 0.0] }).amount([20.0, 0.0], 0.0, 0.0);
        assert!((scaled.factor - 2.0).abs() < 1e-9);
    }
}
