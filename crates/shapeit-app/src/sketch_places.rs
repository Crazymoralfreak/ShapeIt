//! Places of the bodies that a sketch can be drawn to: the corners, the
//! middles of edges, the centres of circles and faces that lie on its
//! plane.

use shapeit_render::glam::DVec3;
use shapeit_sketch::SketchPlane;
use shapeit_sketch::snap::Reference;

use crate::document::Workspace;

/// How far off the plane still counts as on it, in millimetres.
const ON: f64 = 0.05;

/// An edge of a body seen on the sketch's plane, to be copied into it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projected {
    Line([[f64; 2]; 2]),
    Circle {
        centre: [f64; 2],
        radius: f64,
    },
    Arc {
        start: [f64; 2],
        through: [f64; 2],
        end: [f64; 2],
    },
}

impl Projected {
    /// Points along it, for drawing and for picking.
    pub fn points(self) -> Vec<[f64; 2]> {
        let round = |c: [f64; 2], r: f64, from: f64, sweep: f64| {
            (0..=48)
                .map(|i| {
                    let a = from + sweep * f64::from(i) / 48.0;
                    [c[0] + r * a.cos(), c[1] + r * a.sin()]
                })
                .collect()
        };
        match self {
            Projected::Line(ends) => ends.to_vec(),
            Projected::Circle { centre, radius } => {
                round(centre, radius, 0.0, std::f64::consts::TAU)
            }
            Projected::Arc {
                start,
                through,
                end,
            } => match circle_of(start, through, end) {
                Some((c, r)) => {
                    let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
                    let turn =
                        |p: [f64; 2]| (angle(p) - angle(start)).rem_euclid(std::f64::consts::TAU);
                    let sweep = if turn(through) <= turn(end) {
                        turn(end)
                    } else {
                        turn(end) - std::f64::consts::TAU
                    };
                    round(c, r, angle(start), sweep)
                }
                None => vec![start, through, end],
            },
        }
    }
}

/// The circle through three points, unless they are in a line.
fn circle_of(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let sq = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
    let x = (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d;
    let y = (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d;
    Some(([x, y], (a[0] - x).hypot(a[1] - y)))
}

/// The bodies' edges as they fall on `plane`: straight ones from any
/// height, round ones when they face the plane.
pub fn edges(workspace: &Workspace, plane: &SketchPlane) -> Vec<Projected> {
    let normal = DVec3::from(plane.normal());
    let flat = |p: [f32; 3]| plane.to_sketch(DVec3::from(p.map(f64::from)).to_array());
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < ON;
    let mut out: Vec<Projected> = Vec::new();
    let document = workspace.document();
    for (id, mesh) in &workspace.built.meshes {
        if document.looks.get(id).is_some_and(|l| l.hidden) {
            continue;
        }
        for k in mesh.edge_roots() {
            let line = mesh.edge_line(k);
            let (Some(first), Some(last)) = (line.first().copied(), line.last().copied()) else {
                continue;
            };
            let (a, b) = (flat(first), flat(last));
            let straight = {
                let from = DVec3::from(first.map(f64::from));
                let along = DVec3::from(last.map(f64::from)) - from;
                line.iter().all(|p| {
                    (DVec3::from(p.map(f64::from)) - from)
                        .cross(along.normalize_or_zero())
                        .length()
                        < ON
                })
            };
            let found = if straight && !mesh.edge_closed(k) {
                // An edge seen end on is a point, not a line.
                (!near(a, b)).then_some(Projected::Line([a, b]))
            } else {
                let height = |p: [f32; 3]| DVec3::from(p.map(f64::from)).dot(normal);
                if line.iter().any(|p| (height(*p) - height(first)).abs() > ON) {
                    None
                } else if mesh.edge_closed(k) {
                    let n = line.len().saturating_sub(1).max(1);
                    let centre = line.iter().take(n).fold([0.0, 0.0], |s, p| {
                        let p = flat(*p);
                        [s[0] + p[0] / n as f64, s[1] + p[1] / n as f64]
                    });
                    let radius = (a[0] - centre[0]).hypot(a[1] - centre[1]);
                    Some(Projected::Circle { centre, radius })
                } else {
                    Some(Projected::Arc {
                        start: a,
                        through: flat(line[line.len() / 2]),
                        end: b,
                    })
                }
            };
            // The same edge from two heights counts once.
            if let Some(found) = found
                && !out.iter().any(|o| {
                    let (p, q) = (o.points(), found.points());
                    p.len() == q.len() && p.iter().zip(&q).all(|(x, y)| near(*x, *y))
                })
            {
                out.push(found);
            }
        }
    }
    out
}

/// The places on `plane`, in the sketch's coordinates. The sketch's origin
/// is one of them.
pub fn on(workspace: &Workspace, plane: &SketchPlane) -> Vec<(Reference, [f64; 2])> {
    let origin = DVec3::from(plane.origin);
    let normal = DVec3::from(plane.normal());
    let mut out = vec![(Reference::Origin, [0.0, 0.0])];
    let mut put = |kind, p: DVec3| {
        if (p - origin).dot(normal).abs() < ON {
            out.push((kind, plane.to_sketch(p.to_array())));
        }
    };
    let wide = |p: [f32; 3]| DVec3::from(p.map(f64::from));
    let document = workspace.document();
    for (id, mesh) in &workspace.built.meshes {
        if document.looks.get(id).is_some_and(|l| l.hidden) {
            continue;
        }
        for corner in mesh.corners() {
            put(Reference::Vertex, wide(corner));
        }
        for k in mesh.edge_roots() {
            let line = mesh.edge_line(k);
            if mesh.edge_closed(k) {
                // A circle's centre is the middle of its points.
                let n = line.len().saturating_sub(1).max(1);
                let sum = line.iter().take(n).fold(DVec3::ZERO, |a, p| a + wide(*p));
                put(Reference::CircleCentre, sum / n as f64);
            } else if let Some(middle) = crate::picking::edge_middle(mesh, k) {
                put(Reference::EdgeMiddle, DVec3::from(middle));
            }
        }
        for k in mesh.face_roots() {
            let (mut area, mut at, mut flat) = (0.0, DVec3::ZERO, true);
            for m in mesh.face_members(k) {
                let info = mesh.face_info(m);
                flat &= info.flat;
                area += info.area;
                at += DVec3::from(info.centre) * info.area;
            }
            if flat && area > 0.0 {
                put(Reference::FaceCentre, at / area);
            }
        }
    }
    out
}
