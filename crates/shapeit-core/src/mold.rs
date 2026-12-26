//! Moulds for casting (plan Д-20): the cavity of a part, grown by the
//! shrinkage of the material, in a box cut in two halves at a flat parting,
//! with pins that locate them and a pouring channel.

use crate::body::{Body, Boolean, Primitive, Shape};
use crate::error::{CoreError, ErrorKind, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoldOptions {
    /// Wall of the box around the part, mm.
    pub margin: f64,
    /// How much the material shrinks, percent.
    pub shrinkage: f64,
    /// Height of the flat parting, mm; `None` for the middle of the part.
    pub parting: Option<f64>,
    /// Four pins that locate the halves.
    pub pins: bool,
    /// Radius of the pouring channel through the upper half; 0 for none.
    pub pour: f64,
}

impl Default for MoldOptions {
    fn default() -> Self {
        MoldOptions {
            margin: 8.0,
            shrinkage: 0.5,
            parting: None,
            pins: true,
            pour: 3.0,
        }
    }
}

/// The two halves and what may stop the part from coming out.
#[derive(Clone, Debug)]
pub struct Mold {
    pub lower: Body,
    pub upper: Body,
    pub parting: f64,
    /// Area of the part facing away from its half's pull direction, mm²:
    /// faces that would hold the part in the mould.
    pub undercut: f64,
}

const PIN_CLEARANCE: f64 = 0.2;
const MIN_MARGIN: f64 = 2.0;

fn invalid(detail: &str) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, detail)
}

