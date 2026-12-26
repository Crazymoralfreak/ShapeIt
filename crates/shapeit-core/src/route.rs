//! Pipe and cable runs (plan phase 13, Д-27): a path through points with
//! its corners bent to a radius, and the body carried along it.

use std::f64::consts::{PI, TAU};

use crate::body::Body;
use crate::error::{CoreError, ErrorKind, Result};
use crate::loft::skin_hollow;
use crate::profile::{Profile, Segment};

type V3 = [f64; 3];

/// One corner of a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// How much the run turns, degrees.
    pub degrees: f64,
    pub radius: f64,
    /// Straight length before this bend, after the one before.
    pub straight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The centre line, arcs as short chords.
    pub path: Vec<V3>,
    pub bends: Vec<Bend>,
    /// Length of the centre line, arcs exact.
    pub length: f64,
    pub last_straight: f64,
}

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}
fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn sub(a: V3, b: V3) -> V3 {
    add(a, b, -1.0)
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}
fn distance(a: V3, b: V3) -> f64 {
    let d = sub(b, a);
    dot(d, d).sqrt()
}

/// The run through `points` with corners of `radius` (0: sharp).
pub fn run(points: &[V3], radius: f64) -> Result<Run> {
    // A smooth curve drawn in a sketch comes as many short chords.
    if points.len() < 2 || points.len() > 4000 {
        return Err(bad("a route needs 2 to 4000 points"));
    }
    if !(radius.is_finite() && radius >= 0.0) || points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(bad("a route needs finite points and a radius of 0 or more"));
    }
    if points.windows(2).any(|w| distance(w[0], w[1]) < 0.01) {
        return Err(bad("two points of the route coincide"));
    }
    let mut path = vec![points[0]];
    let mut bends = Vec::new();
    let mut length = 0.0;
    let mut from = points[0];
    for w in points.windows(3) {
        let (a, corner, b) = (w[0], w[1], w[2]);
        let (into, out) = (unit(sub(corner, a)), unit(sub(b, corner)));
        let turn = dot(into, out).clamp(-1.0, 1.0).acos();
        if turn < 1e-6 {
            continue;
        }
        if turn > PI - 0.02 {
            return Err(bad("the route turns straight back on itself"));
        }
        let trim = radius * (turn / 2.0).tan();
        if trim > distance(from, corner) + 1e-9 || trim > distance(corner, b) + 1e-9 {
            return Err(bad(format!(
                "a bend of radius {radius} does not fit between the points"
            )));
        }
        let start = add(corner, into, -trim);
        let straight = distance(from, start);
        length += straight + radius * turn;
        if straight > 0.01 {
            path.push(start);
        }
        if radius > 0.0 {
            // The centre lies across from the corner, inside the turn.
            let across = unit(add(out, into, -dot(into, out)));
            let centre = add(start, across, radius);
            let steps = ((turn / (PI / 18.0)).ceil() as usize).max(2);
            for i in 1..=steps {
                let t = turn * i as f64 / steps as f64;
                let p = add(centre, across, -radius * t.cos());
                path.push(add(p, into, radius * t.sin()));
            }
        }
        from = add(corner, out, trim);
        bends.push(Bend {
            degrees: turn.to_degrees(),
            radius,
            straight,
        });
    }
    let end = points[points.len() - 1];
    let last_straight = distance(from, end);
    length += last_straight;
    if last_straight > 0.01 {
        path.push(end);
    }
    Ok(Run {
        path,
        bends,
        length,
        last_straight,
    })
}

type Quat = [f64; 4];

/// The turn taking direction `a` to direction `b`, the short way.
fn between(a: V3, b: V3) -> Quat {
    let c = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let w = 1.0 + dot(a, b);
    if w < 1e-9 {
        // Straight back: half a turn about any line across.
        let helper = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let x = unit(add(helper, a, -dot(helper, a)));
        return [0.0, x[0], x[1], x[2]];
    }
    normal([w, c[0], c[1], c[2]])
}

fn normal(q: Quat) -> Quat {
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / n)
}

