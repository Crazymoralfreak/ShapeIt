//! Mates of an assembly (plan phase 13): the pose that puts a component
//! where its constraints say. Each side of a mate is a feature of a face
//! named by a point on it: a plane, the axis of a round face or a centre.

use serde::{Deserialize, Serialize};

use crate::body::Body;
use crate::error::{CoreError, ErrorKind, Result};
use crate::measure::{Element, FaceShape, Measure};

type V3 = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MateKind {
    Coincident,
    Concentric,
    Parallel,
    Perpendicular,
    Tangent,
    Distance,
    Angle,
}

impl MateKind {
    pub const ALL: [MateKind; 7] = [
        MateKind::Coincident,
        MateKind::Concentric,
        MateKind::Parallel,
        MateKind::Perpendicular,
        MateKind::Tangent,
        MateKind::Distance,
        MateKind::Angle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MateKind::Coincident => "coincident",
            MateKind::Concentric => "concentric",
            MateKind::Parallel => "parallel",
            MateKind::Perpendicular => "perpendicular",
            MateKind::Tangent => "tangent",
            MateKind::Distance => "distance",
            MateKind::Angle => "angle",
        }
    }

    pub fn parse(name: &str) -> Option<MateKind> {
        MateKind::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// The geometry one side of a mate holds on to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feature {
    Plane {
        point: V3,
        normal: V3,
    },
    Axis {
        point: V3,
        direction: V3,
        radius: f64,
    },
    Point {
        at: V3,
    },
}

impl Feature {
    fn point(&self) -> V3 {
        match *self {
            Feature::Plane { point, .. } | Feature::Axis { point, .. } => point,
            Feature::Point { at } => at,
        }
    }

    fn direction(&self) -> Option<V3> {
        match *self {
            Feature::Plane { normal, .. } => Some(normal),
            Feature::Axis { direction, .. } => Some(direction),
            Feature::Point { .. } => None,
        }
    }
}

/// A turn by `rotation` (axis times angle in radians) about the origin and
/// then a shift.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub rotation: V3,
    pub shift: V3,
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

impl Pose {
    pub fn angle_degrees(&self) -> f64 {
        norm(self.rotation).to_degrees()
    }

    fn turn(&self, v: V3) -> V3 {
        let angle = norm(self.rotation);
        if angle < 1e-12 {
            return v;
        }
        let k = scale(self.rotation, 1.0 / angle);
        let (s, c) = angle.sin_cos();
        add(
            add(scale(v, c), scale(cross(k, v), s)),
            scale(k, dot(k, v) * (1.0 - c)),
        )
    }

    pub fn point(&self, p: V3) -> V3 {
        add(self.turn(p), self.shift)
    }

    fn feature(&self, f: Feature) -> Feature {
        match f {
            Feature::Plane { point, normal } => Feature::Plane {
                point: self.point(point),
                normal: self.turn(normal),
            },
            Feature::Axis {
                point,
                direction,
                radius,
            } => Feature::Axis {
                point: self.point(point),
                direction: self.turn(direction),
                radius,
            },
            Feature::Point { at } => Feature::Point { at: self.point(at) },
        }
    }
}

/// One constraint between a feature of the moving component and one that
/// stays where it is.
#[derive(Clone, Copy, Debug)]
pub struct Constraint {
    pub kind: MateKind,
    pub moving: Feature,
    pub fixed: Feature,
    /// mm for distance, degrees for angle.
    pub value: f64,
    /// Planes face the same way instead of each other.
    pub flip: bool,
}

/// How long a unit direction counts against a millimetre.
const LEVER: f64 = 50.0;

