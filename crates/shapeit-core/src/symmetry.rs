//! A body that is its own reflection: uniting the two would be a boolean of
//! faces lying on each other, the slowest there is, to get the body back.

use std::collections::HashMap;

use crate::body::{Body, Boolean};
use crate::error::Result;
use crate::mesh::{DISPLAY_TOLERANCE, Mesh};

impl Body {
    /// The body united with its reflection; the body itself when the
    /// reflection fills the same space.
    pub fn with_reflection(&self, origin: [f64; 3], normal: [f64; 3]) -> Result<Body> {
        let copy = self.mirrored(origin, normal)?;
        if same_space(self, &copy) {
            return Ok(self.clone());
        }
        self.boolean(Boolean::Union, &copy)
    }
}

fn same_space(a: &Body, b: &Body) -> bool {
    let (one, other) = (
        a.mass_properties(DISPLAY_TOLERANCE),
        b.mass_properties(DISPLAY_TOLERANCE),
    );
    let size = (0..3)
        .map(|i| (one.max[i] - one.min[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    let near = (size * 1e-3).max(3.0 * DISPLAY_TOLERANCE);
    let close = |p: [f64; 3], q: [f64; 3]| (0..3).all(|i| (p[i] - q[i]).abs() <= near);
    if !close(one.min, other.min)
        || !close(one.max, other.max)
        || !close(one.centroid, other.centroid)
        || (one.volume - other.volume).abs() > one.volume.abs() * 1e-3
    {
        return false;
    }
    // Volume and bounds agree for a shape that only turns into itself by
    // half a turn: each must also lie on the other's surface.
    let (first, second) = (a.mesh(DISPLAY_TOLERANCE), b.mesh(DISPLAY_TOLERANCE));
    lies_on(&second, &first, near) && lies_on(&first, &second, near)
}

/// Whether every point and triangle middle of `of` is within `near` of the
/// surface of `on`.
fn lies_on(of: &Mesh, on: &Mesh, near: f64) -> bool {
    let grid = Grid::new(on, near);
    let at = |i: u32| of.positions.get(i as usize).map(|p| p.map(f64::from));
    let middles = of.indices.as_chunks::<3>().0.iter().filter_map(|t| {
        let (a, b, c) = (at(t[0])?, at(t[1])?, at(t[2])?);
        Some(std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0))
    });
    let corners = of.positions.iter().map(|p| p.map(f64::from));
    corners.chain(middles).all(|p| grid.touches(on, p, near))
}

/// The triangles of a mesh by the cells of space their boxes reach into.
struct Grid {
    cell: f64,
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl Grid {
    fn new(mesh: &Mesh, near: f64) -> Grid {
        let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &mesh.positions {
            for i in 0..3 {
                min[i] = min[i].min(f64::from(p[i]));
                max[i] = max[i].max(f64::from(p[i]));
            }
        }
        let size = (0..3)
            .map(|i| (max[i] - min[i]).max(0.0))
            .fold(0.0, f64::max);
        let cell = (size / 24.0).max(near * 2.0).max(1e-6);
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (t, corners) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
            for &c in corners {
                let Some(p) = mesh.positions.get(c as usize) else {
                    continue;
                };
                for i in 0..3 {
                    low[i] = low[i].min(f64::from(p[i]) - near);
                    high[i] = high[i].max(f64::from(p[i]) + near);
                }
            }
            let (low, high) = (key(low, cell), key(high, cell));
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    for z in low[2]..=high[2] {
                        cells.entry([x, y, z]).or_default().push(t as u32);
                    }
                }
            }
        }
        Grid { cell, cells }
    }

    fn touches(&self, mesh: &Mesh, p: [f64; 3], near: f64) -> bool {
        let at = |i: usize| {
            mesh.indices
                .get(i)
                .and_then(|&c| mesh.positions.get(c as usize))
                .map(|p| p.map(f64::from))
        };
        self.cells.get(&key(p, self.cell)).is_some_and(|found| {
            found.iter().any(|&t| {
                let i = t as usize * 3;
                match (at(i), at(i + 1), at(i + 2)) {
                    (Some(a), Some(b), Some(c)) => distance2(p, a, b, c) <= near * near,
                    _ => false,
                }
            })
        })
    }
}

fn key(p: [f64; 3], cell: f64) -> [i64; 3] {
    p.map(|v| (v / cell).floor() as i64)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The squared distance from `p` to the triangle `abc` (Ericson, Real-Time
/// Collision Detection, 5.1.5).
fn distance2(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let from = |v: f64, w: f64| {
        let q: [f64; 3] = std::array::from_fn(|i| a[i] + ab[i] * v + ac[i] * w);
        let d = sub(p, q);
        dot(d, d)
    };
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return from(0.0, 0.0);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return from(1.0, 0.0);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return from(d1 / (d1 - d3), 0.0);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return from(0.0, 1.0);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return from(0.0, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return from(1.0 - w, w);
    }
    let all = va + vb + vc;
    if all.abs() < f64::MIN_POSITIVE {
        return from(0.0, 0.0);
    }
    from(vb / all, vc / all)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::body::Primitive;

    fn block(size: [f64; 3], at: [f64; 3]) -> Body {
        Primitive::Box { size }.build(at).unwrap()
    }

    fn middle(body: &Body) -> [f64; 3] {
        let p = body.mass_properties(0.1);
        std::array::from_fn(|i| (p.min[i] + p.max[i]) / 2.0)
    }

    #[test]
    fn a_symmetric_body_united_with_its_reflection_is_itself() {
        let cylinder = Primitive::Cylinder {
            radius: 10.0,
            height: 30.0,
        }
        .build([0.0; 3])
        .unwrap();
        let both = cylinder
            .with_reflection(middle(&cylinder), [1.0, 0.0, 0.0])
            .unwrap();
        assert_eq!(both.face_count(), cylinder.face_count());
        assert!(same_space(&both, &cylinder));
    }

    #[test]
    fn a_body_that_only_turns_into_itself_is_still_united() {
        // A Z of blocks: its reflection has the same box, volume and centre.
        let bar = block([30.0, 10.0, 10.0], [0.0, 0.0, 0.0]);
        let middle_of_bar = middle(&bar);
        let z = bar
            .boolean(
                Boolean::Union,
                &block(
                    [10.0, 20.0, 10.0],
                    [middle_of_bar[0] + 5.0, middle_of_bar[1], -5.0],
                ),
            )
            .unwrap();
        let copy = z.mirrored(middle(&z), [1.0, 0.0, 0.0]).unwrap();
        assert!(!same_space(&z, &copy));
    }
}
