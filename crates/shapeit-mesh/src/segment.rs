//! Faces on a mesh (Д-9): the triangles are grouped into patches between
//! sharp edges; each patch is checked for a plane, cylinder, sphere or cone
//! that all its points lie on. A patch where a plane meets a rounded
//! surface without an edge is split into its flat parts and the rest.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::Soup;
use crate::fit::{Primitive, cone_ls, cylinder_ls, plane_ls, sphere_ls};
use crate::linalg::{V3, add, dot, norm, unit};

/// What a face of the mesh is.
pub type Surface = Option<Primitive>;

/// One face found on the mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub triangles: usize,
    /// The surface its points lie on; none for a free-form face.
    pub surface: Surface,
    /// How far its points are from that surface, in mm.
    pub deviation: f64,
}

/// The face of each triangle, and the faces.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Segments {
    pub faces: Vec<u32>,
    pub regions: Vec<Region>,
}

impl Segments {
    /// How many faces are of each kind: plane, cylinder, sphere, cone, free.
    pub fn counts(&self) -> [usize; 5] {
        let mut c = [0; 5];
        for r in &self.regions {
            let i = match r.surface {
                Some(Primitive::Plane { .. }) => 0,
                Some(Primitive::Cylinder { .. }) => 1,
                Some(Primitive::Sphere { .. }) => 2,
                Some(Primitive::Cone { .. }) => 3,
                None => 4,
            };
            c[i] += 1;
        }
        c
    }
}

/// Neighbours of each edge are on the same patch when their normals are
/// closer than this angle.
const SMOOTH_DEGREES: f64 = 32.0;
/// Triangles of one flat face have normals closer than this.
const FLAT_DEGREES: f64 = 0.5;

