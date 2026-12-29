//! Building elements (plan phase 14): walls and what is cut into them,
//! floors, gable roofs and straight stairs. Z is up; sizes in mm.

use crate::body::{Body, Boolean};
use crate::error::{CoreError, ErrorKind, Result};
use crate::profile::{Extent, Profile, Segment};

type V3 = [f64; 3];

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

/// A closed polygon on a plane, extruded along the plane's normal.
fn prism(origin: V3, x: V3, y: V3, points: &[[f64; 2]], extent: Extent) -> Result<Body> {
    if points.len() < 3 {
        return Err(bad("an outline needs at least three corners"));
    }
    // Anticlockwise, whichever way it was given.
    let area: f64 = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    if !area.is_finite() || area.abs() <= 1.0 {
        return Err(bad("the outline has no area"));
    }
    let mut ring = points.to_vec();
    if area < 0.0 {
        ring.reverse();
    }
    let outer = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| Segment::Line { a: *a, b: *b })
        .collect();
    Profile {
        origin,
        x_axis: x,
        y_axis: y,
        outer,
        holes: Vec::new(),
    }
    .extrude(extent)
}

/// The length of a wall and the unit vector along it, in plan.
pub fn along(from: V3, to: V3) -> Result<(f64, [f64; 2])> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx.hypot(dy);
    if !(length.is_finite() && length >= 1.0) {
        return Err(bad("the two ends are too close"));
    }
    Ok((length, [dx / length, dy / length]))
}

/// A box along a wall: from `start` to `end` along it, `thick` across it,
/// from `z0` up to `z1`.
fn slice(
    from: V3,
    d: [f64; 2],
    start: f64,
    end: f64,
    thick: f64,
    z0: f64,
    z1: f64,
) -> Result<Body> {
    let across = [-d[1], d[0]];
    let at = |s: f64, t: f64| {
        [
            from[0] + d[0] * s + across[0] * t,
            from[1] + d[1] * s + across[1] * t,
        ]
    };
    let half = thick / 2.0;
    prism(
        [0.0, 0.0, z0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        &[
            at(start, -half),
            at(end, -half),
            at(end, half),
            at(start, half),
        ],
        Extent::Distance { distance: z1 - z0 },
    )
}

/// A wall on the line from `from` to `to`, standing on `from[2]`.
pub fn wall(from: V3, to: V3, height: f64, thickness: f64) -> Result<Body> {
    let (length, d) = along(from, to)?;
    if !(height >= 10.0 && thickness >= 1.0) {
        return Err(bad("a wall needs a height and a thickness"));
    }
    slice(from, d, 0.0, length, thickness, from[2], from[2] + height)
}

/// The wall another one meets at one of its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meeting {
    /// The unit direction of the other wall in plan, from the joint along
    /// it.
    pub way: [f64; 2],
    pub thickness: f64,
    /// The other wall goes on past the joint (a T), rather than ending at
    /// it (a corner).
    pub through: bool,
}

/// A wall whose ends are cut to the walls they meet: at a corner both are
/// mitred on the line between their faces, and at a T this one stops at
/// the face of the other. `meetings` are for `from` and for `to`.
pub fn joined_wall(
    from: V3,
    to: V3,
    height: f64,
    thickness: f64,
    meetings: [Option<Meeting>; 2],
) -> Result<Body> {
    let (length, d) = along(from, to)?;
    if meetings == [None, None] {
        return wall(from, to, height, thickness);
    }
    if !(height >= 10.0 && thickness >= 1.0) {
        return Err(bad("a wall needs a height and a thickness"));
    }
    let across = [-d[1], d[0]];
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
    // How far along the wall its side at `t` across ends at one end.
    let end = |k: usize, t: f64| {
        let square = if k == 0 { 0.0 } else { length };
        let Some(other) = meetings[k] else {
            return square;
        };
        // Along this wall from the joint.
        let u = if k == 0 { d } else { [-d[0], -d[1]] };
        let w = other.way;
        let turn = cross(d, w);
        if turn.abs() < 0.25 {
            return square;
        }
        let normal = [-w[1], w[0]];
        // The face of the other wall that this side runs into: at a T the
        // one towards this wall, at a corner the inner one for the inner
        // side and the outer one for the outer.
        let towards = if other.through || dot(across, w) * t > 0.0 {
            u
        } else {
            [-u[0], -u[1]]
        };
        let sign = dot(normal, towards).signum() * other.thickness / 2.0;
        let gap = [
            normal[0] * sign - across[0] * t,
            normal[1] * sign - across[1] * t,
        ];
        square + cross(gap, w) / turn
    };
    let half = thickness / 2.0;
    let at = |s: f64, t: f64| {
        [
            from[0] + d[0] * s + across[0] * t,
            from[1] + d[1] * s + across[1] * t,
        ]
    };
    let (a, b, c, e) = (end(0, -half), end(1, -half), end(1, half), end(0, half));
    if b - a < 1.0 || c - e < 1.0 {
        return wall(from, to, height, thickness);
    }
    prism(
        [0.0, 0.0, from[2]],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        &[at(a, -half), at(b, -half), at(c, half), at(e, half)],
        Extent::Distance { distance: height },
    )
}