/// Area that holds the part: faces below the parting that look up, and
/// faces above it that look down.
fn undercut(points: &[[f64; 3]], triangles: &[[u32; 3]], parting: f64) -> f64 {
    let mut area = 0.0;
    for t in triangles {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let u = [0, 1, 2].map(|i| b[i] - a[i]);
        let v = [0, 1, 2].map(|i| c[i] - a[i]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if length <= 0.0 {
            continue;
        }
        let up = n[2] / length;
        let height = (a[2] + b[2] + c[2]) / 3.0;
        if (height < parting - 1e-6 && up > 1e-3) || (height > parting + 1e-6 && up < -1e-3) {
            area += length / 2.0;
        }
    }
    area
}

impl Body {
    /// The two halves of a mould of this body.
    pub fn mold(&self, options: &MoldOptions) -> Result<Mold> {
        let o = *options;
        if !o.margin.is_finite() || o.margin < MIN_MARGIN {
            return Err(invalid("the wall of the mould is too thin"));
        }
        if !(0.0..=20.0).contains(&o.shrinkage) || !o.pour.is_finite() || o.pour < 0.0 {
            return Err(invalid("a number of the mould is out of range"));
        }
        let (lo, hi) = self.bounding_box();
        let centre = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
        let k = 1.0 + o.shrinkage / 100.0;
        let tolerance = ((hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]) * 1e-3).max(1e-3);
        let part = self.facets(tolerance)?.transformed([
            [k, 0.0, 0.0, centre[0] * (1.0 - k)],
            [0.0, k, 0.0, centre[1] * (1.0 - k)],
            [0.0, 0.0, k, centre[2] * (1.0 - k)],
        ]);
        let (lo, hi) = part.bounds();
        let parting = o.parting.unwrap_or((lo[2] + hi[2]) / 2.0);
        if !(parting > lo[2] && parting < hi[2]) {
            return Err(invalid("the parting is outside the part"));
        }
        let held = undercut(&part.positions, &part.triangles, parting);
        let outer_lo = lo.map(|v| v - o.margin);
        let outer_hi = hi.map(|v| v + o.margin);
        let slab = |z0: f64, z1: f64| {
            Primitive::Box {
                size: [
                    outer_hi[0] - outer_lo[0],
                    outer_hi[1] - outer_lo[1],
                    z1 - z0,
                ],
            }
            .build([outer_lo[0], outer_lo[1], z0])
        };
        let cavity = Body {
            shown: Default::default(),
            shape: Shape::Faceted(part.clone()),
        };
        let mut lower = slab(outer_lo[2], parting)?.boolean(Boolean::Difference, &cavity)?;
        let mut upper = slab(parting, outer_hi[2])?.boolean(Boolean::Difference, &cavity)?;
        if o.pins {
            // In the corners of the wall, standing on the lower half.
            let r = (o.margin / 4.0).min(3.0);
            let height = r * 1.5;
            for x in [outer_lo[0] + o.margin / 2.0, outer_hi[0] - o.margin / 2.0] {
                for y in [outer_lo[1] + o.margin / 2.0, outer_hi[1] - o.margin / 2.0] {
                    let pin = Primitive::Cylinder { radius: r, height }.build([
                        x,
                        y,
                        parting - height / 2.0,
                    ])?;
                    let pin_top = Primitive::Cylinder {
                        radius: r + PIN_CLEARANCE,
                        height: height + PIN_CLEARANCE,
                    }
                    .build([x, y, parting - height / 2.0])?;
                    lower = lower.boolean(Boolean::Union, &pin)?;
                    upper = upper.boolean(Boolean::Difference, &pin_top)?;
                }
            }
        }
        if o.pour > 0.0 {
            // Above the highest point of the part.
            let top = part
                .positions
                .iter()
                .max_by(|a, b| a[2].total_cmp(&b[2]))
                .copied()
                .ok_or_else(|| invalid("the part is empty"))?;
            let channel = Primitive::Cylinder {
                radius: o.pour,
                height: outer_hi[2] - top[2] + 2.0,
            }
            .build([top[0], top[1], top[2] - 1.0])?;
            upper = upper.boolean(Boolean::Difference, &channel)?;
        }
        Ok(Mold {
            lower,
            upper,
            parting,
            undercut: held,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn volume(b: &Body) -> f64 {
        b.mass_properties(0.01).volume
    }

    fn cube() -> Body {
        Primitive::Box {
            size: [20.0, 20.0, 20.0],
        }
        .build([0.0, 0.0, 0.0])
        .unwrap()
    }

    #[test]
    fn the_halves_hold_the_cavity_of_the_part() {
        let options = MoldOptions {
            shrinkage: 1.0,
            pins: false,
            pour: 0.0,
            ..MoldOptions::default()
        };
        let mold = cube().mold(&options).unwrap();
        let k: f64 = 1.01;
        let side = 20.0 * k + 16.0;
        let cavity = (20.0 * k).powi(3);
        let total = volume(&mold.lower) + volume(&mold.upper);
        assert!((total - (side.powi(3) - cavity)).abs() < 5.0, "{total}");
        assert!((mold.parting - 10.0).abs() < 1e-6);
        assert!(mold.undercut < 1e-6, "{}", mold.undercut);
        let overlap = mold.lower.boolean(Boolean::Intersection, &mold.upper);
        assert!(overlap.map(|b| volume(&b)).unwrap_or(0.0) < 1.0);
    }

    #[test]
    fn pins_and_the_channel_change_both_halves() {
        let plain = MoldOptions {
            pins: false,
            pour: 0.0,
            ..MoldOptions::default()
        };
        let a = cube().mold(&plain).unwrap();
        let b = cube().mold(&MoldOptions::default()).unwrap();
        assert!(volume(&b.lower) > volume(&a.lower));
        assert!(volume(&b.upper) < volume(&a.upper));
    }

    #[test]
    fn a_hollow_below_the_parting_is_an_undercut() {
        // A cup: the floor of its hole looks up, below the parting.
        let cup = cube()
            .boolean(
                Boolean::Difference,
                &Primitive::Box {
                    size: [10.0, 10.0, 18.0],
                }
                .build([5.0, 5.0, 4.0])
                .unwrap(),
            )
            .unwrap();
        let mold = cup.mold(&MoldOptions::default()).unwrap();
        assert!(mold.undercut > 50.0, "{}", mold.undercut);
    }

    #[test]
    fn bad_numbers_are_refused() {
        let thin = MoldOptions {
            margin: 0.5,
            ..MoldOptions::default()
        };
        assert!(cube().mold(&thin).is_err());
        let outside = MoldOptions {
            parting: Some(50.0),
            ..MoldOptions::default()
        };
        assert!(cube().mold(&outside).is_err());
    }
}
