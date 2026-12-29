//! Holes drilled into a flat face (plan phase 4): through or blind, with a
//! drill point or a flat bottom, plain, counterbored or countersunk. The
//! cutter is one solid of revolution, so the hole is one boolean.

use std::f64::consts::PI;

use monstertruck_modeling::*;
use serde::{Deserialize, Serialize};

use crate::body::{Body, Boolean, MAX_SIZE, MIN_SIZE};
use crate::error::{CoreError, ErrorKind, Result};

/// The included angle of a twist drill's point.
pub const DRILL_POINT: f64 = 118.0;

/// A wider part at the hole's mouth.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Head {
    /// A flat-bottomed recess for a bolt head.
    Counterbore { diameter: f64, depth: f64 },
    /// A cone for a countersunk screw; `angle` is the included angle.
    Countersink { diameter: f64, angle: f64 },
}

/// What is drilled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hole {
    pub diameter: f64,
    /// How deep the full diameter goes; none: through the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// A blind hole ends flat instead of in a drill point.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Head>,
}

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn size(name: &str, value: f64) -> Result<()> {
    if value.is_finite() && (MIN_SIZE..=MAX_SIZE).contains(&value) {
        Ok(())
    } else {
        Err(bad(format!(
            "the {name} is {value} mm; it must be from {MIN_SIZE} to {MAX_SIZE} mm"
        )))
    }
}

impl Hole {
    /// The cutter's section: points (radius, height) from the axis at the
    /// top, `above` over the face, down to the axis at the bottom. Height
    /// 0 is the face; the hole goes toward negative heights.
    fn section(&self, above: f64, through: f64) -> Result<Vec<[f64; 2]>> {
        size("diameter", self.diameter)?;
        let r = self.diameter / 2.0;
        let mut points = vec![[0.0, above]];
        match self.head {
            None => points.push([r, above]),
            Some(Head::Counterbore { diameter, depth }) => {
                size("counterbore's diameter", diameter)?;
                size("counterbore's depth", depth)?;
                if diameter <= self.diameter {
                    return Err(bad("the counterbore must be wider than the hole"));
                }
                points.extend([
                    [diameter / 2.0, above],
                    [diameter / 2.0, -depth],
                    [r, -depth],
                ]);
            }
            Some(Head::Countersink { diameter, angle }) => {
                size("countersink's diameter", diameter)?;
                if diameter <= self.diameter {
                    return Err(bad("the countersink must be wider than the hole"));
                }
                if !(angle.is_finite() && angle > 10.0 && angle < 170.0) {
                    return Err(bad("the countersink's angle must be from 10° to 170°"));
                }
                let slope = (angle.to_radians() / 2.0).tan();
                let top = diameter / 2.0 + above * slope;
                let down = (diameter / 2.0 - r) / slope;
                points.extend([[top, above], [r, -down]]);
            }
        }
        let bottom = match self.depth {
            None => -through,
            Some(depth) => {
                size("depth", depth)?;
                -depth
            }
        };
        if points.last().is_some_and(|p| p[1] <= bottom + MIN_SIZE) {
            return Err(bad("the hole is shallower than its head"));
        }
        points.push([r, bottom]);
        let tip = if self.depth.is_some() && !self.flat {
            bottom - r / (DRILL_POINT.to_radians() / 2.0).tan()
        } else {
            bottom
        };
        points.push([0.0, tip]);
        Ok(points)
    }

    /// The cutter with its axis along +Z through the origin, the face at
    /// height 0.
    fn cutter(&self, above: f64, through: f64) -> Result<Body> {
        turned(&self.section(above, through)?)
    }
}

/// The body of revolution about Z whose section, points (radius, height),
/// goes from the axis at the top to the axis at the bottom.
pub(crate) fn turned(section: &[[f64; 2]]) -> Result<Body> {
    let vertices: Vec<Vertex> = section
        .iter()
        .map(|p| builder::vertex(Point3::new(p[0], 0.0, p[1])))
        .collect();
    let wire: Wire = vertices
        .windows(2)
        .map(|w| builder::line(&w[0], &w[1]))
        .collect();
    let shell = builder::revolve_wire(
        &wire,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        4,
    );
    Body::checked(Solid::new(vec![shell]))
}

impl Body {
    /// Drills `hole` into the flat face nearest `at`, square to it, with
    /// its axis through `at`.
    pub fn hole(&self, at: [f64; 3], hole: &Hole, reach: f64) -> Result<Body> {
        let normal = self.flat_face_normal(at, reach)?;
        let n = Vector3::new(normal[0], normal[1], normal[2]);
        // Through: past the far side of the body's box.
        let (min, max) = self.bounding_box();
        let mut through: f64 = 0.0;
        for i in 0..8 {
            let corner = Vector3::new(
                if i & 1 == 0 { min[0] } else { max[0] },
                if i & 2 == 0 { min[1] } else { max[1] },
                if i & 4 == 0 { min[2] } else { max[2] },
            );
            through = through.max((Vector3::new(at[0], at[1], at[2]) - corner).dot(n));
        }
        let extent = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
        let margin = (extent * 0.05).max(0.5);
        let cutter = hole.cutter(margin, through + margin)?;
        // Turn +Z onto the face's outward normal, then move to `at`.
        let cutter = cutter.z_onto(n)?;
        // The rules for faces that go round spoil holes drilled into a
        // simple body; a large one is not cut exactly without them.
        let seams = !self.is_simple();
        self.combined(Boolean::Difference, &cutter.translated(at), seams)
    }

    /// The body turned about the origin so that +Z points along `n` (unit).
    pub(crate) fn z_onto(&self, n: Vector3) -> Result<Body> {
        let z = Vector3::unit_z();
        let cos = z.dot(n).clamp(-1.0, 1.0);
        if cos > 1.0 - 1e-12 {
            Ok(self.clone())
        } else if cos < -1.0 + 1e-12 {
            self.rotated([0.0; 3], [1.0, 0.0, 0.0], 180.0)
        } else {
            let axis = z.cross(n);
            self.rotated([0.0; 3], [axis.x, axis.y, axis.z], cos.acos() * 180.0 / PI)
        }
    }
}
