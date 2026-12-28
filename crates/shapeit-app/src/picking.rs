//! What lies under the pointer or inside a box in the viewport.
//!
//! Faces are found by a ray from the camera. Edges and vertices are found
//! by their distance on screen, so a thin edge can be clicked without
//! hitting it to the pixel, and only if no face stands in front of them.
//! Edge `k` and vertex `k` of a body are numbered as `b<n>.e<k>` and
//! `b<n>.v<k>` over MCP.

use shapeit_core::Mesh;
use shapeit_document::StepId;
use shapeit_document::commands::Part;
use shapeit_render::camera::Camera;
use shapeit_render::glam::{DVec2, DVec3};

use crate::document::Workspace;

/// What a click or a box picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    /// A vertex or an edge near the pointer, else the face under it.
    #[default]
    Auto,
    Bodies,
    Faces,
    Edges,
    Vertices,
}

impl Filter {
    pub const ALL: [Filter; 5] = [
        Filter::Auto,
        Filter::Bodies,
        Filter::Faces,
        Filter::Edges,
        Filter::Vertices,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Filter::Auto => "pick-filter-auto",
            Filter::Bodies => "pick-filter-bodies",
            Filter::Faces => "pick-filter-faces",
            Filter::Edges => "pick-filter-edges",
            Filter::Vertices => "pick-filter-vertices",
        }
    }

    fn vertices(self) -> bool {
        matches!(self, Filter::Auto | Filter::Vertices)
    }

    fn edges(self) -> bool {
        matches!(self, Filter::Auto | Filter::Edges)
    }
}

/// How near the pointer, in points, an edge or a vertex must be.
pub const EDGE_REACH: f64 = 6.0;
pub const VERTEX_REACH: f64 = 8.0;

/// The camera and the size of the viewport in points.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub camera: &'a Camera,
    pub width: f64,
    pub height: f64,
}

impl View<'_> {
    /// `point` on screen, relative to the centre (y down).
    pub fn project(&self, point: DVec3) -> Option<DVec2> {
        self.camera.project(point, self.width, self.height)
    }

    fn ray(&self, at: DVec2) -> (DVec3, DVec3) {
        self.camera.ray(at, self.width, self.height)
    }

    /// The ray through `at` (relative to the centre): origin, unit direction.
    pub fn ray_of(&self, at: DVec2) -> (DVec3, DVec3) {
        self.ray(at)
    }
}

