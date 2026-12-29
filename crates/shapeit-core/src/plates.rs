//! Lugs on a plate: a round pin as thick as the plate, over its edge, united
//! with it. Both ends of the pin lie in the plate's own faces, which the
//! kernel does not take. The answer is a plate again, so it is found on the
//! outline alone: the part of it under the pin gives way to the pin's arc.
//! A hole through a plate is one more outline in the same way.

use std::f64::consts::{FRAC_PI_2, TAU};

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Shape};
use crate::seated::flat;

/// How far apart two points may be and still be one, mm.
const NEAR: f64 = 1e-6;

/// How far from every edge of a plate a hole in it must be, mm.
const CLEAR: f64 = 0.05;

/// Where a crossing is looked for along each piece of the outline.
const STEPS: u32 = 64;

/// A round pin: the middle of one end, the way to the other, and its sizes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pin {
    pub base: Point3,
    pub axis: Vector3,
    pub radius: f64,
    pub height: f64,
}

/// The two faces of a plate square to `axis`, the upper one first; `None`
/// when the body is anything but its outline drawn along `axis`.
pub(crate) fn faces_of(plate: &Shell, axis: Vector3) -> Option<(Face, Face)> {
    let (mut upper, mut lower) = (None, None);
    let mut walls = 0;
    for face in plate.face_iter() {
        let along = match face.oriented_surface() {
            Surface::Plane(plane) => plane.normal().dot(axis),
            _ => 0.0,
        };
        let slot = if along > 1.0 - 1e-9 {
            &mut upper
        } else if along < -1.0 + 1e-9 {
            &mut lower
        } else {
            let [wire] = face.boundaries().try_into().ok()?;
            let wire: Wire = wire;
            (wire.len() == 4).then_some(())?;
            walls += 1;
            continue;
        };
        if slot.replace(face.clone()).is_some() {
            return None;
        }
    }
    let (upper, lower) = (upper?, lower?);
    let corners = |face: &Face| -> Vec<Point3> {
        let wires = face.boundaries();
        let edges = wires.iter().flat_map(|w| w.edge_iter());
        edges.map(|e| e.front().point()).collect()
    };
    let (above, below) = (corners(&upper), corners(&lower));
    let drop = axis * (above.first()? - below.first()?).dot(axis);
    let straight = above.len() == walls
        && below.len() == walls
        && (above.iter()).all(|p| below.iter().any(|q| (p - drop).distance(*q) < NEAR));
    straight.then_some((upper, lower))
}

/// An edge left by a boolean as a line, when it is straight. The kernel
/// keeps it as where two surfaces cross and cannot draw that along.
fn plain(curve: &Curve) -> Option<Curve> {
    let Curve::IntersectionCurve(_) = curve else {
        return Some(curve.clone());
    };
    let (from, to) = curve.range_tuple();
    let (a, b) = (curve.subs(from), curve.subs(to));
    let along = (b - a).normalize();
    let straight = (0..=STEPS).all(|k| {
        let way = curve.subs(from + (to - from) * f64::from(k) / f64::from(STEPS)) - a;
        (way - along * way.dot(along)).magnitude() < NEAR
    });
    straight.then_some(Curve::Line(Line(a, b)))
}

/// The plate of these outlines of its upper face.
fn drawn_down(wires: Vec<Wire>, axis: Vector3, height: f64) -> Option<Solid> {
    let wires = (wires.iter())
        .map(|w| w.try_mapped(|p| Some(*p), plain))
        .collect::<Option<Vec<Wire>>>()?;
    let face: Face = builder::try_attach_plane(wires).ok()?;
    let face = if face.oriented_surface().normal(0.0, 0.0).dot(axis) < 0.0 {
        face.inverse()
    } else {
        face
    };
    let up = axis * height;
    Some(builder::extrude(&builder::translated(&face, -up), up))
}

/// How far up the pin a face square to it is.
fn level(face: &Face, pin: Pin) -> Option<f64> {
    let wires = face.boundaries();
    let p = wires.first()?.front_vertex()?.point();
    Some((p - pin.base).dot(pin.axis))
}

/// The plate with the outline of `tool`, a plate the same way round that
/// goes right through it, as one more hole.
fn with_hole(plate: &Solid, tool: &Shell) -> Option<Solid> {
    let [shell] = plate.boundaries().as_slice() else {
        return None;
    };
    let (axis, (upper, lower), (above, below)) =
        tool.face_iter()
            .find_map(|face| match face.oriented_surface() {
                Surface::Plane(plane) => {
                    let axis = plane.normal();
                    Some((axis, faces_of(shell, axis)?, faces_of(tool, axis)?))
                }
                _ => None,
            })?;
    let level = |face: &Face| {
        let wires = face.boundaries();
        let p = wires.first()?.front_vertex()?.point();
        Some(p.to_vec().dot(axis))
    };
    let (top, bottom) = (level(&upper)?, level(&lower)?);
    let from = level(&above)?;
    if from < top - NEAR || level(&below)? > bottom + NEAR {
        return None;
    }
    let cap = builder::translated(&above, axis * (top - from));
    if !flat(&upper)?.holds(&flat(&cap)?, CLEAR) {
        return None;
    }
    let mut wires = upper.boundaries();
    wires.extend(cap.boundaries().iter().map(Wire::inverse));
    drawn_down(wires, axis, top - bottom)
}