fn adjacency(soup: &Soup) -> Vec<Vec<usize>> {
    let mut on: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in soup.triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            on.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let mut adj = vec![Vec::new(); soup.triangles.len()];
    for list in on.values() {
        if let [a, b] = list[..] {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    adj
}

/// Groups of `members` connected through `adj` where `joins` allows it.
fn flood(
    members: &[usize],
    adj: &[Vec<usize>],
    joins: impl Fn(usize, usize) -> bool,
) -> Vec<Vec<usize>> {
    let inside: std::collections::HashSet<usize> = members.iter().copied().collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for &start in members {
        if !seen.insert(start) {
            continue;
        }
        let mut group = vec![start];
        let mut queue = VecDeque::from([start]);
        while let Some(t) = queue.pop_front() {
            for &n in &adj[t] {
                if inside.contains(&n) && !seen.contains(&n) && joins(t, n) {
                    seen.insert(n);
                    group.push(n);
                    queue.push_back(n);
                }
            }
        }
        out.push(group);
    }
    out
}

/// The points of `triangles` and their normals within those triangles.
fn points_of(soup: &Soup, triangles: &[usize]) -> (Vec<V3>, Vec<V3>) {
    let mut normals: HashMap<u32, V3> = HashMap::new();
    for &t in triangles {
        let tri = soup.triangles[t];
        let n = soup.normal(tri);
        for v in tri {
            let e = normals.entry(v).or_insert([0.0; 3]);
            *e = add(*e, n);
        }
    }
    let mut keys: Vec<u32> = normals.keys().copied().collect();
    keys.sort_unstable();
    let points = keys.iter().map(|&k| soup.points[k as usize]).collect();
    let normals = keys.iter().map(|k| unit(normals[k])).collect();
    (points, normals)
}

/// The surface all of `points` lie on within `tolerance`, simplest first.
fn recognise(points: &[V3], normals: &[V3], tolerance: f64) -> Option<(Primitive, f64)> {
    let candidates = [
        plane_ls(points),
        cylinder_ls(points, normals),
        sphere_ls(points),
        cone_ls(points, normals),
    ];
    candidates.into_iter().flatten().find_map(|p| {
        let worst = points.iter().map(|&x| p.distance(x)).fold(0.0f64, f64::max);
        // A sphere or cone that is nearly a plane or a cylinder is not one.
        let sane = match p {
            Primitive::Sphere { radius, .. } => radius < crate::size(points) * 50.0,
            Primitive::Cylinder { radius, .. } => radius < crate::size(points) * 50.0,
            Primitive::Cone { half_angle, .. } => half_angle > 0.5 && half_angle < 89.5,
            Primitive::Plane { .. } => true,
        };
        (sane && worst <= tolerance).then_some((p, worst))
    })
}

/// Finds the faces of `soup`; `tolerance` is how far, in mm, a point may
/// be from the surface of its face.
pub fn segment(soup: &Soup, tolerance: f64) -> Segments {
    let n = soup.triangles.len();
    let unit_normals: Vec<V3> = soup
        .triangles
        .iter()
        .map(|&t| unit(soup.normal(t)))
        .collect();
    let adj = adjacency(soup);
    let smooth = SMOOTH_DEGREES.to_radians().cos();
    let flat = FLAT_DEGREES.to_radians().cos();
    let all: Vec<usize> = (0..n).collect();
    let patches = flood(&all, &adj, |a, b| {
        dot(unit_normals[a], unit_normals[b]) >= smooth
    });
    let mut out = Segments {
        faces: vec![0; n],
        regions: Vec::new(),
    };
    let push = |triangles: &[usize], surface: Surface, deviation: f64, out: &mut Segments| {
        let id = out.regions.len() as u32;
        for &t in triangles {
            out.faces[t] = id;
        }
        out.regions.push(Region {
            triangles: triangles.len(),
            surface,
            deviation,
        });
    };
    for patch in patches {
        let (points, normals) = points_of(soup, &patch);
        if let Some((p, d)) = recognise(&points, &normals, tolerance) {
            push(&patch, Some(p), d, &mut out);
            continue;
        }
        // Flat parts first, then what is left.
        let flats = flood(&patch, &adj, |a, b| {
            dot(unit_normals[a], unit_normals[b]) >= flat
        });
        let mut rest = Vec::new();
        for f in flats {
            let (points, _) = points_of(soup, &f);
            let plane = plane_ls(&points).and_then(|p| {
                let worst = points.iter().map(|&x| p.distance(x)).fold(0.0f64, f64::max);
                (f.len() >= 2 && worst <= tolerance).then_some((p, worst))
            });
            match plane {
                Some((p, d)) => push(&f, Some(p), d, &mut out),
                None => rest.extend(f),
            }
        }
        for piece in flood(&rest, &adj, |_, _| true) {
            let (points, normals) = points_of(soup, &piece);
            match recognise(&points, &normals, tolerance) {
                Some((p, d)) => push(&piece, Some(p), d, &mut out),
                None => push(&piece, None, 0.0, &mut out),
            }
        }
    }
    out
}

/// The mean edge length: a scale for tolerances of a mesh.
pub fn mean_edge(soup: &Soup) -> f64 {
    let mut sum = 0.0;
    for &t in &soup.triangles {
        let [a, b, c] = soup.corners(t);
        sum += norm(crate::linalg::sub(a, b))
            + norm(crate::linalg::sub(b, c))
            + norm(crate::linalg::sub(c, a));
    }
    sum / (3 * soup.triangles.len()).max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::*;

    #[test]
    fn a_cube_has_six_planes() {
        let s = segment(&cube([0.0; 3], [10.0; 3]), 0.01);
        assert_eq!(s.counts(), [6, 0, 0, 0, 0]);
        assert!(
            s.regions
                .iter()
                .all(|r| r.triangles == 2 && r.deviation < 1e-9)
        );
    }

    #[test]
    fn a_cylinder_has_two_planes_and_a_side() {
        let s = segment(&cylinder(5.0, 20.0, 48), 0.01);
        assert_eq!(s.counts(), [2, 1, 0, 0, 0], "{:?}", s.regions);
        let side = s
            .regions
            .iter()
            .find_map(|r| match r.surface {
                Some(Primitive::Cylinder { radius, axis, .. }) => Some((radius, axis)),
                _ => None,
            })
            .unwrap_or_default();
        assert!((side.0 - 5.0).abs() < 1e-6);
        assert!(dot(side.1, [0.0, 0.0, 1.0]).abs() > 1.0 - 1e-9);
    }

    #[test]
    fn a_sphere_is_one_face() {
        let s = segment(&sphere(7.0, 24), 0.01);
        assert_eq!(s.counts(), [0, 0, 1, 0, 0]);
    }
}