/// The sizes of an opening in a wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// From the start of the wall to the near side of the opening.
    pub offset: f64,
    pub width: f64,
    pub height: f64,
    /// Above the floor the wall stands on.
    pub sill: f64,
}

/// The wall with the opening cut out, and a leaf `leaf` thick that fills
/// it (`None` for a bare opening).
pub fn open_wall(
    body: &Body,
    from: V3,
    to: V3,
    thickness: f64,
    gap: Gap,
    leaf: Option<f64>,
) -> Result<(Body, Option<Body>)> {
    let (length, d) = along(from, to)?;
    let fits = gap.offset >= 1.0
        && gap.width >= 10.0
        && gap.height >= 10.0
        && gap.sill >= 0.0
        && gap.offset + gap.width <= length - 1.0;
    if !fits {
        return Err(bad("the opening does not fit in the wall"));
    }
    let z = from[2] + gap.sill;
    // Through both faces, and through the foot of the wall for a door, so
    // that no face of the cutter lies on a face of the wall.
    let low = if gap.sill < 1.0 { z - 10.0 } else { z };
    let end = gap.offset + gap.width;
    let cutter = slice(
        from,
        d,
        gap.offset,
        end,
        thickness * 2.0,
        low,
        z + gap.height,
    )?;
    let cut = body.boolean(Boolean::Difference, &cutter)?;
    let leaf = match leaf {
        Some(t) => Some(slice(from, d, gap.offset, end, t, z, z + gap.height)?),
        None => None,
    };
    Ok((cut, leaf))
}

/// A floor slab under the outline at its height.
pub fn slab(points: &[V3], thickness: f64) -> Result<Body> {
    let z = points.first().map_or(0.0, |p| p[2]);
    if !thickness.is_finite() || thickness < 1.0 {
        return Err(bad("a slab needs a thickness"));
    }
    let ring: Vec<[f64; 2]> = points.iter().map(|p| [p[0], p[1]]).collect();
    prism(
        [0.0, 0.0, z],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        &ring,
        Extent::Distance {
            distance: -thickness,
        },
    )
}

/// A gable roof over the rectangle between two corners at eaves height,
/// its ridge along the longer side.
pub fn roof(from: V3, to: V3, degrees: f64, overhang: f64) -> Result<Body> {
    let (x0, x1) = (from[0].min(to[0]) - overhang, from[0].max(to[0]) + overhang);
    let (y0, y1) = (from[1].min(to[1]) - overhang, from[1].max(to[1]) + overhang);
    let fits =
        (1.0..=75.0).contains(&degrees) && overhang >= 0.0 && x1 - x0 >= 100.0 && y1 - y0 >= 100.0;
    if !fits {
        return Err(bad("a roof needs a span and a pitch of 1 to 75 degrees"));
    }
    let along_x = x1 - x0 >= y1 - y0;
    let (span, run, origin, x, y) = if along_x {
        // The gable is drawn across y and carried along x.
        (
            y1 - y0,
            x1 - x0,
            [x0, y0, from[2]],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        )
    } else {
        (
            x1 - x0,
            y1 - y0,
            [x0, y1, from[2]],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        )
    };
    let rise = span / 2.0 * degrees.to_radians().tan();
    let gable = [[0.0, 0.0], [span, 0.0], [span / 2.0, rise]];
    prism(origin, x, y, &gable, Extent::Distance { distance: run })
}

/// How a flight is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub steps: usize,
    pub rise: f64,
    pub tread: f64,
}

/// The steps between two levels with risers no higher than `riser`.
pub fn flight(from: V3, to: V3, riser: f64) -> Result<Flight> {
    let (length, _) = along(from, to)?;
    let height = to[2] - from[2];
    if !(height >= 10.0 && riser >= 50.0) {
        return Err(bad("stairs go up, with risers of at least 50 mm"));
    }
    let steps = (height / riser).ceil();
    if steps > 200.0 {
        return Err(bad("too many steps"));
    }
    Ok(Flight {
        steps: steps as usize,
        rise: height / steps,
        tread: length / steps,
    })
}

