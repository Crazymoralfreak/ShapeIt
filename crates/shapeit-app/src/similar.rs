//! «Select similar»: from what is picked to everything like it on the same
//! body. A first pass stays close (the chain of touching edges, the rims
//! in the same plane); when that adds nothing, the whole body is searched.

use shapeit_core::measure::{EdgeShape, Element, FaceShape, Measure, measure_mesh};
use shapeit_core::mesh::Mesh;
use shapeit_document::StepId;
use shapeit_document::commands::Part;

type Picked = (StepId, Part);
type V = [f64; 3];

/// Ends closer than this, millimetres, are the same point.
const TOUCH: f64 = 0.01;
/// Edges that leave their shared end within this angle carry on smoothly.
/// A chord of an arc leans from its tangent, so it is not zero.
const SMOOTH_DEGREES: f64 = 12.0;

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn minus(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(a: V) -> f64 {
    dot(a, a).sqrt()
}

/// The same size, within what a mesh can tell.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.05_f64.max(a.abs().max(b.abs()) * 0.005)
}

fn parallel(a: V, b: V) -> bool {
    let l = length(a) * length(b);
    l > 1e-12 && (dot(a, b) / l).abs() > 0.999
}

/// `b` lies in the plane through `a` across `axis`.
fn level(a: V, b: V, axis: V) -> bool {
    let l = length(axis);
    l > 1e-12 && (dot(minus(b, a), axis) / l).abs() < 0.05
}

/// An edge's two ends and the ways it leaves them, pointing into the edge.
fn ends(mesh: &Mesh, edge: usize) -> Option<[(V, V); 2]> {
    let line: Vec<V> = mesh
        .edge_line(edge)
        .iter()
        .map(|p| p.map(f64::from))
        .collect();
    let n = line.len();
    if n < 2 || mesh.edge_closed(edge) {
        return None;
    }
    let way = |from: V, to: V| {
        let d = minus(to, from);
        let l = length(d);
        (l > 0.0).then(|| d.map(|x| x / l))
    };
    Some([
        (line[0], way(line[0], line[1])?),
        (line[n - 1], way(line[n - 1], line[n - 2])?),
    ])
}

/// The edges that carry on smoothly from `from`, and on from those.
fn chain(mesh: &Mesh, from: &[usize]) -> Vec<usize> {
    let smooth = -SMOOTH_DEGREES.to_radians().cos();
    let all: Vec<(usize, [(V, V); 2])> = mesh
        .edge_roots()
        .filter_map(|k| Some((k, ends(mesh, k)?)))
        .collect();
    let mut found = from.to_vec();
    let mut next = 0;
    while next < found.len() {
        let here = ends(mesh, found[next]);
        next += 1;
        let Some(here) = here else { continue };
        for (k, there) in &all {
            if found.contains(k) {
                continue;
            }
            let carries_on = here.iter().any(|(p, out)| {
                there
                    .iter()
                    .any(|(q, on)| length(minus(*p, *q)) < TOUCH && dot(*out, *on) < smooth)
            });
            if carries_on {
                found.push(*k);
            }
        }
    }
    found
}

fn edge_shape(mesh: &Mesh, edge: usize) -> Option<(f64, EdgeShape)> {
    match measure_mesh(mesh, Element::Edge(edge))? {
        Measure::Edge { length, shape, .. } => Some((length, shape)),
        _ => None,
    }
}

/// Is edge `b` like edge `a`: a circle of the same size facing the same
/// way, or a straight edge of the same length and direction. `near` asks
/// for the circle to lie in the same plane too.
fn edges_alike(a: &(f64, EdgeShape), b: &(f64, EdgeShape), near: bool) -> bool {
    match (&a.1, &b.1) {
        (
            EdgeShape::Circle {
                centre,
                axis,
                radius,
                degrees,
            },
            EdgeShape::Circle {
                centre: c,
                axis: x,
                radius: r,
                degrees: d,
            },
        ) => {
            same(*radius, *r)
                && (degrees - d).abs() < 2.0
                && parallel(*axis, *x)
                && (!near || level(*centre, *c, *axis))
        }
        (EdgeShape::Line { start, end }, EdgeShape::Line { start: s, end: e }) => {
            !near && same(a.0, b.0) && parallel(minus(*end, *start), minus(*e, *s))
        }
        _ => false,
    }
}

