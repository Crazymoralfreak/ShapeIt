//! Plan Д-21: frames welded or bolted from profile bars along the lines of
//! a sketch in space. Each line becomes a member: the section is carried
//! along it, and where two members meet at a corner both are cut on the
//! mitre, leaving a saw kerf between them. The frame is one body; its cut
//! list gives each member's length and the angles of its ends.

use shapeit_core::profile::Segment;
use shapeit_core::{Body, CoreError, ErrorKind, Profile, Result};

/// The saw kerf left between two mitred members, mm.
pub const KERF: f64 = 0.02;

/// The sharpest corner a mitre is cut for, degrees.
const SHARPEST: f64 = 10.0;

/// One member of the cut list.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    /// The line it lies on, in the order given.
    pub line: usize,
    /// Overall length of the bar before cutting, mm.
    pub length: f64,
    /// Angle of each end cut from square, degrees (0: square, 45: a mitre
    /// of a right corner).
    pub cuts: [f64; 2],
}

/// A frame: the body, and the cut list in line order.
pub struct Frame {
    pub body: Body,
    pub members: Vec<Member>,
}

fn bad(text: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, text)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = length(a);
    (l > 1e-9 && l.is_finite()).then(|| scale(a, 1.0 / l))
}

/// The radius of the circle about the section's origin that holds it.
fn reach(outer: &[Segment]) -> f64 {
    outer
        .iter()
        .map(|s| match s {
            Segment::Line { a, .. } => a[0].hypot(a[1]),
            Segment::Arc { center, radius, .. } => center[0].hypot(center[1]) + radius,
        })
        .fold(0.0, f64::max)
}

/// The two axes across a member along `d`, turned by `rotation` degrees
/// about it. The section's x runs horizontal when the member is not
/// vertical.
fn axes(d: [f64; 3], rotation: f64) -> ([f64; 3], [f64; 3]) {
    let up = if d[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let x0 = unit(cross(up, d)).unwrap_or([1.0, 0.0, 0.0]);
    let y0 = cross(d, x0);
    let (s, c) = rotation.to_radians().sin_cos();
    let x = add(scale(x0, c), scale(y0, s));
    let y = cross(d, x);
    (x, y)
}

/// What happens at one end of a member.
enum End {
    Free,
    /// Cut by the plane through `at` with `normal` (pointing into the
    /// member), after lengthening it by `extra`.
    Cut {
        at: [f64; 3],
        normal: [f64; 3],
        extra: f64,
        angle: f64,
    },
}

/// Builds the frame of `section` (a name [`crate::section`] knows) along
/// `lines`, each from its first point to its second.
pub fn frame(lines: &[([f64; 3], [f64; 3])], section: &str, rotation: f64) -> Result<Frame> {
    if lines.is_empty() {
        return Err(bad("a frame needs at least one line"));
    }
    if !rotation.is_finite() {
        return Err(bad("the rotation must be a number"));
    }
    let (outer, holes) = crate::section(section)?;
    let radius = reach(&outer);
    let directions: Vec<[f64; 3]> = lines
        .iter()
        .enumerate()
        .map(|(i, (a, b))| {
            unit(sub(*b, *a)).ok_or_else(|| bad(format!("line {} has no length", i + 1)))
        })
        .collect::<Result<_>>()?;
    let tolerance = 1e-6
        * lines
            .iter()
            .flat_map(|(a, b)| a.iter().chain(b.iter()))
            .fold(1.0_f64, |m, v| m.max(v.abs()));
    let same = |p: [f64; 3], q: [f64; 3]| length(sub(p, q)) <= tolerance;
    // The other members' ends at a point, with their directions away from it.
    let others = |me: usize, p: [f64; 3]| -> Vec<[f64; 3]> {
        let mut away = Vec::new();
        for (j, (a, b)) in lines.iter().enumerate() {
            if j == me {
                continue;
            }
            if same(*a, p) {
                away.push(directions[j]);
            } else if same(*b, p) {
                away.push(scale(directions[j], -1.0));
            } else if point_on_segment(p, *a, *b, tolerance) {
                // A member ending on the middle of another: butts against it.
                away.push([f64::NAN; 3]);
            }
        }
        away
    };
    let end = |me: usize, p: [f64; 3], u: [f64; 3]| -> End {
        let met = others(me, p);
        match met.as_slice() {
            [] => End::Free,
            [v] if v[0].is_finite() => {
                let cos = dot(u, *v).clamp(-1.0, 1.0);
                let between = cos.acos().to_degrees();
                if between > 180.0 - 1e-6 {
                    // Straight on: a square cut with the kerf.
                    End::Cut {
                        at: add(p, scale(u, KERF / 2.0)),
                        normal: u,
                        extra: 0.0,
                        angle: 0.0,
                    }
                } else {
                    let between = between.max(SHARPEST);
                    let normal = unit(sub(u, *v)).unwrap_or(u);
                    let half = (between / 2.0).to_radians();
                    End::Cut {
                        at: add(p, scale(normal, KERF / 2.0)),
                        normal,
                        extra: radius / half.tan() + 1.0,
                        angle: 90.0 - between / 2.0,
                    }
                }
            }
            // Three or more at a node, or butting another member: cut
            // square, short of the node by the section's reach.
            _ => End::Cut {
                at: add(p, scale(u, radius + KERF / 2.0)),
                normal: u,
                extra: 0.0,
                angle: 0.0,
            },
        }
    };
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut triangles: Vec<([usize; 3], u32)> = Vec::new();
    let mut members = Vec::new();
    let mut face = 0u32;
    for (i, (a, b)) in lines.iter().enumerate() {
        let d = directions[i];
        let ends = [end(i, *a, d), end(i, *b, scale(d, -1.0))];
        let extra = |e: &End| match e {
            End::Cut { extra, .. } => *extra,
            End::Free => 0.0,
        };
        let start = sub(*a, scale(d, extra(&ends[0])));
        let run = length(sub(*b, *a)) + extra(&ends[0]) + extra(&ends[1]);
        let (x, y) = axes(d, rotation);
        let profile = Profile {
            origin: start,
            x_axis: x,
            y_axis: y,
            outer: outer.clone(),
            holes: holes.clone(),
        };
        let mut body = profile.extrude(shapeit_core::Extent::Distance { distance: run })?;
        let mut cuts = [0.0; 2];
        for (k, e) in ends.iter().enumerate() {
            if let End::Cut {
                at, normal, angle, ..
            } = e
            {
                let (kept, _) = body.split(*at, *normal)?;
                body = kept;
                cuts[k] = *angle;
            }
        }
        let mesh = body.mesh(0.02);
        let base = points.len();
        points.extend(
            mesh.positions
                .iter()
                .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]),
        );
        let along: Vec<f64> = points[base..].iter().map(|p| dot(*p, d)).collect();
        let (lo, hi) = along
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                (l.min(*v), h.max(*v))
            });
        for (f, (from, to)) in mesh.faces.iter().enumerate() {
            for t in *from..*to {
                let k = t as usize * 3;
                let index = |n: usize| base + mesh.indices[k + n] as usize;
                #[allow(clippy::cast_possible_truncation)]
                triangles.push(([index(0), index(1), index(2)], face + f as u32));
            }
        }
        #[allow(clippy::cast_possible_truncation)]
        {
            face += mesh.faces.len() as u32;
        }
        members.push(Member {
            line: i,
            length: hi - lo,
            cuts,
        });
    }
    let body = Body::from_triangles(&points, &triangles)?;
    Ok(Frame { body, members })
}