/// A straight solid flight from `from` up to `to`.
pub fn stair(from: V3, to: V3, width: f64, riser: f64) -> Result<Body> {
    let f = flight(from, to, riser)?;
    let (length, d) = along(from, to)?;
    if !width.is_finite() || width < 100.0 {
        return Err(bad("stairs are at least 100 mm wide"));
    }
    let mut side = vec![[0.0, 0.0]];
    for i in 0..f.steps {
        let top = f.rise * (i + 1) as f64;
        side.push([f.tread * i as f64, top]);
        side.push([f.tread * (i + 1) as f64, top]);
    }
    side.push([length, 0.0]);
    prism(
        from,
        [d[0], d[1], 0.0],
        [0.0, 0.0, 1.0],
        &side,
        Extent::Symmetric { distance: width },
    )
}

/// The lowest and highest point of the body. Its box is padded for
/// curved faces, too much to tell what stands on a floor.
pub fn heights(body: &Body) -> (f64, f64) {
    body.mesh(0.5)
        .positions
        .iter()
        .map(|p| f64::from(p[2]))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
            (lo.min(z), hi.max(z))
        })
}

/// What of the body lies below the height `z`: a floor plan looks down on
/// this. `None` when nothing does.
pub fn below(body: &Body, z: f64) -> Option<Body> {
    let (low, high) = heights(body);
    if low >= z - 1e-6 {
        None
    } else if high <= z + 1e-6 {
        Some(body.clone())
    } else {
        body.split([0.0, 0.0, z], [0.0, 0.0, -1.0])
            .ok()
            .map(|(kept, _)| kept)
            .or_else(|| Some(body.clone()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const A: V3 = [0.0; 3];
    const B: V3 = [4000.0, 0.0, 0.0];

    fn volume(b: &Body) -> f64 {
        b.mass_properties(1.0).volume
    }

    #[test]
    fn a_wall_is_opened_for_a_door_and_a_window() {
        let w = wall(A, B, 2700.0, 200.0).unwrap();
        assert!((volume(&w) - 4000.0 * 200.0 * 2700.0).abs() < 1.0);
        let door = Gap {
            offset: 500.0,
            width: 900.0,
            height: 2100.0,
            sill: 0.0,
        };
        let (cut, leaf) = open_wall(&w, A, B, 200.0, door, Some(40.0)).unwrap();
        let gone = 900.0 * 200.0 * 2100.0;
        assert!(
            (volume(&cut) - (volume(&w) - gone)).abs() < 1e3,
            "{}",
            volume(&cut)
        );
        assert!((volume(&leaf.unwrap()) - 900.0 * 40.0 * 2100.0).abs() < 1.0);
        let window = Gap {
            offset: 2000.0,
            width: 1200.0,
            height: 1200.0,
            sill: 900.0,
        };
        let (cut2, none) = open_wall(&cut, A, B, 200.0, window, None).unwrap();
        assert!(none.is_none() && volume(&cut2) < volume(&cut));
        let too_wide = Gap {
            width: 5000.0,
            ..window
        };
        assert!(open_wall(&w, A, B, 200.0, too_wide, None).is_err());
    }

    #[test]
    fn slabs_roofs_and_stairs_have_the_volumes_of_their_shapes() {
        let outline = [
            [0.0; 3],
            [4000.0, 0.0, 0.0],
            [4000.0, 3000.0, 0.0],
            [0.0, 3000.0, 0.0],
        ];
        let floor = slab(&outline, 200.0).unwrap();
        assert!((volume(&floor) - 4000.0 * 3000.0 * 200.0).abs() < 1.0);
        assert!(heights(&floor).1.abs() < 1e-3, "below its level");
        for corner in [[4000.0, 3000.0, 2700.0], [3000.0, 4000.0, 2700.0]] {
            let top = roof([0.0, 0.0, 2700.0], corner, 45.0, 0.0).unwrap();
            let want = 3000.0 * 1500.0 / 2.0 * 4000.0;
            assert!((volume(&top) / want - 1.0).abs() < 1e-6, "{}", volume(&top));
            for p in &top.mesh(1.0).positions {
                let inside = |i: usize| f64::from(p[i]) > -1.0 && f64::from(p[i]) < corner[i] + 1.0;
                assert!(inside(0) && inside(1), "{p:?}");
            }
        }
        let f = flight(A, [4000.0, 0.0, 2700.0], 170.0).unwrap();
        assert_eq!(f.steps, 16);
        let s = stair(A, [4000.0, 0.0, 2700.0], 1000.0, 170.0).unwrap();
        let want = 1000.0 * f.tread * f.rise * (16.0 * 17.0 / 2.0);
        assert!((volume(&s) / want - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_plan_is_what_lies_below_its_height() {
        let w = wall(A, B, 2700.0, 200.0).unwrap();
        let cut = below(&w, 1200.0).unwrap();
        assert!((volume(&cut) - 4000.0 * 200.0 * 1200.0).abs() < 1e3);
        assert!(below(&w, -10.0).is_none());
    }
}
