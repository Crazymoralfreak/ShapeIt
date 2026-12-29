//! Splitting a body by a plane and scaling it (plan phase 4, the Split
//! Body and Scale tools).

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Primitive, Shape};
use crate::error::{CoreError, ErrorKind, Result};

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

impl Body {
    /// The body made `factor` times larger about the point `about`.
    pub fn scaled(&self, about: [f64; 3], factor: f64) -> Result<Body> {
        self.scaled_along(about, factor, [true; 3])
    }

    /// The same along the `axes` marked alone: the others stay as they are.
    pub fn scaled_along(&self, about: [f64; 3], factor: f64, axes: [bool; 3]) -> Result<Body> {
        if !factor.is_finite() || factor <= 1e-6 || factor > 1e6 {
            return Err(bad("the scale must be a number above zero"));
        }
        crate::body::check_position(about)?;
        let by = axes.map(|on| if on { factor } else { 1.0 });
        let shape = match &self.shape {
            Shape::Exact(solid) => Shape::Exact(builder::scaled(
                solid,
                Point3::new(about[0], about[1], about[2]),
                Vector3::new(by[0], by[1], by[2]),
            )),
            Shape::Faceted(f) => {
                let t = |i: usize| about[i] * (1.0 - by[i]);
                Shape::Faceted(f.transformed([
                    [by[0], 0.0, 0.0, t(0)],
                    [0.0, by[1], 0.0, t(1)],
                    [0.0, 0.0, by[2], t(2)],
                ]))
            }
        };
        let body = Body {
            shape,
            shown: Default::default(),
        };
        body.check_extent()?;
        Ok(body)
    }

    /// The parts of the body on each side of the plane through `point`
    /// with `normal`: first the side the normal points to.
    pub fn split(&self, point: [f64; 3], normal: [f64; 3]) -> Result<(Body, Body)> {
        crate::body::check_position(point)?;
        let n = Vector3::new(normal[0], normal[1], normal[2]);
        if !n.magnitude().is_finite() || n.magnitude() < 1e-9 {
            return Err(bad("the plane needs a direction"));
        }
        let n = n.normalize();
        let (min, max) = self.bounding_box();
        // Every distance from the plane to the far corner of the body.
        let reach = (0..8)
            .map(|k| {
                let c = [0, 1, 2].map(|i| if k >> i & 1 == 1 { max[i] } else { min[i] });
                (0..3)
                    .map(|i| (c[i] - point[i]).powi(2))
                    .sum::<f64>()
                    .sqrt()
            })
            .fold(0.0, f64::max);
        let r = reach * 1.5 + 1.0;
        let half = Primitive::Box {
            size: [2.0 * r, 2.0 * r, r],
        }
        .build([-r, -r, 0.0])?;
        let misses = || bad("the plane does not cut the body");
        // A plane with body on both sides does cut it: a failure then is
        // the kernel's own and is reported as such.
        let along = |c: [f64; 3]| (0..3).map(|i| (c[i] - point[i]) * n[i]).sum::<f64>();
        let corners =
            (0..8).map(|k| along([0, 1, 2].map(|i| if k >> i & 1 == 1 { max[i] } else { min[i] })));
        let (low, high) = corners.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), d| {
            (l.min(d), h.max(d))
        });
        let crosses = low < -1e-6 && high > 1e-6;
        let side = |b: Result<Body>| -> Result<Body> {
            let b = b.map_err(|e| if crosses { e } else { misses() })?;
            if b.mass_properties(0.1).volume.abs() < 1e-6 {
                return Err(misses());
            }
            Ok(b)
        };
        // Both parts, the plane `shift` along its normal. The part below is
        // what the box leaves, or else what the box turned over holds.
        let parts = |shift: f64| -> Result<(Body, Body)> {
            let at = [0, 1, 2].map(|i| point[i] + n[i] * shift);
            let tool = |to: Vector3| -> Result<Body> { Ok(half.z_onto(to)?.translated(at)) };
            let above = side(self.boolean(Boolean::Intersection, &tool(n)?))?;
            let below = side(self.boolean(Boolean::Difference, &tool(n)?))
                .or_else(|e| side(self.boolean(Boolean::Intersection, &tool(-n)?)).or(Err(e)))?;
            Ok((above, below))
        };
        let failed = match parts(0.0) {
            Ok(both) => return Ok(both),
            Err(e) if !crosses => return Err(e),
            Err(e) => e,
        };
        // The plane may run along seams of the faces, which the kernel
        // cannot cut; a few microns aside it can. Exact parts are best.
        let mut meshed = None;
        for shift in [0.001, -0.001, 0.01, -0.01, 0.05, -0.05] {
            if let Ok((above, below)) = parts(shift) {
                if above.is_exact() && below.is_exact() {
                    return Ok((above, below));
                }
                meshed.get_or_insert((above, below));
            }
        }
        meshed.ok_or(failed)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod along_tests {
    use super::*;

    #[test]
    fn a_body_is_stretched_along_the_marked_axes_alone() {
        let cube = Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let long = cube
            .scaled_along([0.0; 3], 3.0, [true, false, false])
            .unwrap();
        let mass = long.mass_properties(0.01);
        let (lo, hi) = (mass.min, mass.max);
        for (i, want) in [30.0, 10.0, 10.0].into_iter().enumerate() {
            assert!((hi[i] - lo[i] - want).abs() < 1e-6, "{lo:?} {hi:?}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod whole_tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn a_cut_holding_the_whole_body_says_so() {
        let body = Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        }
        .build([0.0; 3])
        .unwrap();
        let tool = Primitive::Box {
            size: [40.0, 40.0, 40.0],
        }
        .build([-20.0, -20.0, -1.0])
        .unwrap();
        let error = body.boolean(Boolean::Difference, &tool).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NothingLeft, "{}", error.detail);
    }
}
