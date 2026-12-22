//! Handles on the selection (plan Д-39): an arrow on a flat face pushes or
//! pulls it, a grip on edges rounds them, three arrows on a body move it.
//! A drag drives the same operation card as the menu, so a handle, the
//! card, the chat and MCP make the same step.

use eframe::egui::{self, Color32, Pos2, Stroke};
use shapeit_core::measure::{EdgeShape, FaceShape, Measure};
use shapeit_document::StepId;
use shapeit_document::commands::Part;
use shapeit_render::glam::DVec3;

use crate::document::Workspace;
use crate::feature_card::Kind;

/// The arrow's length on screen, in points.
pub const ARROW: f32 = 70.0;
/// The grip at the arrow's end: a circle of this radius is drawn and a
/// wider one takes the pointer, at least 8 mm across on a 96 dpi screen.
pub const GRIP: f32 = 9.0;
pub const REACH: f32 = 16.0;

/// What a handle does.
#[derive(Clone, Debug, PartialEq)]
pub enum Grip {
    PushPull { body: StepId, at: [f64; 3] },
    Move { body: StepId, axis: usize },
    Fillet { body: StepId, edges: Vec<[f64; 3]> },
}

impl Grip {
    /// The operation card the drag drives.
    pub fn kind(&self) -> Kind {
        match self {
            Grip::PushPull { body, at } => Kind::PushPull {
                body: *body,
                at: *at,
            },
            Grip::Move { body, axis } => Kind::Move {
                body: *body,
                axis: *axis,
            },
            Grip::Fillet { body, edges } => Kind::Fillet {
                body: *body,
                edges: edges.clone(),
            },
        }
    }

    /// A rounding cannot go below zero; the others go both ways.
    pub fn least(&self) -> Option<f64> {
        matches!(self, Grip::Fillet { .. }).then_some(0.0)
    }

    /// "R " before a radius.
    pub fn prefix(&self) -> &'static str {
        match self {
            Grip::Fillet { .. } => "R ",
            _ => "",
        }
    }
}

/// A handle: dragging along `direction` from `origin` changes the value.
#[derive(Clone, Debug)]
pub struct Handle {
    pub grip: Grip,
    pub origin: DVec3,
    pub direction: DVec3,
    /// Which colour: 0–2 the axes, 3 the accent.
    pub tint: usize,
}