/// `b` first, then `a`.
fn then(a: Quat, b: Quat) -> Quat {
    normal([
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ])
}

/// Where one copy along a path goes: the point, and the turn it has made
/// since the start of the path.
struct Station {
    at: V3,
    turn: Quat,
    heading: V3,
}

/// `count` stations `spacing` apart along `path`; 0 spreads them over the
/// whole of it. The turn follows the path without rolling.
fn stations(path: &[V3], count: u32, spacing: f64) -> Result<Vec<Station>> {
    let pieces: Vec<(V3, V3, f64)> = path
        .windows(2)
        .filter(|w| distance(w[0], w[1]) > 1e-6)
        .map(|w| (w[0], w[1], distance(w[0], w[1])))
        .collect();
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return Err(bad("the path needs at least two points apart"));
    };
    let length: f64 = pieces.iter().map(|p| p.2).sum();
    let closed = distance(first.0, last.1) < 1e-6;
    let gaps = if closed {
        count
    } else {
        count.saturating_sub(1)
    };
    let spacing = if spacing > 0.0 {
        spacing
    } else {
        length / f64::from(gaps.max(1))
    };
    if spacing * f64::from(count.saturating_sub(1)) > length + 1e-6 {
        return Err(bad(format!(
            "{count} copies {spacing} mm apart do not fit on a path of {length:.1} mm"
        )));
    }
    let start = unit(sub(first.1, first.0));
    let (mut turn, mut heading) = ([1.0, 0.0, 0.0, 0.0], start);
    let (mut index, mut before) = (0, 0.0);
    let mut out = Vec::new();
    for i in 0..count {
        let s = (spacing * f64::from(i)).min(length);
        while index + 1 < pieces.len() && s > before + pieces[index].2 + 1e-9 {
            before += pieces[index].2;
            index += 1;
            let next = unit(sub(pieces[index].1, pieces[index].0));
            turn = then(between(heading, next), turn);
            heading = next;
        }
        let (a, _, _) = pieces[index];
        out.push(Station {
            at: add(a, heading, s - before),
            turn,
            heading,
        });
    }
    Ok(out)
}

impl Body {
    /// `count` copies of the body, itself included, carried along `path`:
    /// the first stays, each next one is moved as far as its station is
    /// from the start, turned as the path turns, and rolled `roll` degrees
    /// more than the one before (90 for the links of a chain).
    pub fn along(&self, path: &[V3], count: u32, spacing: f64, roll: f64) -> Result<Body> {
        if !(spacing.is_finite() && spacing >= 0.0 && roll.is_finite()) {
            return Err(bad(
                "spacing is 0 or more, and the turn a number of degrees",
            ));
        }
        let stations = stations(path, count, spacing)?;
        let Some(start) = stations.first().map(|s| s.at) else {
            return Err(bad("there is nothing to copy"));
        };
        let mut copies = Vec::new();
        for (i, station) in stations.iter().enumerate() {
            let mut copy = self.translated(sub(station.at, start));
            let [w, x, y, z] = station.turn;
            let sine = (x * x + y * y + z * z).sqrt();
            if sine > 1e-9 {
                let degrees = (2.0 * sine.atan2(w)).to_degrees();
                copy = copy.rotated(station.at, [x, y, z], degrees)?;
            }
            let rolled = (roll * i as f64) % 360.0;
            if rolled.abs() > 1e-9 {
                copy = copy.rotated(station.at, station.heading, rolled)?;
            }
            copies.push(copy);
        }
        Body::gathered(&copies)
    }
}

