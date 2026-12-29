//! The handles of what is chosen in a sketch, the same as a body's: two
//! arrows move it along the sketch's axes, the ring turns it, the middle
//! moves it freely; the corners of its box scale it.

use eframe::egui;
use shapeit_render::glam::DVec3;
use shapeit_sketch::regions;
use shapeit_sketch::{CurveId, Sketch};
use shapeit_ui_kit::Palette;

use crate::handles::{self, Handle};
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
    /// Along one axis of the sketch only.
    Slide {
        axis: usize,
    },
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
            Grip::Slide { axis } => {
                let mut by = [0.0, 0.0];
                by[axis.min(1)] = land(to[axis.min(1)] - self.from[axis.min(1)], step);
                Amount { by, ..still }
            }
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

/// Where the handles are.
pub struct Handles {
    /// The corners of the box, with the corner across from each.
    pub corners: Vec<(egui::Pos2, [f64; 2])>,
    pub centre: egui::Pos2,
    /// The arrows along the two axes and the ring, as a body has them.
    arrows: Vec<Handle>,
    /// How the arrows and the ring are drawn and taken.
    pub look: handles::Look,
}

const GRAB: f32 = 9.0;
/// How far the box stands off the curves, in points.
const MARGIN: f64 = 10.0;

/// The colour of the world axis `d` runs most along.
fn tint(d: DVec3) -> usize {
    let d = d.abs();
    if d.x >= d.y && d.x >= d.z {
        0
    } else if d.y >= d.z {
        1
    } else {
        2
    }
}

pub fn handles(
    frame: Frame<'_>,
    min: [f64; 2],
    max: [f64; 2],
    units_per_point: f64,
) -> Option<Handles> {
    let mid = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    let m = MARGIN * units_per_point;
    let (low, high) = ([min[0] - m, min[1] - m], [max[0] + m, max[1] + m]);
    let ends = [
        ([low[0], low[1]], [max[0], max[1]]),
        ([high[0], low[1]], [min[0], max[1]]),
        ([high[0], high[1]], [min[0], min[1]]),
        ([low[0], high[1]], [max[0], min[1]]),
    ];
    let corners = ends
        .into_iter()
        .map(|(at, across)| Some((frame.to_screen(at)?, across)))
        .collect::<Option<Vec<_>>>()?;
    let plane = &frame.sketch.plane;
    let world = |p: [f64; 2]| DVec3::from(plane.to_world(p));
    let origin = world(mid);
    let zero = world([0.0, 0.0]);
    let u = world([1.0, 0.0]) - zero;
    let v = world([0.0, 1.0]) - zero;
    let handle = |direction: DVec3, ring: bool, turned: f64| Handle {
        grip: handles::Grip::Depth { start: 0.0 },
        origin,
        direction,
        tint: tint(direction),
        ring,
        turned,
    };
    Some(Handles {
        corners,
        centre: frame.to_screen(mid)?,
        look: handles::Look::default(),
        arrows: vec![
            handle(u, false, 0.0),
            handle(v, false, 0.0),
            handle(u.cross(v).normalize_or_zero(), true, 0.0),
        ],
    })
}

impl Handles {
    /// What is under `at`.
    pub fn grip_at(
        &self,
        at: egui::Pos2,
        screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
    ) -> Option<Grip> {
        if self.centre.distance(at) <= GRAB {
            return Some(Grip::Move);
        }
        if let Some((_, anchor)) = self.corners.iter().find(|(c, _)| c.distance(at) <= GRAB) {
            return Some(Grip::Scale { anchor: *anchor });
        }
        handles::hit(&self.arrows, at, self.look, screen).map(|i| match i {
            0 => Grip::Slide { axis: 0 },
            1 => Grip::Slide { axis: 1 },
            _ => Grip::Turn,
        })
    }

    pub fn draw(
        &self,
        painter: &egui::Painter,
        palette: &Palette,
        screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
    ) {
        let v = palette.viewport;
        let line = egui::Stroke::new(1.0, palette.accent.gamma_multiply(0.6));
        let mut ring: Vec<egui::Pos2> = self.corners.iter().map(|c| c.0).collect();
        ring.extend(ring.first().copied());
        painter.extend(egui::Shape::dashed_line(&ring, line, 6.0, 4.0));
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
        handles::draw(
            painter,
            &self.arrows,
            None,
            self.look,
            [v.axis_x, v.axis_y, v.axis_z, palette.accent],
            (palette.on_accent, v.background_bottom.gamma_multiply(0.6)),
            screen,
        );
        painter.circle(
            self.centre,
            GRAB - 3.0,
            palette.accent,
            egui::Stroke::new(1.5, palette.on_accent),
        );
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