/// The handles of what is selected.
pub fn of_selection(workspace: &Workspace) -> Vec<Handle> {
    let parts = &workspace.parts;
    if parts.is_empty() {
        return match workspace.selection.iter().collect::<Vec<_>>().as_slice() {
            [body] => body_handles(workspace, **body),
            _ => Vec::new(),
        };
    }
    let body = parts[0].0;
    if parts.iter().any(|(b, _)| *b != body) {
        return Vec::new();
    }
    match parts.as_slice() {
        [(_, part @ Part::Face(_))] => face_handle(workspace, body, *part).into_iter().collect(),
        _ if parts.iter().all(|(_, p)| matches!(p, Part::Edge(_))) => {
            fillet_handle(workspace, body).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

fn face_handle(workspace: &Workspace, body: StepId, part: Part) -> Option<Handle> {
    let measured = workspace.measure(body, part)?;
    let Measure::Face {
        shape: FaceShape::Plane { normal, .. },
        at,
        ..
    } = measured.measure
    else {
        return None;
    };
    Some(Handle {
        grip: Grip::PushPull { body, at },
        origin: DVec3::from(at),
        direction: DVec3::from(normal).normalize_or_zero(),
        tint: 3,
    })
}

/// The middle of the body's box.
fn centre(workspace: &Workspace, body: StepId) -> Option<DVec3> {
    let mesh = workspace.built.meshes.get(&body)?;
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for p in &mesh.positions {
        let p = DVec3::from(p.map(f64::from));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    lo.is_finite().then_some((lo + hi) / 2.0)
}

fn body_handles(workspace: &Workspace, body: StepId) -> Vec<Handle> {
    let Some(origin) = centre(workspace, body) else {
        return Vec::new();
    };
    (0..3)
        .map(|axis| Handle {
            grip: Grip::Move { body, axis },
            origin,
            direction: DVec3::AXES[axis],
            tint: axis,
        })
        .collect()
}

/// One grip for all the selected edges, on the first, pointing into the
/// body across the edge: dragging it in makes the radius larger.
fn fillet_handle(workspace: &Workspace, body: StepId) -> Option<Handle> {
    let mesh = workspace.built.meshes.get(&body)?;
    let edges: Vec<[f64; 3]> = workspace
        .parts
        .iter()
        .filter_map(|(_, p)| match p {
            Part::Edge(k) => crate::picking::edge_middle(mesh, *k),
            _ => None,
        })
        .collect();
    let first = *workspace.parts.first().map(|(_, p)| p)?;
    let measured = workspace.measure(body, first)?;
    let Measure::Edge { at, shape, .. } = measured.measure else {
        return None;
    };
    let at = DVec3::from(at);
    let inward = centre(workspace, body)? - at;
    let direction = match shape {
        EdgeShape::Line { start, end } => {
            let t = (DVec3::from(end) - DVec3::from(start)).normalize_or_zero();
            inward - t * inward.dot(t)
        }
        EdgeShape::Circle { centre, axis, .. } => {
            // Toward the circle's centre, in its plane.
            let a = DVec3::from(axis).normalize_or_zero();
            let to = DVec3::from(centre) - at;
            to - a * to.dot(a)
        }
        EdgeShape::Curve => inward,
    }
    .normalize_or_zero();
    (direction != DVec3::ZERO && !edges.is_empty()).then_some(Handle {
        grip: Grip::Fillet { body, edges },
        origin: at,
        direction,
        tint: 3,
    })
}

/// Where a handle is on screen: its base and the grip at its end. `None`
/// when it points at the viewer and could not be dragged along.
pub fn on_screen(handle: &Handle, screen: &impl Fn(DVec3) -> Option<Pos2>) -> Option<(Pos2, Pos2)> {
    let base = screen(handle.origin)?;
    // A small step along the axis, so the arrow's length is in points
    // whatever the zoom.
    let ahead = screen(handle.origin + handle.direction)?;
    let d = ahead - base;
    let length = d.length();
    if length < 1e-3 {
        return None;
    }
    let along = d / length;
    // An axis nearly toward the viewer: the arrow would be a dot.
    let towards = screen(handle.origin + handle.direction * 1e-3)
        .map(|p| (p - base).length() / 1e-3)
        .unwrap_or(length);
    if towards < 0.05 {
        return None;
    }
    Some((base, base + along * ARROW))
}

/// The handle whose grip is under `pointer`.
pub fn hit(
    handles: &[Handle],
    pointer: Pos2,
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) -> Option<usize> {
    handles
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let (base, tip) = on_screen(h, screen)?;
            // The grip, or the arrow's shaft.
            let d = segment_distance(pointer, base + (tip - base) * 0.3, tip);
            (d <= REACH).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

/// The point along the handle's line nearest the ray from `origin` along
/// `direction`, as the distance from the handle's origin.
pub fn along(handle: &Handle, origin: DVec3, direction: DVec3) -> Option<f64> {
    let u = handle.direction;
    let w = handle.origin - origin;
    let (b, d, e) = (u.dot(direction), u.dot(w), direction.dot(w));
    let denominator = 1.0 - b * b;
    (denominator > 1e-9).then(|| (b * e - d) / denominator)
}

/// A drag of `moved` millimetres, snapped: to `step` by default, to a
/// tenth of it with Shift, not at all with Ctrl.
pub fn snapped(moved: f64, step: f64, fine: bool, free: bool) -> f64 {
    if free || step <= 0.0 {
        return moved;
    }
    let step = if fine { step / 10.0 } else { step };
    (moved / step).round() * step
}

/// The grid step of a drag in millimetres for the document's units.
pub fn step(units: shapeit_document::Units) -> f64 {
    use shapeit_document::Units;
    match units {
        Units::Mm | Units::Cm => 1.0,
        Units::M => 10.0,
        Units::In => 25.4 / 16.0,
    }
}

/// Draws the handles; the one under the pointer or dragged is brighter.
pub fn draw(
    painter: &egui::Painter,
    handles: &[Handle],
    hot: Option<usize>,
    colours: [Color32; 4],
    // A ring and chevron on the grip, a halo under the arrow.
    (outline, halo): (Color32, Color32),
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) {
    for (i, h) in handles.iter().enumerate() {
        let Some((base, tip)) = on_screen(h, screen) else {
            continue;
        };
        let colour = colours[h.tint.min(3)];
        let (width, radius) = if hot == Some(i) {
            (3.5, GRIP + 2.0)
        } else {
            (2.5, GRIP)
        };
        let shadow = Stroke::new(width + 2.0, halo);
        painter.line_segment([base, tip], shadow);
        painter.line_segment([base, tip], Stroke::new(width, colour));
        painter.circle(tip, radius, colour, Stroke::new(1.5, outline));
        // A chevron in the grip shows which way is "more".
        let d = (tip - base).normalized();
        let n = egui::vec2(-d.y, d.x);
        let c = tip + d * 2.0;
        let chevron = [c - d * 4.0 + n * 4.0, c, c - d * 4.0 - n * 4.0];
        painter.line(chevron.to_vec(), Stroke::new(1.5, outline));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drags_snap_to_the_grid() {
        assert!((snapped(12.34, 1.0, false, false) - 12.0).abs() < 1e-9);
        assert!((snapped(12.34, 1.0, true, false) - 12.3).abs() < 1e-9);
        assert!((snapped(12.34, 1.0, false, true) - 12.34).abs() < 1e-9);
    }

    #[test]
    fn a_ray_meets_the_handle_line() {
        let h = Handle {
            grip: Grip::Move {
                body: StepId(1),
                axis: 2,
            },
            origin: DVec3::ZERO,
            direction: DVec3::Z,
            tint: 2,
        };
        // A ray along X through z = 7 crosses the Z axis at 7.
        let t = along(&h, DVec3::new(-50.0, 0.0, 7.0), DVec3::X).unwrap_or(0.0);
        assert!((t - 7.0).abs() < 1e-9);
        // A ray along the axis has no single nearest point.
        assert!(along(&h, DVec3::new(0.0, 0.0, -5.0), DVec3::Z).is_none());
    }
}
