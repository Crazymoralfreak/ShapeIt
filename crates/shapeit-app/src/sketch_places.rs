//! Places of the bodies that a sketch can be drawn to: the corners, the
//! middles of edges, the centres of circles and faces that lie on its
//! plane.

use std::collections::{HashMap, HashSet};

use shapeit_core::Mesh;
use shapeit_document::StepId;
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

/// What one body offers a sketch, whatever its plane: gathered once for
/// each version of the body, as going through a big one takes a while.
struct Offered {
    points: Vec<(Reference, DVec3)>,
    /// Straight edges, by their ends.
    lines: Vec<[DVec3; 2]>,
    /// The other edges, and whether each closes on itself.
    round: Vec<(Vec<DVec3>, bool)>,
}

fn offered(mesh: &Mesh) -> Offered {
    let wide = |p: [f32; 3]| DVec3::from(p.map(f64::from));
    let mut out = Offered {
        points: mesh
            .corners()
            .into_iter()
            .map(|c| (Reference::Vertex, wide(c)))
            .collect(),
        lines: Vec::new(),
        round: Vec::new(),
    };
    for k in mesh.edge_roots() {
        let line: Vec<DVec3> = mesh.edge_line(k).into_iter().map(wide).collect();
        let closed = mesh.edge_closed(k);
        if closed {
            // A circle's centre is the middle of its points.
            let n = line.len().saturating_sub(1).max(1);
            let sum = line.iter().take(n).fold(DVec3::ZERO, |a, p| a + p);
            out.points.push((Reference::CircleCentre, sum / n as f64));
        } else if let Some(middle) = crate::picking::edge_middle(mesh, k) {
            out.points
                .push((Reference::EdgeMiddle, DVec3::from(middle)));
        }
        let (Some(&first), Some(&last)) = (line.first(), line.last()) else {
            continue;
        };
        let along = (last - first).normalize_or_zero();
        let straight = line.iter().all(|p| (p - first).cross(along).length() < ON);
        if straight && !closed {
            out.lines.push([first, last]);
        } else {
            out.round.push((line, closed));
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
            out.points.push((Reference::FaceCentre, at / area));
        }
    }
    out
}

/// The places and edges of the bodies for the sketch being drawn.
#[derive(Default)]
pub struct Places {
    /// By body, with the version and size of the mesh they were taken from.
    bodies: HashMap<StepId, (Option<u64>, usize, Offered)>,
    /// What the figures below are of.
    made: Option<(u64, u64, SketchPlane)>,
    on: Vec<(Reference, [f64; 2])>,
    edges: Option<Vec<Projected>>,
}

impl Places {
    /// The places on `plane`, in the sketch's coordinates (the sketch's
    /// origin is one of them), and the edges that fall on it, if `project`
    /// asks for them.
    pub fn of(
        &mut self,
        workspace: &Workspace,
        plane: &SketchPlane,
        project: bool,
    ) -> (&[(Reference, [f64; 2])], &[Projected]) {
        let key = (
            workspace.content,
            workspace.editor.revision(),
            plane.clone(),
        );
        if self.made.as_ref() != Some(&key) {
            self.take(workspace);
            self.on = self.on_plane(plane);
            self.edges = None;
            self.made = Some(key);
        }
        if project && self.edges.is_none() {
            self.edges = Some(self.projected(plane));
        }
        let edges = match &self.edges {
            Some(edges) if project => edges.as_slice(),
            _ => &[],
        };
        (&self.on, edges)
    }

    /// Brings the bodies up to what is shown.
    fn take(&mut self, workspace: &Workspace) {
        let document = workspace.document();
        let shown = |id: &StepId| !document.looks.get(id).is_some_and(|l| l.hidden);
        let meshes = &workspace.built.meshes;
        self.bodies
            .retain(|id, _| meshes.contains_key(id) && shown(id));
        for (id, mesh) in meshes.iter().filter(|(id, _)| shown(id)) {
            let version = workspace.built.versions.get(id).copied();
            let size = mesh.indices.len();
            let same = version.is_some()
                && self
                    .bodies
                    .get(id)
                    .is_some_and(|b| b.0 == version && b.1 == size);
            if !same {
                self.bodies.insert(*id, (version, size, offered(mesh)));
            }
        }
    }

    /// The bodies in the order of their numbers, so that the same model
    /// gives the same list.
    fn ordered(&self) -> impl Iterator<Item = &Offered> {
        let mut ids: Vec<_> = self.bodies.keys().copied().collect();
        ids.sort();
        ids.into_iter()
            .filter_map(|id| Some(&self.bodies.get(&id)?.2))
    }

    fn on_plane(&self, plane: &SketchPlane) -> Vec<(Reference, [f64; 2])> {
        let origin = DVec3::from(plane.origin);
        let normal = DVec3::from(plane.normal());
        let mut out = vec![(Reference::Origin, [0.0, 0.0])];
        for body in self.ordered() {
            out.extend(
                body.points
                    .iter()
                    .filter(|(_, p)| (p - origin).dot(normal).abs() < ON)
                    .map(|&(kind, p)| (kind, plane.to_sketch(p.to_array()))),
            );
        }
        out
    }

    /// The bodies' edges as they fall on `plane`: straight ones from any
    /// height, round ones when they face the plane.
    fn projected(&self, plane: &SketchPlane) -> Vec<Projected> {
        let normal = DVec3::from(plane.normal());
        let flat = |p: DVec3| plane.to_sketch(p.to_array());
        let mut out: Vec<Projected> = Vec::new();
        // The same edge from two heights counts once.
        let mut seen: HashSet<Vec<i64>> = HashSet::new();
        let mut put = |found: Projected| {
            let key = found
                .points()
                .iter()
                .flatten()
                .map(|v| (v / ON).round() as i64)
                .collect();
            if seen.insert(key) {
                out.push(found);
            }
        };
        for body in self.ordered() {
            for [first, last] in &body.lines {
                let (a, b) = (flat(*first), flat(*last));
                // An edge seen end on is a point, not a line.
                if (a[0] - b[0]).hypot(a[1] - b[1]) >= ON {
                    put(Projected::Line([a, b]));
                }
            }
            for (line, closed) in &body.round {
                let (Some(&first), Some(&last)) = (line.first(), line.last()) else {
                    continue;
                };
                let height = first.dot(normal);
                if line.iter().any(|p| (p.dot(normal) - height).abs() > ON) {
                    continue;
                }
                let (a, b) = (flat(first), flat(last));
                put(if *closed {
                    let n = line.len().saturating_sub(1).max(1);
                    let centre = line.iter().take(n).fold([0.0, 0.0], |s, p| {
                        let p = flat(*p);
                        [s[0] + p[0] / n as f64, s[1] + p[1] / n as f64]
                    });
                    let radius = (a[0] - centre[0]).hypot(a[1] - centre[1]);
                    Projected::Circle { centre, radius }
                } else {
                    Projected::Arc {
                        start: a,
                        through: flat(line[line.len() / 2]),
                        end: b,
                    }
                });
            }
        }
        out
    }
}

/// The edges as they fall on `plane`, worked out on the spot.
#[cfg(test)]
pub fn edges(workspace: &Workspace, plane: &SketchPlane) -> Vec<Projected> {
    Places::default().of(workspace, plane, true).1.to_vec()
}
