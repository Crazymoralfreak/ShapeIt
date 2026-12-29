//! Flat profiles — the regions of a sketch — and the bodies swept from
//! them: extruded along the plane's normal or revolved about a line in the
//! plane. A profile knows nothing of sketches; the document turns a
//! sketch's regions into profiles.

use std::f64::consts::{FRAC_PI_2, TAU};

use monstertruck_modeling::*;
use serde::{Deserialize, Serialize};

use crate::body::{Body, MAX_SIZE, MIN_SIZE};
use crate::error::{CoreError, ErrorKind, Result};

/// A piece of a loop, in the plane's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Segment {
    Line {
        a: [f64; 2],
        b: [f64; 2],
    },
    /// Counter-clockwise when `sweep` is positive; angles in radians.
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

impl Segment {
    /// The point a fraction `t` along the piece.
    pub(crate) fn point(&self, t: f64) -> [f64; 2] {
        self.at(t)
    }

    fn at(&self, t: f64) -> [f64; 2] {
        match *self {
            Segment::Line { a, b } => [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])],
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let angle = start + t * sweep;
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ]
            }
        }
    }
}

/// A flat area: an outer loop counter-clockwise and holes clockwise, on a
/// plane with its origin and two unit axes at a right angle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub origin: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
    pub outer: Vec<Segment>,
    #[serde(default)]
    pub holes: Vec<Vec<Segment>>,
}

/// How far an extrusion goes, in mm along the plane's normal.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Extent {
    /// One way; a negative distance goes against the normal.
    Distance { distance: f64 },
    /// Half each way.
    Symmetric { distance: f64 },
    /// `forward` along the normal and `backward` against it.
    TwoSides { forward: f64, backward: f64 },
    /// Through every body in the way: against the normal, or along it when
    /// `forward`. The document turns it into a distance before building.
    ThroughAll {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        forward: bool,
    },
}

impl Extent {
    /// Where the extrusion starts and ends along the normal.
    fn span(self) -> Result<(f64, f64)> {
        let (from, to) = match self {
            Extent::Distance { distance } => (0.0_f64.min(distance), 0.0_f64.max(distance)),
            Extent::Symmetric { distance } => (-distance / 2.0, distance / 2.0),
            Extent::TwoSides { forward, backward } => (-backward, forward),
            Extent::ThroughAll { .. } => {
                return Err(CoreError::new(
                    ErrorKind::InvalidInput,
                    "through all needs the bodies it goes through",
                ));
            }
        };
        let length = to - from;
        if !length.is_finite() || length < MIN_SIZE || from.abs() > MAX_SIZE || to.abs() > MAX_SIZE
        {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("the extrusion is {length} mm long; it needs at least {MIN_SIZE} mm"),
            ));
        }
        Ok((from, to))
    }
}

impl Profile {
    pub fn normal(&self) -> [f64; 3] {
        let (x, y) = (self.x_axis, self.y_axis);
        [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ]
    }

    /// A point of the plane in space.
    pub(crate) fn world_point(&self, p: [f64; 2]) -> [f64; 3] {
        let w = self.world(p);
        [w.x, w.y, w.z]
    }

    fn world(&self, p: [f64; 2]) -> Point3 {
        Point3::new(
            self.origin[0] + p[0] * self.x_axis[0] + p[1] * self.y_axis[0],
            self.origin[1] + p[0] * self.x_axis[1] + p[1] * self.y_axis[1],
            self.origin[2] + p[0] * self.x_axis[2] + p[1] * self.y_axis[2],
        )
    }

