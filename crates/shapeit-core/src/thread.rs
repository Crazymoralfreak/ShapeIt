//! Metric threads (ISO 68-1) on the wall of a hole or on a rod: either
//! only a note of where one runs, or turns cut into the body.

use std::f64::consts::PI;

use monstertruck_modeling::{InnerSpace, Point3, Vector3};

use crate::error::{CoreError, ErrorKind};
use crate::faces::{Kind, bulges};
use crate::measure::{fit_cylinder, fit_triangles};
use crate::push_pull::triangle_distance;
use crate::{Body, Boolean, Result};

/// Steps round a turn, and along one pitch.
const AROUND: usize = 36;
const PER_PITCH: usize = 12;
/// How deep the profile is, in pitches.
const DEPTH: f64 = 0.6134;

/// Where the flank of the ISO 68-1 profile is at `u` (0..1 of a pitch):
/// 0 on the flat of the crest, 1 on the flat of the root.
pub fn profile(u: f64) -> f64 {
    let u = u.rem_euclid(1.0);
    let flank = |from: f64| ((u - from) / (5.0 / 16.0)).clamp(0.0, 1.0);
    if u < 9.0 / 16.0 {
        flank(1.0 / 8.0)
    } else {
        1.0 - flank(11.0 / 16.0)
    }
}

/// How far round a point its wall is looked for, mm.
const NEAR: f64 = 2.5;

/// A round wall: its base, axis, radius, height and whether it bulges out.
type Wall = ([f64; 3], [f64; 3], f64, f64, bool);

/// A round face as a thread sees it.
#[derive(Clone, Copy, Debug)]
pub struct RoundWall {
    /// The diameter.
    pub across: f64,
    /// The wall of a hole, not of a rod.
    pub internal: bool,
}

/// Where a thread runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreadPlace {
    /// The end of the axis the thread starts at.
    pub base: [f64; 3],
    /// From `base` along the thread, unit length.
    pub axis: [f64; 3],
    pub length: f64,
    /// The radius of the face it is on.
    pub radius: f64,
    /// In a hole, not on a rod.
    pub internal: bool,
}

/// What a thread is asked to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thread {
    /// The nominal diameter, mm.
    pub diameter: f64,
    pub pitch: f64,
    /// How far it runs; none: the whole face.
    pub length: Option<f64>,
    /// Starts at the other end of the face.
    pub flip: bool,
}

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

impl Body {
    /// Where `thread` would run on the round face at `at`; an error when
    /// the face cannot take it.
    pub fn thread_place(&self, at: [f64; 3], thread: &Thread, reach: f64) -> Result<ThreadPlace> {
        self.thread_place_on(self.shown(), at, thread, reach)
    }

