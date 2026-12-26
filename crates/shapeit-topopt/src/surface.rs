//! The skin of the optimised shape: the level one half of the densities,
//! by tetrahedra between cell centres, which always closes up.

use std::collections::HashMap;

use crate::grid::Grid;

/// The six tetrahedra of a cube round its diagonal, by corner bits.
const TETRAHEDRA: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

pub fn surface(grid: &Grid, density: &[f64]) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let [nx, ny, nz] = grid.counts;
    // Samples at cell centres, with a ring of empty ones round them.
    let size = [nx + 2, ny + 2, nz + 2];
    let value = |p: [usize; 3]| {
        if (0..3).any(|k| p[k] == 0 || p[k] > grid.counts[k]) {
            0.0
        } else {
            density
                .get(grid.index(p.map(|v| v - 1)))
                .copied()
                .unwrap_or(0.0)
        }
    };
    let place = |p: [usize; 3]| [0, 1, 2].map(|k| grid.origin[k] + (p[k] as f64 - 0.5) * grid.cell);
    let id = |p: [usize; 3]| (p[0] + size[0] * (p[1] + size[1] * p[2])) as u64;
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut triangles = Vec::new();
    let mut made: HashMap<(u64, u64), u32> = HashMap::new();
    for z in 0..size[2] - 1 {
        for y in 0..size[1] - 1 {
            for x in 0..size[0] - 1 {
                let corner: [[usize; 3]; 8] =
                    std::array::from_fn(|c| [x + (c & 1), y + (c >> 1 & 1), z + (c >> 2)]);
                let v: [f64; 8] = corner.map(value);
                if v.iter().all(|v| *v > 0.5) || v.iter().all(|v| *v <= 0.5) {
                    continue;
                }
                for tet in TETRAHEDRA {
                    let inside: Vec<usize> = tet.iter().copied().filter(|c| v[*c] > 0.5).collect();
                    let outside: Vec<usize> =
                        tet.iter().copied().filter(|c| v[*c] <= 0.5).collect();
                    let mut cross = |a: usize, b: usize| {
                        let (i, o) = (corner[a], corner[b]);
                        let key = (id(i).min(id(o)), id(i).max(id(o)));
                        *made.entry(key).or_insert_with(|| {
                            // Kept off the corners, so no triangle is flat.
                            let t = ((v[a] - 0.5) / (v[a] - v[b])).clamp(0.02, 0.98);
                            let (p, q) = (place(i), place(o));
                            points.push([0, 1, 2].map(|k| p[k] + t * (q[k] - p[k])));
                            (points.len() - 1) as u32
                        })
                    };
                    let cut: Vec<[u32; 3]> = match (inside.as_slice(), outside.as_slice()) {
                        ([a], [b, c, d]) => vec![[cross(*a, *b), cross(*a, *c), cross(*a, *d)]],
                        ([a, b, c], [d]) => vec![[cross(*a, *d), cross(*b, *d), cross(*c, *d)]],
                        ([a, b], [c, d]) => {
                            let q = [cross(*a, *c), cross(*a, *d), cross(*b, *d), cross(*b, *c)];
                            vec![[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
                        }
                        _ => continue,
                    };
                    // Facing from the inside corners to the outside ones.
                    let middle = |set: &[usize]| {
                        [0, 1, 2].map(|k| {
                            set.iter().map(|c| place(corner[*c])[k]).sum::<f64>() / set.len() as f64
                        })
                    };
                    let (from, to) = (middle(&inside), middle(&outside));
                    for mut t in cut {
                        let [a, b, c] = t.map(|i| points[i as usize]);
                        let e = [0, 1, 2].map(|k| b[k] - a[k]);
                        let f = [0, 1, 2].map(|k| c[k] - a[k]);
                        let normal = [
                            e[1] * f[2] - e[2] * f[1],
                            e[2] * f[0] - e[0] * f[2],
                            e[0] * f[1] - e[1] * f[0],
                        ];
                        let outward: f64 = (0..3).map(|k| normal[k] * (to[k] - from[k])).sum();
                        if outward < 0.0 {
                            t.swap(1, 2);
                        }
                        triangles.push(t);
                    }
                }
            }
        }
    }
    smooth(&mut points, &triangles);
    (points, triangles)
}

/// Evens out the steps of the cells without shrinking the shape (Taubin).
fn smooth(points: &mut [[f64; 3]], triangles: &[[u32; 3]]) {
    let mut sum = vec![([0.0; 3], 0.0); points.len()];
    for step in [0.5, -0.53, 0.5, -0.53, 0.5, -0.53] {
        sum.fill(([0.0; 3], 0.0));
        for t in triangles {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                let to = points[b];
                let s = &mut sum[a];
                s.0 = [0, 1, 2].map(|i| s.0[i] + to[i]);
                s.1 += 1.0;
            }
        }
        for (p, (total, n)) in points.iter_mut().zip(&sum) {
            if *n > 0.0 {
                *p = [0, 1, 2].map(|i| p[i] + step * (total[i] / n - p[i]));
            }
        }
    }
}
