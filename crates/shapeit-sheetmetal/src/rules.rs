//! Making rules of sheet metal: a flange long enough for the press brake,
//! holes far enough from bends not to stretch, bends not tighter than the
//! sheet allows. They are checked on the part and shown with the flat
//! pattern; the document turns them into requirements.

use serde::{Deserialize, Serialize};

use crate::Sheet;
use crate::geometry::*;

/// The limits, from the thickness `t` and inner radius `r` of each bend by
/// the usual shop rules.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// The shortest flange, as a multiple of the thickness (4: four times).
    pub min_flange: f64,
    /// The least distance from a hole to a bend: `hole_to_bend · t + r`.
    pub hole_to_bend: f64,
    /// The tightest inner radius, as a multiple of the thickness.
    pub min_radius: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            min_flange: 4.0,
            hole_to_bend: 2.5,
            min_radius: 1.0,
        }
    }
}

/// What breaks a rule.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Finding {
    /// Wall `wall` (1, 2, …) is `length` mm long beyond its bend.
    ShortFlange {
        wall: usize,
        length: f64,
        limit: f64,
    },
    /// A hole of wall `wall` is `distance` mm from bend `bend`.
    HoleNearBend {
        wall: usize,
        bend: usize,
        distance: f64,
        limit: f64,
    },
    /// Bend `bend` has an inner radius of `radius` mm.
    TightBend {
        bend: usize,
        radius: f64,
        limit: f64,
    },
}

impl Rules {
    pub fn check(&self, sheet: &Sheet) -> Vec<Finding> {
        let t = sheet.gauge.thickness;
        let mut out = Vec::new();
        for (k, bend) in sheet.bends.iter().enumerate() {
            let limit = self.min_radius * t;
            if bend.radius + 1e-9 < limit {
                out.push(Finding::TightBend {
                    bend: k + 1,
                    radius: bend.radius,
                    limit,
                });
            }
            // The child's length beyond the bend: its farthest point along y.
            if let Some(child) = sheet.walls.get(bend.child) {
                let length = line_points(&child.outer)
                    .iter()
                    .map(|p| p[1])
                    .fold(0.0, f64::max);
                let limit = self.min_flange * t;
                if length + 1e-9 < limit {
                    out.push(Finding::ShortFlange {
                        wall: bend.child + 1,
                        length,
                        limit,
                    });
                }
            }
            let limit = self.hole_to_bend * t + bend.radius;
            // Holes of the parent near the bend's edge, and of the child
            // near its own edge (y = 0).
            let near = |wall: usize, a: [f64; 2], b: [f64; 2]| -> Option<f64> {
                sheet
                    .walls
                    .get(wall)?
                    .holes
                    .iter()
                    .map(|h| {
                        line_points(h)
                            .iter()
                            .map(|&p| point_segment(p, a, b))
                            .fold(f64::INFINITY, f64::min)
                    })
                    .reduce(f64::min)
            };
            let len = dist2(bend.a, bend.b);
            for (wall, a, b) in [
                (bend.parent, bend.a, bend.b),
                (bend.child, [0.0, 0.0], [len, 0.0]),
            ] {
                if let Some(distance) = near(wall, a, b)
                    && distance + 1e-9 < limit
                {
                    out.push(Finding::HoleNearBend {
                        wall: wall + 1,
                        bend: k + 1,
                        distance,
                        limit,
                    });
                }
            }
        }
        out
    }
}