    /// The same with the mesh at the display tolerance at hand, for asking
    /// The round wall right at `at`, from the triangles within a little of
    /// it: a long wall that turns, cross holes and cuts have joined into a
    /// face of no one shape is still a cylinder where nothing happened to
    /// it. It runs as far as triangles lie on that cylinder.
    fn wall_at(
        &self,
        mesh: &crate::Mesh,
        at: [f64; 3],
        reach: f64,
        fits: impl Fn(f64, bool) -> bool,
    ) -> Option<Wall> {
        let point = Point3::new(at[0], at[1], at[2]);
        let corners = |t: usize| {
            let c = mesh.indices.get(3 * t..3 * t + 3)?;
            Some([0, 1, 2].map(|i| {
                let q = mesh.positions[c[i] as usize];
                Point3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2]))
            }))
        };
        let count = mesh.indices.len() / 3;
        let near: Vec<usize> = (0..count)
            .filter(|&t| {
                corners(t).is_some_and(|[a, b, c]| triangle_distance(point, a, b, c) < NEAR)
            })
            .collect();
        let mut found = fit_triangles(mesh, near.iter().copied(), None)?;
        // A short arc of long facets gives an axis a hair off, which over a
        // long bore is most of a millimetre: along a main axis it is meant.
        let straight = [Vector3::unit_x(), Vector3::unit_y(), Vector3::unit_z()]
            .into_iter()
            .find(|main| found.axis.dot(*main).abs() > 1.0 - 1e-5);
        if let Some(main) = straight {
            let main = if found.axis.dot(main) < 0.0 {
                -main
            } else {
                main
            };
            found = fit_triangles(mesh, near.iter().copied(), Some(main))?;
        }
        let off = |p: Point3| {
            let d = p - found.base;
            (d - found.axis * d.dot(found.axis)).magnitude()
        };
        if (off(point) - found.radius).abs() > reach {
            return None;
        }
        let slack = found.radius * 3e-3 + 1e-3;
        let (mut low, mut high, mut facing) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
        for t in 0..count {
            let Some(tri) = corners(t) else { continue };
            if tri.iter().any(|&p| (off(p) - found.radius).abs() > slack) {
                continue;
            }
            for p in tri {
                let along = (p - found.base).dot(found.axis);
                low = low.min(along);
                high = high.max(along);
            }
            // Which way the wall looks, by area.
            let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let d = tri[0] - found.base;
            facing += n.dot(d - found.axis * d.dot(found.axis));
        }
        let convex = facing > 0.0;
        if low >= high || !fits(found.radius, convex) {
            return None;
        }
        let base = found.base + found.axis * low;
        Some((
            [base.x, base.y, base.z],
            [found.axis.x, found.axis.y, found.axis.z],
            found.radius,
            high - low,
            convex,
        ))
    }

    /// The round wall that ran through `at` before turns were cut there:
    /// its surface would pass through the point, and from where it now
    /// runs to the point the body keeps within `depth` of that surface, as
    /// turns do. Any other hole that merely points past the spot fails the
    /// second.
    fn wall_before(
        &self,
        mesh: &crate::Mesh,
        at: [f64; 3],
        reach: f64,
        depth: f64,
        fits: impl Fn(f64, bool) -> bool,
    ) -> Option<Wall> {
        let mut best = None;
        for k in 0..mesh.faces.len() {
            // Piece by piece: the whole face now takes in the turns too,
            // and is of no one shape.
            let Some(found) = fit_cylinder(mesh, &[k]) else {
                continue;
            };
            let base = [found.base.x, found.base.y, found.base.z];
            let axis = [found.axis.x, found.axis.y, found.axis.z];
            let (radius, height) = (found.radius, found.height);
            let to = [0, 1, 2].map(|i| at[i] - base[i]);
            let along: f64 = (0..3).map(|i| to[i] * axis[i]).sum();
            let out = (0..3)
                .map(|i| (to[i] - along * axis[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            // What the turns left of the wall often spans the whole of it.
            let gap = (-along).max(along - height).max(0.0);
            let worse = |&(g, (_, _, _, h, _)): &(f64, Wall)| (g, -h) <= (gap, -height);
            if (out - radius).abs() > reach || best.as_ref().is_some_and(worse) {
                continue;
            }
            // Along the wall from the point back to where it now ends.
            let back = if along < 0.0 { 1.0 } else { -1.0 };
            let cut_all_the_way = (0..8).all(|i| {
                let step = back * gap * f64::from(i) / 8.0;
                let p = [0, 1, 2].map(|i| at[i] + axis[i] * step);
                self.face_near_on(mesh, p).is_some_and(|(_, d)| d <= depth)
            });
            if !cut_all_the_way {
                continue;
            }
            if let Ok(convex) = bulges(mesh, k, base, axis)
                && fits(radius, convex)
            {
                best = Some((gap, (base, axis, radius, height, convex)));
            }
        }
        best.map(|(_, wall)| wall)
    }

    /// about many threads or many sizes of one body.
    /// The round face at `at`, found once: asking about each thread size in
    /// turn walked the whole body every time one did not fit.
    pub fn round_wall_on(&self, mesh: &crate::Mesh, at: [f64; 3], reach: f64) -> Option<RoundWall> {
        match self.face_kind_on(mesh, at, reach) {
            Ok((_, Kind::Round { radius, convex, .. })) => Some(RoundWall {
                across: 2.0 * radius,
                internal: !convex,
            }),
            Ok(_) => None,
            // The face there is of no one shape: turns were cut into it.
            Err(_) => self.wall_at(mesh, at, reach.min(0.5), |_, _| true).map(
                |(_, _, radius, _, convex)| RoundWall {
                    across: 2.0 * radius,
                    internal: !convex,
                },
            ),
        }
    }

    pub fn thread_place_on(
        &self,
        mesh: &crate::Mesh,
        at: [f64; 3],
        thread: &Thread,
        reach: f64,
    ) -> Result<ThreadPlace> {
        let Thread {
            diameter,
            pitch,
            length,
            flip,
        } = *thread;
        if !(pitch.is_finite() && diameter.is_finite() && pitch >= 0.1 && pitch < diameter / 2.0) {
            return Err(bad("the pitch must be from 0.1 mm to half the diameter"));
        }
        if length.is_some_and(|l| !(l.is_finite() && l >= pitch)) {
            return Err(bad("a thread is at least one pitch long"));
        }
        let fits = |radius, convex| wall_fits(radius, convex, thread);
        let at_point = self.face_kind_on(mesh, at, reach).and_then(|found| {
            let Kind::Round {
                base,
                axis,
                radius,
                height,
                convex,
            } = found.1
            else {
                return Err(bad("a thread goes on a round face"));
            };
            fits(radius, convex)?;
            Ok((base, axis, radius, height, convex))
        });
        // The point may lie where turns were cut since it was noted: the
        // wall it was on still runs past it.
        let (base, axis, radius, height, convex) = match at_point {
            Ok(wall) => wall,
            Err(e) => {
                // The caller's reach is for finding a face at all: a wall
                // behind the point is another matter.
                let reach = reach.min(0.5);
                let fits = |radius, convex| fits(radius, convex).is_ok();
                self.wall_at(mesh, at, reach, fits)
                    .or_else(|| self.wall_before(mesh, at, reach, 0.7 * pitch, fits))
                    .ok_or(e)?
            }
        };
        let length = length.map_or(height, |l| l.min(height));
        let (base, axis) = if flip {
            (
                [0, 1, 2].map(|i| base[i] + axis[i] * height),
                axis.map(|v| -v),
            )
        } else {
            (base, axis)
        };
        Ok(ThreadPlace {
            base,
            axis,
            length,
            radius,
            internal: !convex,
        })
    }

    /// [`Self::thread_place`] for a step being built again: when the point
    /// has no fitting wall any more, the hole or rod may have been moved a
    /// little. The only round wall of the right size within a diameter of
    /// the point is then the one meant; two are a question to ask, not to
    /// guess.
    pub fn thread_place_kept(
        &self,
        at: [f64; 3],
        thread: &Thread,
        reach: f64,
    ) -> Result<ThreadPlace> {
        self.thread_place_followed(self.shown(), at, thread, reach)
    }

    /// The same with the mesh at [`DISPLAY_TOLERANCE`] at hand.
    pub fn thread_place_followed(
        &self,
        mesh: &crate::Mesh,
        at: [f64; 3],
        thread: &Thread,
        reach: f64,
    ) -> Result<ThreadPlace> {
        self.thread_place_on(mesh, at, thread, reach)
            .or_else(|error| {
                self.moved_wall(mesh, at, thread)
                    .and_then(|near| self.thread_place_on(mesh, near, thread, reach).ok())
                    .ok_or(error)
            })
    }

    /// A point on the one round wall near `at` that takes `thread`.
    fn moved_wall(&self, mesh: &crate::Mesh, at: [f64; 3], thread: &Thread) -> Option<[f64; 3]> {
        if !(thread.diameter.is_finite() && thread.diameter > 0.0) {
            return None;
        }
        let point = Point3::new(at[0], at[1], at[2]);
        let mut found: Option<(Point3, Vector3, Point3)> = None;
        for k in 0..mesh.faces.len() {
            let Some(wall) = fit_cylinder(mesh, &[k]) else {
                continue;
            };
            let to = point - wall.base;
            let along = to.dot(wall.axis);
            let radial = to - wall.axis * along;
            let held = along.clamp(0.0, wall.height);
            let gap = (radial.magnitude() - wall.radius).hypot(along - held);
            if gap > thread.diameter {
                continue;
            }
            let base = [wall.base.x, wall.base.y, wall.base.z];
            let axis = [wall.axis.x, wall.axis.y, wall.axis.z];
            let Ok(convex) = bulges(mesh, k, base, axis) else {
                continue;
            };
            if wall_fits(wall.radius, convex, thread).is_err() {
                continue;
            }
            // Pieces of one wall share the axis; another axis is another
            // wall.
            if let Some((other, direction, _)) = found {
                let apart = wall.base - other;
                let off = (apart - direction * apart.dot(direction)).magnitude();
                if off > 0.05 || wall.axis.dot(direction).abs() < 0.999 {
                    return None;
                }
                continue;
            }
            let out = if radial.magnitude() > 1e-9 {
                radial.normalize()
            } else {
                any_across(wall.axis)
            };
            let near = wall.base + wall.axis * held + out * wall.radius;
            found = Some((wall.base, wall.axis, near));
        }
        found.map(|(_, _, p)| [p.x, p.y, p.z])
    }

    /// The body with the turns of `thread` cut into the round face at `at`.
    pub fn threaded(&self, at: [f64; 3], thread: &Thread, reach: f64) -> Result<Body> {
        self.threaded_with_gap(at, thread, 0.0, reach)
    }

    /// The same with play left for printed parts: the turns in a hole are
    /// `gap` wider across than nominal, on a rod `gap` narrower.
    pub fn threaded_with_gap(
        &self,
        at: [f64; 3],
        thread: &Thread,
        gap: f64,
        reach: f64,
    ) -> Result<Body> {
        if !(gap.is_finite() && gap >= 0.0 && gap <= thread.pitch / 2.0) {
            return Err(bad("the gap must be from 0 to half the pitch"));
        }
        let place = self.thread_place_kept(at, thread, reach)?;
        let cutter = cutter(&place, thread, gap)?;
        let axis = Vector3::new(place.axis[0], place.axis[1], place.axis[2]).normalize();
        let cutter = cutter.z_onto(axis)?.translated(place.base);
        self.boolean(Boolean::Difference, &cutter)
    }
}

/// Whether a round wall of `radius` can take `thread`.
impl RoundWall {
    /// Whether a thread of this size goes on the wall.
    pub fn takes(&self, diameter: f64, pitch: f64) -> bool {
        let thread = Thread {
            diameter,
            pitch,
            length: None,
            flip: false,
        };
        pitch < diameter / 2.0 && wall_fits(self.across / 2.0, !self.internal, &thread).is_ok()
    }
}

fn wall_fits(radius: f64, convex: bool, thread: &Thread) -> Result<()> {
    let Thread {
        diameter, pitch, ..
    } = *thread;
    let across = 2.0 * radius;
    if convex && (across > diameter + 0.2 * pitch || across < diameter - 1.2 * pitch) {
        return Err(bad(format!(
            "the rod is ⌀{across:.2}: this thread needs about ⌀{diameter}"
        )));
    }
    if !convex && (across > diameter - 0.1 * pitch || across < diameter - 1.6 * pitch) {
        return Err(bad(format!(
            "the hole is ⌀{across:.2}: this thread needs about ⌀{:.2}",
            diameter - pitch
        )));
    }
    Ok(())
}

/// A direction square to `axis`, any of them.
fn any_across(axis: Vector3) -> Vector3 {
    let other = if axis.x.abs() < 0.9 {
        Vector3::unit_x()
    } else {
        Vector3::unit_y()
    };
    axis.cross(other).normalize()
}

/// What is taken away, along +Z from the origin: for a hole a threaded
/// rod, for a rod a sleeve threaded inside.
fn cutter(place: &ThreadPlace, thread: &Thread, gap: f64) -> Result<Body> {
    let Thread {
        diameter, pitch, ..
    } = *thread;
    // A hair past both ends, so the faces do not lie on each other.
    let (from, to) = (-0.01, place.length + 0.01);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = ((to - from) / pitch * PER_PITCH as f64).ceil().max(2.0) as usize;
    if rows * AROUND > 200_000 {
        return Err(bad("this thread is too long to show turn by turn"));
    }
    let outer = (!place.internal).then(|| place.radius.max(diameter / 2.0) + 0.2 * pitch);
    // The crest of a rod's thread stands a hair off its surface.
    let lift = if place.internal {
        gap / 2.0
    } else if gap > 0.0 {
        -gap / 2.0
    } else {
        0.002
    };
    let mut points = Vec::new();
    let ring = |points: &mut Vec<[f64; 3]>, z: f64, radius: &dyn Fn(f64) -> f64| {
        for k in 0..AROUND {
            let turn = k as f64 / AROUND as f64;
            let (a, r) = (turn * 2.0 * PI, radius(turn));
            points.push([r * a.cos(), r * a.sin(), z]);
        }
    };
    let height = |row: usize| from + (to - from) * row as f64 / rows as f64;
    for row in 0..=rows {
        let z = height(row);
        ring(&mut points, z, &|turn| {
            diameter / 2.0 + lift - DEPTH * pitch * profile(z / pitch - turn)
        });
    }
    let at = |row: usize, k: usize| row * AROUND + k % AROUND;
    let mut triangles: Vec<([usize; 3], u32)> = Vec::new();
    let mut band = |a: usize, b: usize, c: usize, d: usize, face: u32| {
        triangles.push(([a, b, c], face));
        triangles.push(([a, c, d], face));
    };
    match outer {
        None => {
            for row in 0..rows {
                for k in 0..AROUND {
                    band(
                        at(row, k),
                        at(row, k + 1),
                        at(row + 1, k + 1),
                        at(row + 1, k),
                        0,
                    );
                }
            }
            let (bottom, top) = (points.len(), points.len() + 1);
            points.push([0.0, 0.0, from]);
            points.push([0.0, 0.0, to]);
            for k in 0..AROUND {
                triangles.push(([bottom, at(0, k + 1), at(0, k)], 1));
                triangles.push(([top, at(rows, k), at(rows, k + 1)], 2));
            }
        }
        Some(outer) => {
            let low = points.len();
            ring(&mut points, from, &|_| outer);
            let high = points.len();
            ring(&mut points, to, &|_| outer);
            for k in 0..AROUND {
                let next = (k + 1) % AROUND;
                // Inside the sleeve faces the axis.
                for row in 0..rows {
                    band(
                        at(row, k + 1),
                        at(row, k),
                        at(row + 1, k),
                        at(row + 1, k + 1),
                        0,
                    );
                }
                band(low + k, low + next, high + next, high + k, 1);
                band(at(0, k), at(0, k + 1), low + next, low + k, 2);
                band(at(rows, k + 1), at(rows, k), high + k, high + next, 3);
            }
        }
    }
    Body::from_triangles(&points, &triangles)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::{Hole, Primitive};

    fn volume(b: &Body) -> f64 {
        b.mass_properties(0.02).volume
    }

    fn m8() -> Thread {
        Thread {
            diameter: 8.0,
            pitch: 1.25,
            length: None,
            flip: false,
        }
    }

    /// The volume between the nominal cylinder and a thread's turns, per mm
    /// of length: about half the profile's depth all round.
    fn groove(d: f64, pitch: f64) -> f64 {
        std::f64::consts::PI * d * DEPTH * pitch / 2.0
    }

    #[test]
    fn a_rod_is_given_its_turns() {
        let rod = Primitive::Cylinder {
            radius: 4.0,
            height: 12.0,
        }
        .build([0.0; 3])
        .unwrap();
        let threaded = rod.threaded([4.0, 0.0, 6.0], &m8(), 0.5).unwrap();
        let gone = volume(&rod) - volume(&threaded);
        let expected = groove(8.0, 1.25) * 12.0;
        assert!((gone / expected - 1.0).abs() < 0.15, "{gone} {expected}");
        let (min, max) = threaded.bounding_box();
        assert!((max[2] - min[2] - 12.0).abs() < 0.05);
    }

    #[test]
    fn a_tapped_hole_is_given_its_turns() {
        let block = Primitive::Box {
            size: [20.0, 20.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let (min, max) = block.bounding_box();
        let (x, y, top) = ((min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, max[2]);
        let drilled = block
            .hole(
                [x, y, top],
                &Hole {
                    diameter: 6.8,
                    depth: None,
                    flat: false,
                    head: None,
                },
                0.5,
            )
            .unwrap();
        let wall = [x + 3.4, y, top - 5.0];
        let threaded = drilled.threaded(wall, &m8(), 0.5).unwrap();
        let gone = volume(&drilled) - volume(&threaded);
        assert!(gone > 20.0 && gone < groove(8.0, 1.25) * 10.0, "{gone}");
    }

    #[test]
    fn a_bolt_and_a_nut_with_a_gap_do_not_touch() {
        let rod = Primitive::Cylinder {
            radius: 4.0,
            height: 8.0,
        }
        .build([0.0; 3])
        .unwrap();
        let block = Primitive::Box {
            size: [16.0, 16.0, 8.0],
        }
        .build([-8.0, -8.0, 0.0])
        .unwrap();
        let nut = block
            .hole(
                [0.0, 0.0, 8.0],
                &Hole {
                    diameter: 6.8,
                    depth: None,
                    flat: false,
                    head: None,
                },
                0.5,
            )
            .unwrap();
        let overlap = |gap: f64| {
            let bolt = rod
                .threaded_with_gap([4.0, 0.0, 4.0], &m8(), gap, 0.5)
                .unwrap();
            let nut = nut
                .threaded_with_gap([3.4, 0.0, 4.0], &m8(), gap, 0.5)
                .unwrap();
            // Nothing shared is told as an error: an empty body.
            bolt.boolean(Boolean::Intersection, &nut)
                .map_or(0.0, |shared| volume(&shared))
        };
        let shared = overlap(0.4);
        assert!(shared < 0.5, "{shared}");
        let narrower = rod
            .threaded_with_gap([4.0, 0.0, 4.0], &m8(), 0.4, 0.5)
            .unwrap();
        let (min, max) = narrower.bounding_box();
        assert!((max[0] - min[0] - 7.6).abs() < 0.05, "{}", max[0] - min[0]);
        assert!(
            rod.threaded_with_gap([4.0, 0.0, 4.0], &m8(), 1.0, 0.5)
                .is_err()
        );
    }

    #[test]
    fn a_hole_threaded_from_one_end_still_takes_a_thread_from_the_other() {
        let tube = Body::tube([0.0; 3], [0.0, 0.0, 1.0], 60.0, 6.0, 12.0).unwrap();
        let m14 = Thread {
            diameter: 14.0,
            pitch: 2.0,
            length: Some(15.0),
            flip: false,
        };
        // A point near the first end: its turns will lie there.
        let at = [6.0, 0.0, 5.0];
        let once = tube.threaded_with_gap(at, &m14, 0.0, 0.5).unwrap();
        let other = Thread { flip: true, ..m14 };
        let twice = once.threaded_with_gap(at, &other, 0.0, 0.5).unwrap();
        assert!(volume(&twice) < volume(&once) - 100.0);
    }

    #[test]
    fn a_hole_that_only_points_past_the_spot_takes_no_thread() {
        let block = Primitive::Box {
            size: [60.0, 100.0, 100.0],
        }
        .build([0.0; 3])
        .unwrap();
        let gallery = Body::tube([0.0, 62.0, 50.0], [1.0, 0.0, 0.0], 60.0, 0.0, 6.0).unwrap();
        // From the top, stopping well above the gallery, its wall in line
        // with the noted point.
        let other = Body::tube([11.0, 68.0, 80.0], [0.0, 0.0, 1.0], 20.0, 0.0, 6.0).unwrap();
        let block = block
            .boolean(Boolean::Difference, &gallery)
            .unwrap()
            .boolean(Boolean::Difference, &other)
            .unwrap();
        let m14 = Thread {
            diameter: 14.0,
            pitch: 2.0,
            length: Some(15.0),
            flip: false,
        };
        let at = [5.0, 68.0, 50.0];
        let once = block.threaded_with_gap(at, &m14, 0.0, 0.5).unwrap();
        let place = once
            .thread_place(at, &Thread { flip: true, ..m14 }, 0.5)
            .unwrap();
        // Along the gallery still, from its far end.
        assert!(place.axis[0] < -0.99, "{:?}", place.axis);
        assert!((place.base[0] - 60.0).abs() < 0.5, "{:?}", place.base);
    }

    #[test]
    fn a_thread_follows_a_hole_moved_a_little() {
        let block = Primitive::Box {
            size: [40.0, 20.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let (min, max) = block.bounding_box();
        let (x, y, top) = ((min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, max[2]);
        let hole = Hole {
            diameter: 6.8,
            depth: None,
            flat: false,
            head: None,
        };
        // Noted on the wall of a hole that has since moved 1 mm along X.
        let drilled = block.hole([x + 1.0, y, top], &hole, 0.5).unwrap();
        let noted = [x + 3.4, y, top - 5.0];
        let place = drilled.thread_place_kept(noted, &m8(), 0.5).unwrap();
        assert!((place.base[0] - (x + 1.0)).abs() < 0.05, "{:?}", place.base);
        // Asked about by hand it is still the point that counts.
        assert!(drilled.thread_place(noted, &m8(), 0.5).is_err());
        // Far from every hole there is nothing to follow.
        let lost = drilled
            .thread_place_kept([x + 15.0, y, top - 5.0], &m8(), 0.5)
            .unwrap_err();
        assert_eq!(lost.kind, crate::ErrorKind::MissingFace);
    }

    #[test]
    fn a_face_of_the_wrong_size_takes_no_thread() {
        let rod = Primitive::Cylinder {
            radius: 10.0,
            height: 12.0,
        }
        .build([0.0; 3])
        .unwrap();
        let err = rod.thread_place([10.0, 0.0, 6.0], &m8(), 0.5).unwrap_err();
        assert!(err.detail.contains("⌀20.00"), "{}", err.detail);
    }
}
