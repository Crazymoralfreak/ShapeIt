//! How far points are from a mesh, through a grid of its triangles: the
//! map of deviations of a part from a scan (Д-37) or of one file from
//! another (Д-32), and the check for triangles that cut each other.

use std::collections::HashMap;

use crate::linalg::{V3, add, cross, dot, norm, scale, sub};
use crate::{Soup, bounds};

/// A mesh ready for distance queries.
pub struct Distances<'a> {
    soup: &'a Soup,
    cell: f64,
    lo: V3,
    grid: HashMap<[i64; 3], Vec<u32>>,
    /// The cells that hold triangles lie in `keys.0 ..= keys.1`.
    keys: ([i64; 3], [i64; 3]),
}

/// The closest point of triangle `abc` to `p` (Ericson, Real-Time
/// Collision Detection 5.1.5).
pub fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> V3 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

fn cell_of(p: V3, lo: V3, cell: f64) -> [i64; 3] {
    [0, 1, 2].map(|i| ((p[i] - lo[i]) / cell).floor() as i64)
}

impl<'a> Distances<'a> {
    pub fn new(soup: &'a Soup) -> Self {
        let (lo, hi) = bounds(&soup.points).unwrap_or(([0.0; 3], [1.0; 3]));
        let extent = sub(hi, lo);
        let volume = extent.iter().map(|e| e.max(1e-9)).product::<f64>();
        // About two triangles per cell.
        let n = (soup.triangles.len().max(1) as f64 / 2.0).max(1.0);
        let cell = (volume / n).cbrt().max(norm(extent) * 1e-4).max(1e-9);
        let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (i, &t) in soup.triangles.iter().enumerate() {
            let [a, b, c] = soup.corners(t);
            let mut tlo = a;
            let mut thi = a;
            for p in [b, c] {
                for k in 0..3 {
                    tlo[k] = tlo[k].min(p[k]);
                    thi[k] = thi[k].max(p[k]);
                }
            }
            let (l, h) = (cell_of(tlo, lo, cell), cell_of(thi, lo, cell));
            for x in l[0]..=h[0] {
                for y in l[1]..=h[1] {
                    for z in l[2]..=h[2] {
                        grid.entry([x, y, z]).or_default().push(i as u32);
                    }
                }
            }
        }
        let mut keys = ([i64::MAX; 3], [i64::MIN; 3]);
        for k in grid.keys() {
            for i in 0..3 {
                keys.0[i] = keys.0[i].min(k[i]);
                keys.1[i] = keys.1[i].max(k[i]);
            }
        }
        Self {
            soup,
            cell,
            lo,
            grid,
            keys,
        }
    }

    /// The distance from `p` to the mesh and the closest point; `None` for
    /// an empty mesh.
    pub fn closest(&self, p: V3) -> Option<(f64, V3)> {
        self.closest_within(p, f64::INFINITY)
    }

    /// [`Distances::closest`] that looks no further than `limit`: `None`
    /// when the mesh is farther than that, found without walking the grid.
    pub fn closest_within(&self, p: V3, limit: f64) -> Option<(f64, V3)> {
        if self.soup.triangles.is_empty() {
            return None;
        }
        let centre = cell_of(p, self.lo, self.cell);
        let (kmin, kmax) = self.keys;
        // Shells of cells around `p`, from the first that reaches the
        // grid to the last that still touches it.
        let near = (0..3)
            .map(|i| (kmin[i] - centre[i]).max(centre[i] - kmax[i]).max(0))
            .max()
            .unwrap_or(0);
        let far = (0..3)
            .map(|i| (kmax[i] - centre[i]).abs().max((centre[i] - kmin[i]).abs()))
            .max()
            .unwrap_or(0);
        let mut best: Option<(f64, V3)> = None;
        // Grow shells of cells until the best found is closer than any
        // cell not looked at yet.
        for r in near..=far {
            // Every cell of this shell and beyond is farther than this.
            if self.cell * (r - 1) as f64 > limit {
                break;
            }
            let span = |i: usize| (kmin[i] - centre[i]).max(-r)..=(kmax[i] - centre[i]).min(r);
            for x in span(0) {
                for y in span(1) {
                    // Inside the shell only its two ends are new.
                    let zs = span(2);
                    let step = if x.abs().max(y.abs()) == r {
                        1
                    } else {
                        (2 * r).max(1) as usize
                    };
                    let from = if step == 1 { *zs.start() } else { -r };
                    for z in (from..=*zs.end()).step_by(step) {
                        if z < *zs.start() {
                            continue;
                        }
                        let Some(list) =
                            self.grid
                                .get(&[centre[0] + x, centre[1] + y, centre[2] + z])
                        else {
                            continue;
                        };
                        for &t in list {
                            let [a, b, c] = self.soup.corners(self.soup.triangles[t as usize]);
                            let q = closest_on_triangle(p, a, b, c);
                            let d = norm(sub(p, q));
                            if best.is_none_or(|(bd, _)| d < bd) {
                                best = Some((d, q));
                            }
                        }
                    }
                }
            }
            if let Some((d, _)) = best
                && d <= self.cell * r as f64
            {
                break;
            }
        }
        best.filter(|(d, _)| *d <= limit)
    }