/// A circle of `radius` at `at`, facing along `direction`.
fn circle(at: V3, direction: V3, radius: f64) -> Profile {
    let helper = if direction[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let x = unit(add(helper, direction, -dot(helper, direction)));
    let y = [
        direction[1] * x[2] - direction[2] * x[1],
        direction[2] * x[0] - direction[0] * x[2],
        direction[0] * x[1] - direction[1] * x[0],
    ];
    let half = |start| Segment::Arc {
        center: [0.0; 2],
        radius,
        start,
        sweep: TAU / 2.0,
    };
    Profile {
        origin: at,
        x_axis: x,
        y_axis: y,
        outer: vec![half(0.0), half(PI)],
        holes: Vec::new(),
    }
}

impl Body {
    /// A pipe (`wall` above 0) or a round bar or cable along a route.
    pub fn route(points: &[V3], diameter: f64, wall: f64, bend: f64) -> Result<Body> {
        if !(diameter.is_finite() && diameter >= 0.1 && wall.is_finite() && wall >= 0.0) {
            return Err(bad("a route needs a diameter and a wall of 0 or more"));
        }
        if wall * 2.0 >= diameter {
            return Err(bad("the wall leaves no hole"));
        }
        if bend > 0.0 && bend < diameter / 2.0 {
            return Err(bad("the bend radius is smaller than the pipe's radius"));
        }
        let run = run(points, bend)?;
        let direction = unit(sub(run.path[1], run.path[0]));
        let outer = circle(run.path[0], direction, diameter / 2.0);
        if wall <= 0.0 {
            return outer.sweep(&run.path);
        }
        let inner = circle(run.path[0], direction, diameter / 2.0 - wall);
        skin_hollow(
            &outer.carried(&run.path)?,
            &[inner.carried(&run.path)?],
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const L: [V3; 3] = [[0.0; 3], [100.0, 0.0, 0.0], [100.0, 60.0, 0.0]];

    #[test]
    fn a_corner_is_bent_and_its_length_is_that_of_the_arc() {
        let r = run(&L, 20.0).unwrap();
        assert!((r.length - (80.0 + 20.0 * PI / 2.0 + 40.0)).abs() < 1e-9);
        assert_eq!(r.bends.len(), 1);
        assert!((r.bends[0].degrees - 90.0).abs() < 1e-9);
        assert!(distance(*r.path.last().unwrap(), L[2]) < 1e-9);
        assert!((distance(r.path[1], [80.0, 0.0, 0.0])) < 1e-9);
        assert!(run(&L, 70.0).is_err(), "does not fit");
    }

    #[test]
    fn a_pipe_has_a_hole_and_a_cable_does_not() {
        let cable = Body::route(&L, 6.0, 0.0, 20.0).unwrap();
        let pipe = Body::route(&L, 6.0, 1.0, 20.0).unwrap();
        let length = run(&L, 20.0).unwrap().length;
        let solid = cable.mass_properties(0.01).volume;
        let hollow = pipe.mass_properties(0.01).volume;
        assert!((solid / (PI * 9.0 * length) - 1.0).abs() < 0.02, "{solid}");
        assert!(
            (hollow / (PI * 5.0 * length) - 1.0).abs() < 0.02,
            "{hollow}"
        );
        assert!(Body::route(&L, 6.0, 3.0, 20.0).is_err());
    }
}

#[cfg(test)]
mod along_tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::Primitive;

    fn link() -> Body {
        Primitive::Box {
            size: [6.0, 4.0, 1.0],
        }
        .build([-3.0, -2.0, -0.5])
        .unwrap()
    }

    #[test]
    fn copies_stand_along_the_path_turned_with_it_and_rolled() {
        // Along X, then up Y.
        let path = [[0.0; 3], [20.0, 0.0, 0.0], [20.0, 20.0, 0.0]];
        let chain = link().along(&path, 5, 0.0, 90.0).unwrap();
        let (min, max) = chain.bounding_box();
        // The last link is at the end of the path, its long side along Y
        // and, after four quarter turns, flat again.
        assert!((max[1] - 23.0).abs() < 0.25, "{max:?}");
        assert!((max[0] - 23.0).abs() < 0.25, "{max:?}");
        assert!(
            (min[2] + 2.0).abs() < 0.25,
            "every other link stands: {min:?}"
        );
        let volume = chain.mass_properties(0.01).volume;
        assert!((volume - 5.0 * 24.0).abs() < 0.1, "{volume}");
        assert!(link().along(&path, 5, 15.0, 0.0).is_err());
    }
}