fn point(p: [f32; 3]) -> DVec3 {
    DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

/// The point of segment `a`–`b` nearest `p`, as a fraction along it.
fn nearest_on_segment(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    let ab = b - a;
    let length = ab.length_squared();
    if length <= f64::EPSILON {
        0.0
    } else {
        ((p - a).dot(ab) / length).clamp(0.0, 1.0)
    }
}

/// The point of segment `a`–`b` nearest the ray from `origin` along the
/// unit `direction`. On screen the fraction along an edge differs from the
/// one in space under perspective, so the ray decides.
fn nearest_to_ray(a: DVec3, b: DVec3, origin: DVec3, direction: DVec3) -> DVec3 {
    let u = b - a;
    let w = a - origin;
    let (uu, ud) = (u.dot(u), u.dot(direction));
    let (uw, dw) = (u.dot(w), direction.dot(w));
    let denominator = uu - ud * ud;
    let s = if denominator > 1e-12 * uu.max(1.0) {
        ((ud * dw - uw) / denominator).clamp(0.0, 1.0)
    } else {
        0.0
    };
    a + u * s
}

/// The meshes shown, with their bodies.
fn shown(workspace: &Workspace) -> impl Iterator<Item = (StepId, &Mesh)> {
    let document = workspace.document();
    workspace
        .built
        .meshes
        .iter()
        .filter(move |(id, _)| {
            !document.looks.get(id).is_some_and(|l| l.hidden || l.frozen)
                && !workspace.left_out(**id)
        })
        .map(|(id, mesh)| (*id, &**mesh))
}

/// Everything under `at`, the nearest first: the faces the ray goes
/// through and the edges within reach, hidden ones too.
pub fn under(workspace: &Workspace, view: View<'_>, at: DVec2) -> Vec<(StepId, Part)> {
    let (origin, direction) = view.ray(at);
    let mut found: Vec<(f64, StepId, Part)> = Vec::new();
    for (id, mesh) in shown(workspace) {
        for t in mesh.along_ray(origin.to_array(), direction.to_array()) {
            let t = t as usize;
            let corner = |k: usize| point(mesh.positions[mesh.indices[t * 3 + k] as usize]);
            let corners = [corner(0), corner(1), corner(2)];
            if let Some(distance) = crate::document::hit(origin, direction, corners)
                && !workspace.cut_away(origin + direction * distance)
                && let Some(face) = mesh.face_of(t as u32)
            {
                found.push((distance, id, Part::Face(mesh.face_root(face))));
            }
        }
        for (k, line) in mesh.edges.iter().enumerate() {
            let Some(edge) = mesh.edge_root(k) else {
                continue;
            };
            for pair in line.windows(2) {
                let (a, b) = (point(pair[0]), point(pair[1]));
                let (Some(sa), Some(sb)) = (view.project(a), view.project(b)) else {
                    continue;
                };
                let s = nearest_on_segment(sa, sb, at);
                let near = nearest_to_ray(a, b, origin, direction);
                if sa.lerp(sb, s).distance(at) <= EDGE_REACH && !workspace.cut_away(near) {
                    found.push(((near - origin).dot(direction), id, Part::Edge(edge)));
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(StepId, Part)> = Vec::new();
    for (_, id, part) in found {
        if !out.contains(&(id, part)) {
            out.push((id, part));
        }
    }
    out
}

/// What is under `at` (viewport points from the centre, y down).
pub fn at(
    workspace: &Workspace,
    view: View<'_>,
    at: DVec2,
    filter: Filter,
) -> Option<(StepId, Part)> {
    let (origin, direction) = view.ray(at);
    let project = view.camera.projector(view.width, view.height);
    let surface = workspace.hit(origin, direction);
    // A point is in view if no face lies in front of it along the ray, give
    // or take a little: an edge lies on the faces it bounds.
    let slack = workspace
        .bounds()
        .map_or(0.01, |(lo, hi)| (hi - lo).length() * 0.002)
        .max(1e-4);
    let visible = |p: DVec3| {
        !workspace.cut_away(p)
            && surface
                .is_none_or(|(distance, _, _)| (p - origin).dot(direction) <= distance + slack)
    };

    if filter.vertices() {
        let mut best: Option<(f64, StepId, usize)> = None;
        for (id, mesh) in shown(workspace) {
            for (k, corner) in mesh.corners().into_iter().enumerate() {
                let p = point(corner);
                let Some(on_screen) = project(p) else {
                    continue;
                };
                let d = on_screen.distance(at);
                if d <= VERTEX_REACH && visible(p) && best.is_none_or(|(b, _, _)| d < b) {
                    best = Some((d, id, k));
                }
            }
        }
        if let Some((_, id, k)) = best {
            return Some((id, Part::Vertex(k)));
        }
    }

    if filter.edges() {
        let mut best: Option<(f64, StepId, usize)> = None;
        for (id, mesh) in shown(workspace) {
            for (k, line) in mesh.edges.iter().enumerate() {
                let Some(edge) = mesh.edge_root(k) else {
                    continue;
                };
                for pair in line.windows(2) {
                    let (a, b) = (point(pair[0]), point(pair[1]));
                    let (Some(sa), Some(sb)) = (project(a), project(b)) else {
                        continue;
                    };
                    let s = nearest_on_segment(sa, sb, at);
                    let d = sa.lerp(sb, s).distance(at);
                    if d <= EDGE_REACH
                        && best.is_none_or(|(b, _, _)| d < b)
                        && visible(nearest_to_ray(a, b, origin, direction))
                    {
                        best = Some((d, id, edge));
                    }
                }
            }
        }
        if let Some((_, id, k)) = best {
            return Some((id, Part::Edge(k)));
        }
    }

    let (_, id, face) = surface?;
    let face = workspace
        .built
        .meshes
        .get(&id)
        .map_or(face, |m| m.face_root(face));
    match filter {
        Filter::Auto | Filter::Faces => Some((id, Part::Face(face))),
        Filter::Bodies => Some((id, Part::Body)),
        Filter::Edges | Filter::Vertices => None,
    }
}

/// What lies in the box from `from` to `to`. Dragged left to right, only
/// what is wholly inside; right to left, whatever the box touches. Hidden
/// sides count: a box selects through the model.
pub fn in_box(
    workspace: &Workspace,
    view: View<'_>,
    from: DVec2,
    to: DVec2,
    filter: Filter,
) -> Vec<(StepId, Part)> {
    let crossing = to.x < from.x;
    let (lo, hi) = (from.min(to), from.max(to));
    let inside = |p: [f32; 3]| {
        view.project(point(p))
            .is_some_and(|s| s.x >= lo.x && s.x <= hi.x && s.y >= lo.y && s.y <= hi.y)
    };
    let takes = |mut points: Box<dyn Iterator<Item = [f32; 3]> + '_>| {
        if crossing {
            points.any(inside)
        } else {
            let mut any = false;
            for p in points {
                if !inside(p) {
                    return false;
                }
                any = true;
            }
            any
        }
    };
    let mut out = Vec::new();
    for (id, mesh) in shown(workspace) {
        match filter {
            Filter::Auto | Filter::Bodies => {
                if takes(Box::new(mesh.positions.iter().copied())) {
                    out.push((id, Part::Body));
                }
            }
            Filter::Faces => {
                for k in mesh.face_roots() {
                    let corners = mesh
                        .face_members(k)
                        .into_iter()
                        .filter_map(|m| mesh.faces.get(m))
                        .flat_map(|&(start, end)| start as usize * 3..end as usize * 3)
                        .filter_map(|i| mesh.indices.get(i))
                        .filter_map(|&i| mesh.positions.get(i as usize).copied());
                    if takes(Box::new(corners)) {
                        out.push((id, Part::Face(k)));
                    }
                }
            }
            Filter::Edges => {
                for k in mesh.edge_roots() {
                    if takes(Box::new(mesh.edge_line(k).into_iter())) {
                        out.push((id, Part::Edge(k)));
                    }
                }
            }
            Filter::Vertices => {
                for (k, corner) in mesh.corners().into_iter().enumerate() {
                    if inside(corner) {
                        out.push((id, Part::Vertex(k)));
                    }
                }
            }
        }
    }
    out
}

/// The part of `kind` of `mesh` nearest to `at`: how a pinned size finds
/// its part again after a rebuild.
pub fn nearest(mesh: &Mesh, kind: shapeit_document::PartKind, at: [f64; 3]) -> Option<Part> {
    use shapeit_document::PartKind;
    let at = DVec3::from(at);
    let best = |d: Box<dyn Iterator<Item = (usize, f64)> + '_>| {
        d.min_by(|x, y| x.1.total_cmp(&y.1)).map(|(k, _)| k)
    };
    match kind {
        PartKind::Vertex => best(Box::new(
            mesh.corners()
                .into_iter()
                .enumerate()
                .map(|(k, p)| (k, point(p).distance(at))),
        ))
        .map(Part::Vertex),
        PartKind::Edge => best(Box::new(mesh.edges.iter().enumerate().filter_map(
            |(k, line)| {
                let edge = mesh.edge_root(k)?;
                let d = line
                    .windows(2)
                    .map(|w| {
                        let (a, b) = (point(w[0]), point(w[1]));
                        let t = ((at - a).dot(b - a) / (b - a).length_squared().max(1e-18))
                            .clamp(0.0, 1.0);
                        (a + (b - a) * t).distance(at)
                    })
                    .fold(f64::INFINITY, f64::min);
                Some((edge, d))
            },
        )))
        .map(Part::Edge),
        PartKind::Face => best(Box::new(mesh.faces.iter().enumerate().map(
            |(k, &(start, end))| {
                let d = (start..end)
                    .filter_map(|t| {
                        let c = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
                        let [a, b, c] = [0, 1, 2].map(|i| point(mesh.positions[c[i] as usize]));
                        Some(((a + b + c) / 3.0).distance(at).min(a.distance(at)))
                    })
                    .fold(f64::INFINITY, f64::min);
                (mesh.face_root(k), d)
            },
        )))
        .map(Part::Face),
    }
}

/// The length of edge `index` of `mesh`, in millimetres.
/// A point on face `index`: the middle of its largest triangle.
pub fn face_point(mesh: &Mesh, index: usize) -> Option<[f64; 3]> {
    mesh.face_members(index)
        .into_iter()
        .filter_map(|m| mesh.faces.get(m))
        .flat_map(|&(start, end)| start..end)
        .filter_map(|t| {
            let corners = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
            let [a, b, c] = [0, 1, 2].map(|k| point(mesh.positions[corners[k] as usize]));
            Some(((b - a).cross(c - a).length(), (a + b + c) / 3.0))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, p)| [p.x, p.y, p.z])
}

/// Whether face `index` can be the wall of a hole `across` wide and `deep`
/// long, told from its triangles alone. A face is measured on its own
/// thread, and a body with threads has thousands: only these are worth it.
pub fn may_be_wall(mesh: &Mesh, index: usize, across: f64, deep: f64) -> bool {
    let full = std::f64::consts::PI * across * deep;
    let mut area = 0.0;
    let mut low = DVec3::INFINITY;
    let mut high = DVec3::NEG_INFINITY;
    let triangles = mesh
        .face_members(index)
        .into_iter()
        .filter_map(|m| mesh.faces.get(m))
        .flat_map(|&(start, end)| start..end);
    for t in triangles {
        let Some(corners) = mesh.indices.get(3 * t as usize..3 * t as usize + 3) else {
            continue;
        };
        let [a, b, c] = [0, 1, 2].map(|k| point(mesh.positions[corners[k] as usize]));
        area += (b - a).cross(c - a).length() / 2.0;
        low = low.min(a).min(b).min(c);
        high = high.max(a).max(b).max(c);
        // Too much already: a large face need not be walked to its end.
        if area > full * 1.1 {
            return false;
        }
    }
    // Half a wall still counts; a face wider than the hole can hold does not.
    area > full * 0.3 && (high - low).length() < 1.8 * across.hypot(deep)
}

/// The point a turn or a move takes from a picked part: a corner itself,
/// else the middle of what holds it, so a circle and the wall of a hole
/// give their centre.
pub fn anchor(mesh: &Mesh, part: shapeit_document::commands::Part) -> Option<[f64; 3]> {
    use shapeit_document::commands::Part;
    let points: Vec<[f32; 3]> = match part {
        Part::Vertex(k) => mesh.corners().get(k).copied().into_iter().collect(),
        Part::Edge(k) => mesh.edge_line(k),
        Part::Face(k) => mesh
            .face_members(k)
            .into_iter()
            .filter_map(|m| mesh.faces.get(m))
            .flat_map(|&(start, end)| 3 * start as usize..3 * end as usize)
            .filter_map(|i| mesh.positions.get(*mesh.indices.get(i)? as usize).copied())
            .collect(),
        Part::Body => mesh.positions.clone(),
    };
    let first = points.first()?;
    let mut low = *first;
    let mut high = *first;
    for p in &points {
        for i in 0..3 {
            low[i] = low[i].min(p[i]);
            high[i] = high[i].max(p[i]);
        }
    }
    Some([0, 1, 2].map(|i| (f64::from(low[i]) + f64::from(high[i])) / 2.0))
}

/// The point halfway along edge `index`, by length.
pub fn edge_middle(mesh: &Mesh, index: usize) -> Option<[f64; 3]> {
    let line = mesh.edge_line(index);
    let half = edge_length(mesh, index)? / 2.0;
    let mut gone = 0.0;
    for w in line.windows(2) {
        let (a, b) = (point(w[0]), point(w[1]));
        let step = a.distance(b);
        if gone + step >= half && step > 0.0 {
            let p = a + (b - a) * ((half - gone) / step);
            return Some([p.x, p.y, p.z]);
        }
        gone += step;
    }
    line.first()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
}

pub fn edge_length(mesh: &Mesh, index: usize) -> Option<f64> {
    let line = mesh.edge_line(index);
    if line.is_empty() {
        return None;
    }
    Some(
        line.windows(2)
            .map(|p| point(p[0]).distance(point(p[1])))
            .sum(),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_faces_the_size_of_a_hole_are_worth_measuring_for_a_thread() {
        // A plate with two holes 6.8 across and 14 deep.
        let mut plate = shapeit_core::Primitive::Box {
            size: [60.0, 40.0, 14.0],
        }
        .build([0.0; 3])
        .unwrap();
        for x in [15.0, 45.0] {
            let pin = shapeit_core::Primitive::Cylinder {
                radius: 3.4,
                height: 14.0,
            }
            .build([x, 20.0, 0.0])
            .unwrap();
            plate = plate
                .boolean(shapeit_core::Boolean::Difference, &pin)
                .unwrap();
        }
        let mesh = plate.mesh(shapeit_core::mesh::DISPLAY_TOLERANCE);
        let walls = mesh
            .face_roots()
            .filter(|&k| may_be_wall(&mesh, k, 6.8, 14.0))
            .count();
        assert_eq!(walls, 2);
        assert!(mesh.face_roots().count() >= 8);
    }

    #[test]
    fn the_nearest_point_of_a_segment_stays_on_it() {
        let (a, b) = (DVec2::ZERO, DVec2::new(10.0, 0.0));
        assert!((nearest_on_segment(a, b, DVec2::new(4.0, 3.0)) - 0.4).abs() < 1e-12);
        assert_eq!(nearest_on_segment(a, b, DVec2::new(-5.0, 1.0)), 0.0);
        assert_eq!(nearest_on_segment(a, b, DVec2::new(15.0, 1.0)), 1.0);
        assert_eq!(nearest_on_segment(a, a, DVec2::new(1.0, 1.0)), 0.0);
    }

    #[test]
    fn the_point_of_an_edge_nearest_a_ray_is_where_the_ray_passes() {
        let (a, b) = (DVec3::new(-10.0, 0.0, 0.0), DVec3::new(10.0, 0.0, 0.0));
        let origin = DVec3::new(3.0, -5.0, 7.0);
        let direction = (DVec3::new(3.0, 0.0, 0.0) - origin).normalize();
        assert!(nearest_to_ray(a, b, origin, direction).distance(DVec3::new(3.0, 0.0, 0.0)) < 1e-9);
        // Along the edge itself: its start.
        assert_eq!(nearest_to_ray(a, b, DVec3::ZERO, DVec3::X), a);
    }
}