impl Constraint {
    /// Whether the two features can be held together this way.
    fn check(&self) -> Result<()> {
        use Feature::{Axis, Plane};
        let fits = match self.kind {
            MateKind::Coincident => true,
            MateKind::Concentric => {
                matches!((self.moving, self.fixed), (Axis { .. }, Axis { .. }))
            }
            MateKind::Parallel | MateKind::Perpendicular | MateKind::Angle => {
                self.moving.direction().is_some() && self.fixed.direction().is_some()
            }
            MateKind::Tangent => matches!(
                (self.moving, self.fixed),
                (Plane { .. }, Axis { .. })
                    | (Axis { .. }, Plane { .. })
                    | (Axis { .. }, Axis { .. })
            ),
            MateKind::Distance => true,
        };
        if !fits || !self.value.is_finite() {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("these faces cannot be {}", self.kind.name()),
            ));
        }
        Ok(())
    }

    /// Zero when the constraint holds.
    fn residual(&self, pose: &Pose, out: &mut Vec<f64>) {
        use Feature::{Axis, Plane, Point};
        let m = pose.feature(self.moving);
        let f = self.fixed;
        let gap = sub(m.point(), f.point());
        let push = |out: &mut Vec<f64>, v: V3| out.extend_from_slice(&v);
        // Planes mate face to face, axes along the same line either way.
        let aligned = |out: &mut Vec<f64>| {
            if let (Some(a), Some(b)) = (m.direction(), f.direction()) {
                match (m, f) {
                    (Plane { .. }, Plane { .. }) => {
                        let want = if self.flip { b } else { scale(b, -1.0) };
                        push(out, scale(sub(a, want), LEVER));
                    }
                    _ => push(out, scale(cross(a, b), LEVER)),
                }
            }
        };
        // The distance of the moving point from the fixed axis.
        let off_axis = |d: V3| sub(gap, scale(d, dot(gap, d)));
        match (self.kind, m, f) {
            (MateKind::Coincident | MateKind::Distance, Plane { .. }, Plane { normal, .. }) => {
                aligned(out);
                let want = if self.kind == MateKind::Distance {
                    self.value
                } else {
                    0.0
                };
                out.push(dot(gap, normal) - want);
            }
            (MateKind::Coincident | MateKind::Concentric, Axis { .. }, Axis { direction, .. }) => {
                aligned(out);
                push(out, off_axis(direction));
            }
            (MateKind::Distance, Axis { .. }, Axis { direction, .. }) => {
                aligned(out);
                out.push(norm(off_axis(direction)) - self.value);
            }
            (MateKind::Coincident, _, Plane { normal, .. }) => out.push(dot(gap, normal)),
            (MateKind::Distance, _, Plane { normal, .. }) => {
                out.push(dot(gap, normal) - self.value)
            }
            (MateKind::Coincident, _, Axis { direction, .. }) => push(out, off_axis(direction)),
            (MateKind::Coincident, Point { .. }, Point { .. }) => push(out, gap),
            (MateKind::Distance, _, _) => out.push(norm(gap) - self.value),
            (MateKind::Coincident, _, Point { .. }) => push(out, gap),
            (MateKind::Parallel, ..) => {
                if let (Some(a), Some(b)) = (m.direction(), f.direction()) {
                    push(out, scale(cross(a, b), LEVER));
                }
            }
            (MateKind::Perpendicular, ..) => {
                if let (Some(a), Some(b)) = (m.direction(), f.direction()) {
                    out.push(dot(a, b) * LEVER);
                }
            }
            (MateKind::Angle, ..) => {
                if let (Some(a), Some(b)) = (m.direction(), f.direction()) {
                    out.push((dot(a, b) - self.value.to_radians().cos()) * LEVER);
                }
            }
            (
                MateKind::Tangent,
                Plane { normal, .. },
                Axis {
                    direction, radius, ..
                },
            )
            | (
                MateKind::Tangent,
                Axis {
                    direction, radius, ..
                },
                Plane { normal, .. },
            ) => {
                out.push(dot(normal, direction) * LEVER);
                // The axis lies a radius from the plane, on the side the
                // plane's face looks to.
                let (axis_point, plane_point) = if matches!(m, Axis { .. }) {
                    (m.point(), f.point())
                } else {
                    (f.point(), m.point())
                };
                out.push(dot(sub(axis_point, plane_point), normal) - radius);
            }
            (
                MateKind::Tangent,
                Axis { radius: a, .. },
                Axis {
                    direction,
                    radius: b,
                    ..
                },
            ) => {
                aligned(out);
                out.push(norm(off_axis(direction)) - (a + b));
            }
            (MateKind::Concentric | MateKind::Tangent, ..) => {}
        }
    }
}

fn residuals(constraints: &[Constraint], pose: &Pose) -> Vec<f64> {
    let mut out = Vec::new();
    for c in constraints {
        c.residual(pose, &mut out);
    }
    out
}

/// `a x = b` for a small symmetric positive system.
fn solve_linear(mut a: [[f64; 6]; 6], mut b: [f64; 6]) -> Option<[f64; 6]> {
    for i in 0..6 {
        let pivot = (i..6).max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs()))?;
        a.swap(i, pivot);
        b.swap(i, pivot);
        if a[i][i].abs() < 1e-14 {
            return None;
        }
        for r in i + 1..6 {
            let k = a[r][i] / a[i][i];
            for c in i..6 {
                a[r][c] -= k * a[i][c];
            }
            b[r] -= k * b[i];
        }
    }
    let mut x = [0.0; 6];
    for i in (0..6).rev() {
        let rest: f64 = (i + 1..6).map(|c| a[i][c] * x[c]).sum();
        x[i] = (b[i] - rest) / a[i][i];
    }
    Some(x)
}