    fn check(&self) -> Result<()> {
        let all = self.outer.iter().chain(self.holes.iter().flatten());
        for s in all {
            let ok = match *s {
                Segment::Line { a, b } => a.iter().chain(&b).all(|v| v.is_finite()),
                Segment::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    center.iter().all(|v| v.is_finite())
                        && radius.is_finite()
                        && radius >= MIN_SIZE / 2.0
                        && start.is_finite()
                        && sweep.is_finite()
                        && sweep.abs() <= TAU + 1e-9
                }
            };
            if !ok {
                return Err(CoreError::new(
                    ErrorKind::InvalidInput,
                    "the profile has a segment that is not a usable line or arc",
                ));
            }
        }
        if self.outer.is_empty() {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the profile has no outline",
            ));
        }
        Ok(())
    }

    /// The flat face, its normal along the plane's normal.
    fn face(&self) -> Result<Face> {
        self.check()?;
        let mut wires = vec![self.wire(&self.outer)?];
        for hole in &self.holes {
            wires.push(self.wire(hole)?);
        }
        let face: Face = builder::try_attach_plane(wires).map_err(|e| {
            CoreError::new(ErrorKind::InvalidInput, format!("the profile's face: {e}"))
        })?;
        // The kernel picks the plane's side from the wire; turn the face
        // to the sketch's normal. On a plane every point has one normal.
        let n = self.normal();
        let normal = Vector3::new(n[0], n[1], n[2]);
        let face_normal = face.oriented_surface().normal(0.0, 0.0);
        Ok(if face_normal.dot(normal) < 0.0 {
            face.inverse()
        } else {
            face
        })
    }

    /// A closed wire through the loop; arcs are split into quarters at most
    /// so a full circle has vertices to close on.
    fn wire(&self, segments: &[Segment]) -> Result<Wire> {
        let mut pieces: Vec<([f64; 2], Option<[f64; 2]>)> = Vec::new();
        for s in segments {
            match *s {
                Segment::Line { a, .. } => pieces.push((a, None)),
                Segment::Arc { sweep, .. } => {
                    let n = ((sweep.abs() / FRAC_PI_2).ceil() as usize).max(1);
                    for i in 0..n {
                        let t0 = i as f64 / n as f64;
                        let t1 = (i as f64 + 0.5) / n as f64;
                        pieces.push((s.at(t0), Some(s.at(t1))));
                    }
                }
            }
        }
        // Drop pieces too short to be an edge (a loop's ends meet within
        // rounding).
        let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < MIN_SIZE / 10.0;
        let mut kept: Vec<([f64; 2], Option<[f64; 2]>)> = Vec::new();
        for (i, piece) in pieces.iter().enumerate() {
            let next = pieces[(i + 1) % pieces.len()].0;
            if !close(piece.0, next) {
                kept.push(*piece);
            }
        }
        if kept.len() < 2 || (kept.len() == 2 && kept.iter().all(|p| p.1.is_none())) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "a loop of the profile encloses no area",
            ));
        }
        let vertices: Vec<Vertex> = kept
            .iter()
            .map(|p| builder::vertex(self.world(p.0)))
            .collect();
        let mut wire = Wire::new();
        for (i, piece) in kept.iter().enumerate() {
            let (v0, v1) = (&vertices[i], &vertices[(i + 1) % vertices.len()]);
            let edge = match piece.1 {
                None => builder::line(v0, v1),
                Some(mid) => builder::try_circle_arc(v0, v1, self.world(mid)).map_err(|e| {
                    CoreError::new(
                        ErrorKind::InvalidInput,
                        format!("an arc of the profile: {e}"),
                    )
                })?,
            };
            wire.push_back(edge);
        }
        Ok(wire)
    }

    /// The body swept along the normal.
    pub fn extrude(&self, extent: Extent) -> Result<Body> {
        let (from, to) = extent.span()?;
        let n = self.normal();
        let normal = Vector3::new(n[0], n[1], n[2]);
        let face = builder::translated(&self.face()?, normal * from);
        let solid: Solid = builder::extrude(&face, normal * (to - from));
        Body::checked(solid)
    }

    /// The body swept about the line through `axis_point` along
    /// `axis_direction` (both in the plane's coordinates) by `degrees`,
    /// counter-clockwise looking against the axis. 360 or more makes a
    /// closed ring. The profile must lie on one side of the axis.
    pub fn revolve(
        &self,
        axis_point: [f64; 2],
        axis_direction: [f64; 2],
        degrees: f64,
    ) -> Result<Body> {
        let length = axis_direction[0].hypot(axis_direction[1]);
        if !(length.is_finite() && length > 1e-12) || !axis_point.iter().all(|v| v.is_finite()) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the axis has no direction",
            ));
        }
        if !degrees.is_finite() || degrees.abs() < 1e-6 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("{degrees}° is not an angle to revolve by"),
            ));
        }
        let u = [axis_direction[0] / length, axis_direction[1] / length];
        // Which side of the axis each point is on: the cross product's sign.
        let side = |p: [f64; 2]| u[0] * (p[1] - axis_point[1]) - u[1] * (p[0] - axis_point[0]);
        let mut sides = (0_usize, 0_usize);
        for s in self.outer.iter() {
            for i in 0..=8 {
                let d = side(s.at(i as f64 / 8.0));
                if d > MIN_SIZE / 10.0 {
                    sides.0 += 1;
                } else if d < -MIN_SIZE / 10.0 {
                    sides.1 += 1;
                }
            }
        }
        if sides.0 > 0 && sides.1 > 0 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the profile crosses the axis; it must lie on one side of it",
            ));
        }
        if sides.0 == 0 && sides.1 == 0 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the profile lies on the axis",
            ));
        }
        let origin = self.world(axis_point);
        let tip = self.world([axis_point[0] + u[0], axis_point[1] + u[1]]);
        let mut axis = tip - origin;
        // The face moves where its normal points: the turn's direction at
        // the profile must agree with it. A profile on the right of the axis
        // moves along -normal when turning counter-clockwise about it.
        let left = sides.0 > 0;
        let mut face = self.face()?;
        if degrees < 0.0 {
            axis = -axis;
        }
        let forward = left == (degrees > 0.0);
        if !forward {
            face = face.inverse();
        }
        let turn = degrees.abs();
        if turn > 360.0 + 1e-9 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("{degrees}° is more than a full turn"),
            ));
        }
        let sweep = if turn >= 360.0 - 1e-9 {
            builder::SweepAngle::Closed
        } else {
            builder::SweepAngle::Partial(Rad(turn.to_radians()))
        };
        let division = ((turn / 90.0).ceil() as usize).clamp(1, 4);
        let solid: Solid = builder::revolve(&face, origin, axis, sweep, division);
        Body::checked(crate::seated::with_planes(&solid).unwrap_or(solid))
    }
}
