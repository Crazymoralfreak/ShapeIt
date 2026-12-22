//! Triangle meshes and point clouds that come from outside: STL, OBJ, 3MF
//! and scans. Repair them into closed, manifold meshes (Д-9), simplify and
//! smooth them, recognise planes, cylinders, spheres and cones on them,
//! fit primitives to point clouds (Д-37) and measure how far one shape is
//! from another (Д-32).
//!
//! Everything here is plain arithmetic on `f64`; nothing panics on bad
//! input, and every result is the same for the same input.

pub mod deviation;
pub mod fit;
pub mod linalg;
pub mod repair;
pub mod segment;
pub mod simplify;

use std::collections::HashMap;

use linalg::{V3, cross, dot, norm, sub};

pub use deviation::Distances;
pub use fit::{Fit, Kind, Primitive};
pub use repair::{Report, repair};
pub use segment::{Segments, Surface, segment};

/// A triangle mesh as read: points, and triangles counter-clockwise seen
/// from outside (if the file got that right).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Soup {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

/// Points of a scan, with normals when the file has them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cloud {
    pub points: Vec<V3>,
    pub normals: Vec<V3>,
}

/// The box around points: `None` when there are none.
pub fn bounds(points: &[V3]) -> Option<(V3, V3)> {
    let first = *points.first()?;
    Some(points.iter().fold((first, first), |(mut lo, mut hi), p| {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
        (lo, hi)
    }))
}

/// The diagonal of the box around points; 0 for none.
pub fn size(points: &[V3]) -> f64 {
    bounds(points).map_or(0.0, |(lo, hi)| norm(sub(hi, lo)))
}

impl Soup {
    pub fn corners(&self, t: [u32; 3]) -> [V3; 3] {
        t.map(|i| self.points.get(i as usize).copied().unwrap_or_default())
    }

    /// Twice the area times the unit normal of triangle `t`.
    pub fn normal(&self, t: [u32; 3]) -> V3 {
        let [a, b, c] = self.corners(t);
        cross(sub(b, a), sub(c, a))
    }

    pub fn area(&self) -> f64 {
        self.triangles
            .iter()
            .map(|&t| norm(self.normal(t)) / 2.0)
            .sum()
    }

    /// The volume inside, positive when the triangles face out; it means
    /// something only for a closed mesh.
    pub fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|&t| {
                let [a, b, c] = self.corners(t);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// Whether the indices name existing points and every point is finite.
    pub fn is_valid(&self) -> bool {
        let n = self.points.len();
        self.points.iter().flatten().all(|v| v.is_finite())
            && self.triangles.iter().flatten().all(|&i| (i as usize) < n)
    }

    /// Each edge is used by exactly two triangles, once in each direction:
    /// a closed, manifold, consistently oriented mesh.
    pub fn is_closed_manifold(&self) -> bool {
        if self.triangles.is_empty() || !self.is_valid() {
            return false;
        }
        let mut uses: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if a == b {
                    return false;
                }
                *uses.entry((a, b)).or_default() += 1;
            }
        }
        uses.iter()
            .all(|(&(a, b), &n)| n == 1 && uses.get(&(b, a)) == Some(&1))
    }

    /// The triangles as `shapeit_core::Body::from_triangles` takes them,
    /// with a face per triangle given by `faces` (or face 0).
    pub fn indexed(&self, faces: Option<&[u32]>) -> Vec<([usize; 3], u32)> {
        self.triangles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    t.map(|v| v as usize),
                    faces.and_then(|f| f.get(i).copied()).unwrap_or(0),
                )
            })
            .collect()
    }

    /// Drops points no triangle uses and numbers the rest again.
    pub fn compact(&mut self) {
        let mut map = vec![u32::MAX; self.points.len()];
        let mut points = Vec::new();
        for t in &mut self.triangles {
            for v in t.iter_mut() {
                let i = *v as usize;
                if map[i] == u32::MAX {
                    map[i] = points.len() as u32;
                    points.push(self.points[i]);
                }
                *v = map[i];
            }
        }
        self.points = points;
    }
}

/// Neighbours of every point along the triangles' edges.
pub(crate) fn neighbours(soup: &Soup) -> Vec<Vec<u32>> {
    let mut n: Vec<Vec<u32>> = vec![Vec::new(); soup.points.len()];
    for t in &soup.triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if !n[a as usize].contains(&b) {
                n[a as usize].push(b);
            }
            if !n[b as usize].contains(&a) {
                n[b as usize].push(a);
            }
        }
    }
    n
}