    /// The signed distance: negative inside a closed mesh facing out.
    pub fn signed(&self, p: V3) -> Option<f64> {
        let (d, q) = self.closest(p)?;
        // The sign from the triangles that touch the closest point.
        let normal = self
            .soup
            .triangles
            .iter()
            .filter(|&&t| {
                let [a, b, c] = self.soup.corners(t);
                norm(sub(closest_on_triangle(q, a, b, c), q)) < 1e-9 * (1.0 + d)
            })
            .fold([0.0; 3], |s, &t| add(s, self.soup.normal(t)));
        Some(if dot(sub(p, q), normal) < 0.0 { -d } else { d })
    }
}

/// Segment `p`→`q` crosses triangle `abc` (not just touches an end).
fn segment_hits(p: V3, q: V3, a: V3, b: V3, c: V3) -> bool {
    let dir = sub(q, p);
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(dir, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 * (1.0 + norm(e1) * norm(e2) * norm(dir)) {
        return false;
    }
    let s = sub(p, a);
    let u = dot(s, h) / det;
    let k = cross(s, e1);
    let v = dot(dir, k) / det;
    let t = dot(e2, k) / det;
    let eps = 1e-9;
    u > eps && v > eps && u + v < 1.0 - eps && t > eps && t < 1.0 - eps
}

/// Pairs of triangles with no shared point that cut through each other;
/// at most `limit` pairs are checked.
pub fn self_intersections(soup: &Soup, limit: usize) -> usize {
    let d = Distances::new(soup);
    let mut found = 0;
    let mut checked = 0;
    let mut seen = std::collections::HashSet::new();
    let mut cells: Vec<_> = d.grid.values().collect();
    cells.sort();
    for list in cells {
        for (i, &x) in list.iter().enumerate() {
            for &y in &list[i + 1..] {
                if checked >= limit {
                    return found;
                }
                let (tx, ty) = (soup.triangles[x as usize], soup.triangles[y as usize]);
                if tx.iter().any(|v| ty.contains(v)) || !seen.insert((x.min(y), x.max(y))) {
                    continue;
                }
                checked += 1;
                let (a, b) = (soup.corners(tx), soup.corners(ty));
                let hits = (0..3).any(|k| segment_hits(a[k], a[(k + 1) % 3], b[0], b[1], b[2]))
                    || (0..3).any(|k| segment_hits(b[k], b[(k + 1) % 3], a[0], a[1], a[2]));
                if hits {
                    found += 1;
                }
            }
        }
    }
    found
}

/// The deviations of `points` from `to`: signed when `to` is closed.
pub fn deviations(points: &[V3], to: &Soup) -> Vec<f64> {
    let d = Distances::new(to);
    let closed = to.is_closed_manifold();
    points
        .iter()
        .map(|&p| {
            if closed {
                d.signed(p).unwrap_or(f64::NAN)
            } else {
                d.closest(p).map_or(f64::NAN, |(x, _)| x)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::*;

    #[test]
    fn distances_to_a_cube() {
        let c = cube([0.0; 3], [10.0; 3]);
        let d = Distances::new(&c);
        assert!((d.closest([15.0, 5.0, 5.0]).map(|x| x.0).unwrap_or(0.0) - 5.0).abs() < 1e-9);
        assert!((d.signed([5.0, 5.0, 2.0]).unwrap_or(0.0) + 2.0).abs() < 1e-9);
        assert!((d.signed([5.0, 5.0, 13.0]).unwrap_or(0.0) - 3.0).abs() < 1e-9);
        let far = d.closest([100.0, 100.0, 100.0]).map(|x| x.0).unwrap_or(0.0);
        assert!((far - (3.0f64).sqrt() * 90.0).abs() < 1e-6);
    }

    #[test]
    fn a_limited_search_finds_only_what_is_within_it() {
        let c = sphere(10.0, 48);
        let d = Distances::new(&c);
        for p in [[0.0, 0.0, 12.0], [30.0, -4.0, 7.0], [1.0, 2.0, 3.0]] {
            let exact = d.closest(p).map(|x| x.0).unwrap_or(f64::NAN);
            let brute = c
                .triangles
                .iter()
                .map(|&t| {
                    let [a, b, e] = c.corners(t);
                    norm(sub(p, closest_on_triangle(p, a, b, e)))
                })
                .fold(f64::INFINITY, f64::min);
            assert!((exact - brute).abs() < 1e-9, "{exact} {brute}");
            assert!(d.closest_within(p, exact + 0.1).is_some());
            assert!(d.closest_within(p, exact - 0.1).is_none());
        }
    }

    #[test]
    fn two_cubes_through_each_other_cut() {
        let mut s = cube([0.0; 3], [10.0; 3]);
        assert_eq!(self_intersections(&s, 1_000_000), 0);
        let other = cube([5.0, 5.3, 5.7], [15.0, 15.3, 15.7]);
        let base = s.points.len() as u32;
        s.points.extend(other.points);
        s.triangles
            .extend(other.triangles.iter().map(|t| t.map(|v| v + base)));
        assert!(self_intersections(&s, 1_000_000) > 0);
    }

    #[test]
    fn deviations_of_a_sphere_from_its_mesh_are_small() {
        let mesh = sphere(10.0, 32);
        let points: Vec<V3> = (0..50)
            .map(|i| {
                let a = f64::from(i) * 0.37;
                [10.0 * a.cos() * 0.6, 10.0 * a.sin() * 0.6, 8.0]
            })
            .collect();
        for d in deviations(&points, &mesh) {
            assert!(d.abs() < 0.2, "{d}");
        }
    }
}