fn moved(pose: &Pose, step: &[f64; 6]) -> Pose {
    Pose {
        rotation: add(pose.rotation, [step[0], step[1], step[2]]),
        shift: add(pose.shift, [step[3], step[4], step[5]]),
    }
}

/// Levenberg–Marquardt from `start`; the pose and the squared error left.
fn descend(constraints: &[Constraint], start: Pose) -> (Pose, f64) {
    let squared = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>();
    let mut pose = start;
    let mut r = residuals(constraints, &pose);
    let mut error = squared(&r);
    let mut damping = 1e-3;
    for _ in 0..80 {
        if error < 1e-18 {
            break;
        }
        let columns: Vec<Vec<f64>> = (0..6)
            .map(|k| {
                let mut step = [0.0; 6];
                step[k] = 1e-7;
                let shifted = residuals(constraints, &moved(&pose, &step));
                shifted
                    .iter()
                    .zip(&r)
                    .map(|(a, b)| (a - b) / 1e-7)
                    .collect()
            })
            .collect();
        let mut a = [[0.0; 6]; 6];
        let mut b = [0.0; 6];
        for i in 0..6 {
            for j in 0..6 {
                a[i][j] = columns[i].iter().zip(&columns[j]).map(|(x, y)| x * y).sum();
            }
            a[i][i] += damping;
            b[i] = -columns[i].iter().zip(&r).map(|(x, y)| x * y).sum::<f64>();
        }
        let Some(step) = solve_linear(a, b) else {
            damping *= 10.0;
            continue;
        };
        let next = moved(&pose, &step);
        let next_r = residuals(constraints, &next);
        let next_error = squared(&next_r);
        if next_error < error {
            (pose, r, error) = (next, next_r, next_error);
            damping = (damping / 4.0).max(1e-9);
        } else {
            damping *= 10.0;
            if damping > 1e9 {
                break;
            }
        }
    }
    (pose, error)
}

/// The pose that satisfies every constraint, turning as little as it can.
pub fn solve(constraints: &[Constraint]) -> Result<Pose> {
    if constraints.is_empty() {
        return Err(CoreError::new(ErrorKind::InvalidInput, "a mate is needed"));
    }
    for c in constraints {
        c.check()?;
    }
    use std::f64::consts::PI;
    // Where planes face exactly the wrong way the slope is flat, so a few
    // turns are tried as starting points.
    let turns = [
        [0.0, 0.0, 0.0],
        [0.03, 0.02, 0.01],
        [PI, 0.01, 0.0],
        [0.01, PI, 0.0],
        [0.0, 0.01, PI],
        [PI / 2.0, 0.0, 0.0],
        [0.0, PI / 2.0, 0.0],
        [0.0, 0.0, PI / 2.0],
    ];
    let mut best: Option<Pose> = None;
    for rotation in turns {
        let start = Pose {
            rotation,
            shift: [0.0; 3],
        };
        let (pose, error) = descend(constraints, start);
        if error < 1e-8 {
            let smaller = best.is_none_or(|b| pose.angle_degrees() + 1e-6 < b.angle_degrees());
            if smaller {
                best = Some(pose);
            }
            if pose.angle_degrees() < 1e-3 {
                break;
            }
        }
    }
    best.ok_or_else(|| {
        CoreError::new(
            ErrorKind::InvalidInput,
            "the mates contradict each other and cannot all hold",
        )
    })
}

impl Body {
    /// The feature of the face at `at`.
    pub fn feature_at(&self, at: V3) -> Result<Feature> {
        let bad = |m: &str| CoreError::new(ErrorKind::InvalidInput, m.to_owned());
        let (k, gap) = self
            .face_near(at)
            .ok_or_else(|| bad("the body has no faces"))?;
        let (min, max) = self.bounding_box();
        let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
        if gap > (size * 0.01).max(0.05) {
            return Err(bad("no face of the body is at the point given"));
        }
        match self.measure(Element::Face(k))?.measure {
            Measure::Face {
                shape: FaceShape::Plane { normal, point, .. },
                ..
            } => Ok(Feature::Plane { point, normal }),
            Measure::Face {
                shape:
                    FaceShape::Cylinder {
                        base, axis, radius, ..
                    },
                ..
            } => Ok(Feature::Axis {
                point: base,
                direction: axis,
                radius,
            }),
            Measure::Face {
                shape: FaceShape::Sphere { centre, .. },
                ..
            } => Ok(Feature::Point { at: centre }),
            _ => Err(bad("this face is neither flat, round nor spherical")),
        }
    }