/// Normals of the points: the area-weighted mean of their triangles'.
pub fn point_normals(soup: &Soup) -> Vec<V3> {
    let mut normals = vec![[0.0; 3]; soup.points.len()];
    for &t in &soup.triangles {
        let n = soup.normal(t);
        for v in t {
            let p = &mut normals[v as usize];
            *p = linalg::add(*p, n);
        }
    }
    normals.into_iter().map(linalg::unit).collect()
}

pub mod shapes {
    //! Simple closed meshes: for tests here and in other crates.
    use super::*;
    use std::f64::consts::PI;

    /// A box from `lo` to `hi`, twelve triangles facing out.
    pub fn cube(lo: V3, hi: V3) -> Soup {
        let p = |x: usize, y: usize, z: usize| {
            [
                if x == 0 { lo[0] } else { hi[0] },
                if y == 0 { lo[1] } else { hi[1] },
                if z == 0 { lo[2] } else { hi[2] },
            ]
        };
        let points = vec![
            p(0, 0, 0),
            p(1, 0, 0),
            p(1, 1, 0),
            p(0, 1, 0),
            p(0, 0, 1),
            p(1, 0, 1),
            p(1, 1, 1),
            p(0, 1, 1),
        ];
        let quads = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [1, 2, 6, 5],
            [0, 4, 7, 3],
        ];
        let triangles = quads
            .iter()
            .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
            .collect();
        Soup { points, triangles }
    }

    /// A closed cylinder around z: `n` sides, radius `r`, height `h`.
    pub fn cylinder(r: f64, h: f64, n: u32) -> Soup {
        let mut points = Vec::new();
        for k in 0..n {
            let a = 2.0 * PI * f64::from(k) / f64::from(n);
            points.push([r * a.cos(), r * a.sin(), 0.0]);
            points.push([r * a.cos(), r * a.sin(), h]);
        }
        let (bottom, top) = (2 * n, 2 * n + 1);
        points.push([0.0, 0.0, 0.0]);
        points.push([0.0, 0.0, h]);
        let mut triangles = Vec::new();
        for k in 0..n {
            let (a0, a1) = (2 * k, 2 * k + 1);
            let (b0, b1) = (2 * ((k + 1) % n), 2 * ((k + 1) % n) + 1);
            triangles.push([a0, b0, b1]);
            triangles.push([a0, b1, a1]);
            triangles.push([bottom, b0, a0]);
            triangles.push([top, a1, b1]);
        }
        Soup { points, triangles }
    }

    /// A sphere by latitude and longitude.
    pub fn sphere(r: f64, n: u32) -> Soup {
        let mut points = vec![[0.0, 0.0, -r], [0.0, 0.0, r]];
        for i in 1..n {
            let lat = -PI / 2.0 + PI * f64::from(i) / f64::from(n);
            for j in 0..2 * n {
                let lon = PI * f64::from(j) / f64::from(n);
                points.push([
                    r * lat.cos() * lon.cos(),
                    r * lat.cos() * lon.sin(),
                    r * lat.sin(),
                ]);
            }
        }
        let ring = |i: u32, j: u32| 2 + (i - 1) * 2 * n + j % (2 * n);
        let mut triangles = Vec::new();
        for j in 0..2 * n {
            triangles.push([0, ring(1, j + 1), ring(1, j)]);
            triangles.push([1, ring(n - 1, j), ring(n - 1, j + 1)]);
            for i in 1..n - 1 {
                triangles.push([ring(i, j), ring(i, j + 1), ring(i + 1, j + 1)]);
                triangles.push([ring(i, j), ring(i + 1, j + 1), ring(i + 1, j)]);
            }
        }
        Soup { points, triangles }
    }
}

#[cfg(test)]
mod tests {
    use super::shapes::*;

    #[test]
    fn test_shapes_are_closed_and_face_out() {
        for s in [
            cube([0.0; 3], [10.0, 20.0, 30.0]),
            cylinder(5.0, 10.0, 32),
            sphere(5.0, 16),
        ] {
            assert!(s.is_closed_manifold());
            assert!(s.volume() > 0.0);
        }
        assert!((cube([0.0; 3], [10.0, 20.0, 30.0]).volume() - 6000.0).abs() < 1e-9);
    }
}