/// The plate with the pin at its edge.
fn with_lug(plate: &Solid, pin: Pin) -> Option<Solid> {
    let [shell] = plate.boundaries().as_slice() else {
        return None;
    };
    let (upper, lower) = faces_of(shell, pin.axis)?;
    if level(&lower, pin)?.abs() > NEAR || (level(&upper, pin)? - pin.height).abs() > NEAR {
        return None;
    }
    let centre = pin.base + pin.axis * pin.height;
    // How far a point of the upper face is outside the pin.
    let out = |p: Point3| p.distance(centre) - pin.radius;
    let mut kept: Vec<Wire> = Vec::new();
    let mut opened: Option<Vec<(Curve, bool)>> = None;
    for wire in upper.boundaries() {
        let mut pieces = Vec::new();
        for edge in wire.edge_iter() {
            let mut rest = edge.oriented_curve();
            let (from, to) = rest.range_tuple();
            let at = |k: u32| from + (to - from) * f64::from(k) / f64::from(STEPS);
            if out(rest.subs(from)).abs() < NEAR {
                return None;
            }
            let mut crossings = Vec::new();
            for k in 0..STEPS {
                let (mut low, mut high) = (at(k), at(k + 1));
                let side = out(rest.subs(low)) > 0.0;
                if side == (out(rest.subs(high)) > 0.0) {
                    continue;
                }
                for _ in 0..60 {
                    let middle = f64::midpoint(low, high);
                    if (out(rest.subs(middle)) > 0.0) == side {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                crossings.push((f64::midpoint(low, high), side));
            }
            // From the end back. A straight line counts from 0 to 1 however
            // much of it is left, an arc keeps its own count.
            let mut left = to;
            let mut side = out(rest.subs(to)) > 0.0;
            let mut cut = Vec::new();
            for (t, before) in crossings.into_iter().rev() {
                let (low, high) = rest.range_tuple();
                let at = low + (high - low) * (t - from) / (left - from);
                cut.push((rest.cut(at), side));
                left = t;
                side = before;
            }
            cut.push((rest, side));
            pieces.extend(cut.into_iter().rev());
        }
        if pieces.iter().all(|p| p.1) {
            kept.push(wire);
        } else if pieces.iter().any(|p| p.1) && opened.replace(pieces).is_none() {
            // The one outline the pin goes over.
        } else {
            return None;
        }
    }
    let mut pieces = opened?;
    let n = pieces.len();
    let starts: Vec<usize> = (0..n)
        .filter(|&i| pieces[i].1 && !pieces[(i + n - 1) % n].1)
        .collect();
    let [start] = starts.as_slice() else {
        return None;
    };
    pieces.rotate_left(*start);
    let outside: Vec<Curve> = (pieces.into_iter())
        .take_while(|p| p.1)
        .map(|p| p.0)
        .collect();
    // From the end of what is left round the pin to its start, the way the
    // outline goes: counter-clockwise about the upper face's normal.
    let first = outside.first()?.subs(outside.first()?.range_tuple().0);
    let last = outside.last()?.subs(outside.last()?.range_tuple().1);
    let u = (last - centre).normalize();
    let v = pin.axis.cross(u);
    let sweep = (first - centre)
        .dot(v)
        .atan2((first - centre).dot(u))
        .rem_euclid(TAU);
    let on = |angle: f64| centre + (u * angle.cos() + v * angle.sin()) * pin.radius;
    let parts = (sweep / FRAC_PI_2).ceil().max(1.0);

    let start = builder::vertex(first);
    let mut from = start.clone();
    let mut wire = Wire::new();
    for curve in outside {
        let to = builder::vertex(curve.subs(curve.range_tuple().1));
        wire.push_back(Edge::try_new(&from, &to, curve).ok()?);
        from = to;
    }
    for k in 0..parts as u32 {
        let part = sweep / parts;
        let to = if f64::from(k + 1) >= parts {
            start.clone()
        } else {
            builder::vertex(on(part * f64::from(k + 1)))
        };
        let through = on(part * (f64::from(k) + 0.5));
        wire.push_back(builder::try_circle_arc(&from, &to, through).ok()?);
        from = to;
    }
    let mut wires = vec![wire];
    wires.extend(kept);
    drawn_down(wires, pin.axis, pin.height)
}

impl Body {
    /// This plate united with round pins of its own thickness over its edge;
    /// `None` when that is not what the two are.
    pub(crate) fn with_lugs(&self, pins: &Body) -> Option<Body> {
        let (Shape::Exact(_), Shape::Exact(tool)) = (&self.shape, &pins.shape) else {
            return None;
        };
        (tool.boundaries().iter()).try_fold(self.clone(), |body, shell| {
            let Shape::Exact(plate) = &body.shape else {
                return None;
            };
            // Cheap to tell, unlike how round the pin is.
            let end = shell.face_iter().find_map(|f| match f.oriented_surface() {
                Surface::Plane(plane) => Some(plane.normal()),
                _ => None,
            })?;
            let [only] = plate.boundaries().as_slice() else {
                return None;
            };
            faces_of(only, end)?;
            let pin = Body::checked(Solid::new(vec![shell.clone()])).ok()?;
            let joined = Body::checked(with_lug(plate, pin.round_pin()?)?).ok()?;
            body.sound(&pin, Boolean::Union, &joined).then_some(joined)
        })
    }

    /// This plate with holes where the parts of `tool` go right through it,
    /// each clear of the edges; `None` when that is not what the two are.
    pub(crate) fn pierced(&self, tool: &Body) -> Option<Body> {
        let (Shape::Exact(plate), Shape::Exact(cutter)) = (&self.shape, &tool.shape) else {
            return None;
        };
        let mut parts = cutter.boundaries().iter();
        let made = parts.try_fold(plate.clone(), |plate, part| with_hole(&plate, part))?;
        let made = Body::checked(made).ok()?;
        self.sound(tool, Boolean::Difference, &made).then_some(made)
    }
}