fn point_on_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3], tolerance: f64) -> bool {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 <= 0.0 {
        return false;
    }
    let t = dot(sub(p, a), ab) / l2;
    t > 1e-6 && t < 1.0 - 1e-6 && length(sub(p, add(a, scale(ab, t)))) <= tolerance
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_rectangle_of_four_bars_is_mitred_at_each_corner() {
        let p = [
            [0.0, 0.0, 0.0],
            [400.0, 0.0, 0.0],
            [400.0, 300.0, 0.0],
            [0.0, 300.0, 0.0],
        ];
        let lines: Vec<_> = (0..4).map(|i| (p[i], p[(i + 1) % 4])).collect();
        let f = frame(&lines, "tube_sq_20x2", 0.0).unwrap();
        assert_eq!(f.members.len(), 4);
        for m in &f.members {
            assert!((m.cuts[0] - 45.0).abs() < 1e-6 && (m.cuts[1] - 45.0).abs() < 1e-6);
        }
        // Outside length: the line plus half the tube each side, less the kerf.
        let long = f.members[0].length;
        assert!((long - 420.0).abs() < 0.2, "{long}");
        let (lo, hi) = f.body.bounding_box();
        assert!((hi[0] - lo[0] - 420.0).abs() < 0.5);
        assert!((hi[1] - lo[1] - 320.0).abs() < 0.5);
    }

    #[test]
    fn a_free_end_is_square_and_a_crossing_node_cuts_short() {
        let lines = [
            ([0.0, 0.0, 0.0], [0.0, 0.0, 500.0]),
            ([0.0, 0.0, 500.0], [300.0, 0.0, 500.0]),
            ([0.0, 0.0, 500.0], [0.0, 300.0, 500.0]),
        ];
        let f = frame(&lines, "al_2020", 0.0).unwrap();
        assert_eq!(f.members[0].cuts, [0.0, 0.0]);
        // Three at the top node: each is short of it by the section's reach.
        assert!(f.members[0].length < 500.0 - 10.0);
    }

    #[test]
    fn lines_without_length_or_unknown_sections_are_refused() {
        assert!(frame(&[([0.0; 3], [0.0; 3])], "al_2020", 0.0).is_err());
        assert!(frame(&[([0.0; 3], [1.0, 0.0, 0.0])], "girder_9000", 0.0).is_err());
        assert!(frame(&[], "al_2020", 0.0).is_err());
    }
}
