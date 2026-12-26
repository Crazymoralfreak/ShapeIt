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
        if !factor.is_finite() || factor <= 1e-6 || factor > 1e6 {
            return Err(bad("the scale must be a number above zero"));
        }
        crate::body::check_position(about)?;
        let shape = match &self.shape {
            Shape::Exact(solid) => Shape::Exact(builder::scaled(
                solid,
                Point3::new(about[0], about[1], about[2]),
                Vector3::new(factor, factor, factor),
            )),
            Shape::Faceted(f) => {
                let t = |i: usize| about[i] * (1.0 - factor);
                Shape::Faceted(f.transformed([
                    [factor, 0.0, 0.0, t(0)],
                    [0.0, factor, 0.0, t(1)],
                    [0.0, 0.0, factor, t(2)],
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
        .build([-r, -r, 0.0])?
        .z_onto(n)?
        .translated(point);
        let misses = || bad("the plane does not cut the body");
        let side = |b: Result<Body>| -> Result<Body> {
            let b = b.map_err(|_| misses())?;
            if b.mass_properties(0.1).volume.abs() < 1e-6 {
                return Err(misses());
            }
            Ok(b)
        };
        let above = side(self.boolean(Boolean::Intersection, &half))?;
        let below = side(self.boolean(Boolean::Difference, &half))?;
        Ok((above, below))
    }
}