fn face_shape(mesh: &Mesh, face: usize) -> Option<(f64, FaceShape)> {
    match measure_mesh(mesh, Element::Face(face))? {
        Measure::Face { area, shape, .. } => Some((area, shape)),
        _ => None,
    }
}

/// Is face `b` like face `a`: a hole or a round of the same radius along
/// the same way, or a flat face of the same area facing the same way.
fn faces_alike(a: &(f64, FaceShape), b: &(f64, FaceShape), near: bool) -> bool {
    match (&a.1, &b.1) {
        (
            FaceShape::Cylinder {
                base,
                axis,
                radius,
                height,
            },
            FaceShape::Cylinder {
                base: q,
                axis: x,
                radius: r,
                height: h,
            },
        ) => {
            same(*radius, *r)
                && parallel(*axis, *x)
                && (!near || (same(*height, *h) && level(*base, *q, *axis)))
        }
        (
            FaceShape::Plane { normal, point, .. },
            FaceShape::Plane {
                normal: n,
                point: p,
                ..
            },
        ) => same(a.0, b.0) && dot(*normal, *n) > 0.999 && (!near || level(*point, *p, *normal)),
        _ => false,
    }
}

/// The faces and edges of one mesh that are like the ones picked on it.
fn on_mesh(mesh: &Mesh, faces: &[usize], edges: &[usize], near: bool) -> (Vec<usize>, Vec<usize>) {
    let mut out_faces = faces.to_vec();
    let like: Vec<_> = faces.iter().filter_map(|&k| face_shape(mesh, k)).collect();
    if !like.is_empty() {
        for k in mesh.face_roots() {
            if !out_faces.contains(&k)
                && face_shape(mesh, k)
                    .is_some_and(|b| like.iter().any(|a| faces_alike(a, &b, near)))
            {
                out_faces.push(k);
            }
        }
    }
    let mut out_edges = if near {
        chain(mesh, edges)
    } else {
        edges.to_vec()
    };
    let like: Vec<_> = edges.iter().filter_map(|&k| edge_shape(mesh, k)).collect();
    if !like.is_empty() {
        for k in mesh.edge_roots() {
            if !out_edges.contains(&k)
                && edge_shape(mesh, k)
                    .is_some_and(|b| like.iter().any(|a| edges_alike(a, &b, near)))
            {
                out_edges.push(k);
            }
        }
    }
    (out_faces, out_edges)
}

/// What is picked, grown by what is like it. The picked parts come first.
pub fn grown<'a>(picked: &[Picked], mesh: impl Fn(StepId) -> Option<&'a Mesh>) -> Vec<Picked> {
    let mut bodies: Vec<StepId> = Vec::new();
    for (body, _) in picked {
        if !bodies.contains(body) {
            bodies.push(*body);
        }
    }
    for near in [true, false] {
        let mut out = picked.to_vec();
        for &body in &bodies {
            let Some(mesh) = mesh(body) else { continue };
            let mine = picked.iter().filter(|(b, _)| *b == body);
            let faces: Vec<usize> = mine
                .clone()
                .filter_map(|(_, p)| match p {
                    Part::Face(k) => Some(*k),
                    _ => None,
                })
                .collect();
            let edges: Vec<usize> = mine
                .filter_map(|(_, p)| match p {
                    Part::Edge(k) => Some(*k),
                    _ => None,
                })
                .collect();
            let (faces, edges) = on_mesh(mesh, &faces, &edges, near);
            let added = faces
                .into_iter()
                .map(|k| (body, Part::Face(k)))
                .chain(edges.into_iter().map(|k| (body, Part::Edge(k))));
            for part in added {
                if !out.contains(&part) {
                    out.push(part);
                }
            }
        }
        if out.len() > picked.len() {
            return out;
        }
    }
    picked.to_vec()
}
