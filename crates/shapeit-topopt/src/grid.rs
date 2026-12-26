//! The part as cubic cells: a cell is in when its centre is inside the
//! mesh.

/// The most cells solved.
const MAX_CELLS: usize = 200_000;
/// The number of cells aimed for when no size is given.
const AIMED: f64 = 6000.0;

#[derive(Clone, Debug)]
pub struct Grid {
    pub origin: [f64; 3],
    pub cell: f64,
    pub counts: [usize; 3],
    /// Whether the cell is part of the body, x fastest.
    pub inside: Vec<bool>,
}

impl Grid {
    pub fn of(points: &[[f64; 3]], triangles: &[[u32; 3]], cell: f64) -> Result<Grid, String> {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for t in triangles {
            for &i in t {
                let p = points.get(i as usize).ok_or("the mesh is broken")?;
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
        }
        let size = [0, 1, 2].map(|k| max[k] - min[k]);
        if !size.iter().all(|s| s.is_finite() && *s > 0.0) {
            return Err("the part has no volume".into());
        }
        let volume = size.iter().product::<f64>();
        let smallest = size.iter().copied().fold(f64::INFINITY, f64::min);
        let cell = if cell > 0.0 {
            cell
        } else {
            // At least two cells across the thinnest side.
            (volume / AIMED).cbrt().min(smallest / 2.0)
        };
        if !cell.is_finite() {
            return Err("the size of a cell is wrong".into());
        }
        let counts = size.map(|s| ((s / cell).round() as usize).max(1));
        let total = counts.iter().try_fold(1usize, |a, b| a.checked_mul(*b));
        if total.is_none_or(|t| t > MAX_CELLS) {
            return Err(format!(
                "too many cells: make them larger than {cell:.2} mm"
            ));
        }
        let [nx, ny, nz] = counts;
        let mut inside = vec![false; nx * ny * nz];
        // One ray along x for each column of cells; off the middle by an
        // amount no edge lies on.
        for k in 0..nz {
            let z = min[2] + (k as f64 + 0.500_113) * cell;
            for j in 0..ny {
                let y = min[1] + (j as f64 + 0.500_071) * cell;
                let mut hits: Vec<f64> = Vec::new();
                for t in triangles {
                    let [a, b, c] = t.map(|i| points[i as usize]);
                    let side = |p: [f64; 3], q: [f64; 3]| {
                        (q[1] - p[1]) * (z - p[2]) - (q[2] - p[2]) * (y - p[1])
                    };
                    let (u, v, w) = (side(b, c), side(c, a), side(a, b));
                    let total = u + v + w;
                    if total.abs() > 1e-12
                        && ((u >= 0.0 && v >= 0.0 && w >= 0.0)
                            || (u <= 0.0 && v <= 0.0 && w <= 0.0))
                    {
                        hits.push((u * a[0] + v * b[0] + w * c[0]) / total);
                    }
                }
                hits.sort_by(f64::total_cmp);
                for pair in hits.chunks(2) {
                    let [from, to] = pair else { continue };
                    for i in 0..nx {
                        let x = min[0] + (i as f64 + 0.5) * cell;
                        if x >= *from && x <= *to {
                            inside[i + nx * (j + ny * k)] = true;
                        }
                    }
                }
            }
        }
        if !inside.iter().any(|c| *c) {
            return Err("the cells are larger than the part".into());
        }
        Ok(Grid {
            origin: min,
            cell,
            counts,
            inside,
        })
    }

    pub(crate) fn index(&self, [i, j, k]: [usize; 3]) -> usize {
        i + self.counts[0] * (j + self.counts[1] * k)
    }

    pub(crate) fn place(&self, index: usize) -> [usize; 3] {
        let [nx, ny, _] = self.counts;
        [index % nx, index / nx % ny, index / (nx * ny)]
    }

    pub(crate) fn centre(&self, index: usize) -> [f64; 3] {
        let p = self.place(index);
        [0, 1, 2].map(|k| self.origin[k] + (p[k] as f64 + 0.5) * self.cell)
    }
}