    /// The body moved by a mate's pose.
    pub fn posed(&self, pose: &Pose) -> Result<Body> {
        let angle = pose.angle_degrees();
        let turned = if angle > 1e-9 {
            self.rotated([0.0; 3], pose.rotation, angle)?
        } else {
            self.clone()
        };
        let moved = turned.translated(pose.shift);
        moved.check_extent()?;
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::body::Primitive;

    fn close(a: V3, b: V3) -> bool {
        norm(sub(a, b)) < 1e-6
    }

    fn plane(point: V3, normal: V3) -> Feature {
        Feature::Plane { point, normal }
    }

    fn mate(kind: MateKind, moving: Feature, fixed: Feature, value: f64) -> Constraint {
        Constraint {
            kind,
            moving,
            fixed,
            value,
            flip: false,
        }
    }

    #[test]
    fn planes_meet_face_to_face_and_a_distance_apart() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([50.0, 0.0, 30.0], [0.0, 0.0, -1.0]);
        let pose = solve(&[mate(MateKind::Coincident, bottom, top, 0.0)]).unwrap();
        assert!(pose.angle_degrees() < 1e-3, "no need to turn");
        assert!((pose.point([50.0, 0.0, 30.0])[2] - 10.0).abs() < 1e-6);
        let pose = solve(&[mate(MateKind::Distance, bottom, top, 4.0)]).unwrap();
        assert!((pose.point([50.0, 0.0, 30.0])[2] - 14.0).abs() < 1e-6);
    }

    #[test]
    fn a_face_looking_the_wrong_way_is_turned_round() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let same = plane([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pose = solve(&[mate(MateKind::Coincident, same, top, 0.0)]).unwrap();
        assert!((pose.angle_degrees() - 180.0).abs() < 1e-3);
    }

    #[test]
    fn a_pin_goes_into_a_hole_and_sits_on_the_face() {
        let axis = |point, direction, radius| Feature::Axis {
            point,
            direction,
            radius,
        };
        let pose = solve(&[
            mate(
                MateKind::Concentric,
                axis([40.0, 0.0, 0.0], [1.0, 0.0, 0.0], 5.0),
                axis([10.0, 20.0, 0.0], [0.0, 0.0, 1.0], 5.0),
                0.0,
            ),
            mate(
                MateKind::Coincident,
                plane([40.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
                plane([0.0, 0.0, 8.0], [0.0, 0.0, 1.0]),
                0.0,
            ),
        ])
        .unwrap();
        assert!(close(pose.point([40.0, 0.0, 0.0]), [10.0, 20.0, 8.0]));
    }

    #[test]
    fn angle_and_tangent_hold_and_contradictions_are_refused() {
        let floor = plane([0.0; 3], [0.0, 0.0, 1.0]);
        let flag = plane([0.0; 3], [1.0, 0.0, 0.0]);
        let pose = solve(&[mate(MateKind::Angle, flag, floor, 30.0)]).unwrap();
        assert!((pose.turn([1.0, 0.0, 0.0])[2] - 30f64.to_radians().cos()).abs() < 1e-6);
        let rod = Feature::Axis {
            point: [0.0, 0.0, 30.0],
            direction: [1.0, 0.0, 0.0],
            radius: 6.0,
        };
        let pose = solve(&[mate(MateKind::Tangent, rod, floor, 0.0)]).unwrap();
        assert!((pose.point([0.0, 0.0, 30.0])[2] - 6.0).abs() < 1e-6);
        let err = solve(&[
            mate(MateKind::Distance, flag, floor, 1.0),
            mate(MateKind::Distance, flag, floor, 2.0),
        ]);
        assert!(err.is_err());
        assert!(solve(&[mate(MateKind::Concentric, flag, floor, 0.0)]).is_err());
    }

    #[test]
    fn a_box_is_put_on_another_by_its_faces() {
        let cube = |at: V3| Primitive::Box { size: [10.0; 3] }.build(at).unwrap();
        let (below, above) = (cube([0.0; 3]), cube([40.0, 0.0, 5.0]));
        let top = below.feature_at([5.0, 5.0, 10.0]).unwrap();
        let bottom = above.feature_at([45.0, 5.0, 5.0]).unwrap();
        let pose = solve(&[mate(MateKind::Coincident, bottom, top, 0.0)]).unwrap();
        let moved = above.posed(&pose).unwrap();
        let under = moved.feature_at([45.0, 5.0, 10.0]).unwrap();
        assert!((under.point()[2] - 10.0).abs() < 1e-6, "{under:?}");
    }
}
