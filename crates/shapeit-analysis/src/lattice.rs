//! Filling a closed body with a lattice inside a shell (Д-10): an implicit
//! field sampled on a grid and cut into triangles by marching tetrahedra,
//! which always gives a closed, manifold mesh.

use std::collections::HashMap;

use shapeit_mesh::Soup;
use shapeit_mesh::deviation::closest_on_triangle;
use shapeit_mesh::linalg::{V3, add, norm, scale, sub};

use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Gyroid,
    SchwarzP,
    Honeycomb,
    /// A cubic grid of square struts.
    Struts,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lattice {
    pub pattern: Pattern,
    /// Period of the pattern, mm.
    pub cell: f64,
    /// Thickness of the lattice walls or struts, mm.
    pub thickness: f64,
    /// Thickness of the solid skin of the body, mm; 0 for none.
    pub shell: f64,
    /// Step of the sampling grid, mm.
    pub step: f64,
}

const MAX_NODES: usize = 6_000_000;

/// The distance from the lattice wall surface: negative inside the wall.
fn pattern_field(pattern: Pattern, cell: f64, thickness: f64, p: V3) -> f64 {
    let k = std::f64::consts::TAU / cell;
    let [x, y, z] = [p[0] * k, p[1] * k, p[2] * k];
    let half = thickness / 2.0;
    match pattern {
        // |g| / |∇g| estimates the distance to the surface g = 0.
        Pattern::Gyroid => {
            let g = x.sin() * y.cos() + y.sin() * z.cos() + z.sin() * x.cos();
            g.abs() / (k * 1.5) - half
        }
        Pattern::SchwarzP => {
            let g = x.cos() + y.cos() + z.cos();
            g.abs() / (k * 1.5) - half
        }
        Pattern::Honeycomb => {
            // Hexagonal columns of width `cell` across the flats.
            let row = cell * 3f64.sqrt() / 2.0;
            let mut best = f64::MAX;
            let mut second = f64::MAX;
            let j0 = (p[1] / row).floor() as i64;
            for j in j0 - 1..=j0 + 2 {
                let shift = if j.rem_euclid(2) == 0 {
                    0.0
                } else {
                    cell / 2.0
                };
                let i0 = ((p[0] - shift) / cell).floor() as i64;
                for i in i0 - 1..=i0 + 2 {
                    let d = ((p[0] - shift - i as f64 * cell).powi(2)
                        + (p[1] - j as f64 * row).powi(2))
                    .sqrt();
                    if d < best {
                        second = best;
                        best = d;
                    } else {
                        second = second.min(d);
                    }
                }
            }
            (second - best) / 2.0 - half
        }
        Pattern::Struts => {
            let off = |v: f64| {
                let m = v.rem_euclid(cell);
                m.min(cell - m)
            };
            let (a, b, c) = (off(p[0]), off(p[1]), off(p[2]));
            a.max(b).min(b.max(c)).min(a.max(c)) - half
        }
    }
}

struct Grid {
    lo: V3,
    step: f64,
    n: [usize; 3],
}

impl Grid {
    fn index(&self, i: [usize; 3]) -> usize {
        (i[2] * self.n[1] + i[1]) * self.n[0] + i[0]
    }

    fn point(&self, i: [usize; 3]) -> V3 {
        [0, 1, 2].map(|k| self.lo[k] + i[k] as f64 * self.step)
    }
}

/// The signed distance to the closed mesh at every node, clamped to
/// `band`: negative inside.
fn distance_field(soup: &Soup, grid: &Grid, band: f64) -> Vec<f64> {
    let mut d = vec![band; grid.n[0] * grid.n[1] * grid.n[2]];
    // Unsigned distance in a band around the surface.
    for &t in &soup.triangles {
        let [a, b, c] = soup.corners(t);
        let range = |k: usize| {
            let lo = a[k].min(b[k]).min(c[k]) - band;
            let hi = a[k].max(b[k]).max(c[k]) + band;
            let first = ((lo - grid.lo[k]) / grid.step).floor().max(0.0) as usize;
            let last = ((hi - grid.lo[k]) / grid.step).ceil().max(0.0) as usize;
            first..=last.min(grid.n[k] - 1)
        };
        for z in range(2) {
            for y in range(1) {
                for x in range(0) {
                    let p = grid.point([x, y, z]);
                    let dist = norm(sub(p, closest_on_triangle(p, a, b, c)));
                    let at = &mut d[grid.index([x, y, z])];
                    *at = at.min(dist);
                }
            }
        }
    }
    // Sign: count crossings of a ray along z through each column.
    let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); grid.n[0] * grid.n[1]];
    // Off the node by a hair so the ray meets no edge or corner.
    let jitter = [grid.step * 1.23e-5, grid.step * 3.71e-5];
    for &t in &soup.triangles {
        let [a, b, c] = soup.corners(t);
        let range = |k: usize| {
            let lo = a[k].min(b[k]).min(c[k]);
            let hi = a[k].max(b[k]).max(c[k]);
            let first = ((lo - grid.lo[k]) / grid.step).floor().max(0.0) as usize;
            let last = ((hi - grid.lo[k]) / grid.step).ceil().max(0.0) as usize;
            first..=last.min(grid.n[k] - 1)
        };
        let det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
        if det.abs() < 1e-12 {
            continue;
        }
        for y in range(1) {
            for x in range(0) {
                let p = grid.point([x, y, 0]);
                let (px, py) = (p[0] + jitter[0], p[1] + jitter[1]);
                let u = ((b[1] - c[1]) * (px - c[0]) + (c[0] - b[0]) * (py - c[1])) / det;
                let v = ((c[1] - a[1]) * (px - c[0]) + (a[0] - c[0]) * (py - c[1])) / det;
                let w = 1.0 - u - v;
                if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                    crossings[y * grid.n[0] + x].push(u * a[2] + v * b[2] + w * c[2]);
                }
            }
        }
    }
    for y in 0..grid.n[1] {
        for x in 0..grid.n[0] {
            let list = &mut crossings[y * grid.n[0] + x];
            list.sort_by(f64::total_cmp);
            let mut next = 0;
            let mut inside = false;
            for z in 0..grid.n[2] {
                let h = grid.point([x, y, z])[2];
                while next < list.len() && list[next] < h {
                    inside = !inside;
                    next += 1;
                }
                if inside {
                    let at = &mut d[grid.index([x, y, z])];
                    *at = -*at;
                }
            }
        }
    }
    d
}

/// The six tetrahedra of a cube, all sharing its diagonal 0–7, so that
/// neighbouring cubes cut their faces the same way.
const TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

/// The surface where the field is zero, solid where it is negative.
fn march(grid: &Grid, field: &[f64]) -> Soup {
    let mut soup = Soup::default();
    let mut edges: HashMap<(usize, usize), u32> = HashMap::new();
    for z in 0..grid.n[2] - 1 {
        for y in 0..grid.n[1] - 1 {
            for x in 0..grid.n[0] - 1 {
                let corner = |c: usize| [x + (c & 1), y + ((c >> 1) & 1), z + ((c >> 2) & 1)];
                for tet in TETS {
                    let nodes: [usize; 4] = tet.map(|c| grid.index(corner(c)));
                    let inside: Vec<usize> = (0..4).filter(|&i| field[nodes[i]] < 0.0).collect();
                    if inside.is_empty() || inside.len() == 4 {
                        continue;
                    }
                    let outside: Vec<usize> = (0..4).filter(|&i| field[nodes[i]] >= 0.0).collect();
                    let mut vertex = |i: usize, o: usize, soup: &mut Soup| -> u32 {
                        let (a, b) = (nodes[i], nodes[o]);
                        *edges.entry((a.min(b), a.max(b))).or_insert_with(|| {
                            let (fa, fb) = (field[a], field[b]);
                            // Kept off the nodes so no triangle collapses.
                            let t = (fa / (fa - fb)).clamp(0.01, 0.99);
                            let pa = grid.point(corner(tet[i]));
                            let pb = grid.point(corner(tet[o]));
                            soup.points.push(add(pa, scale(sub(pb, pa), t)));
                            (soup.points.len() - 1) as u32
                        })
                    };
                    let polygon: Vec<u32> = match (inside.len(), outside.len()) {
                        (1, 3) => outside
                            .iter()
                            .map(|&o| vertex(inside[0], o, &mut soup))
                            .collect(),
                        (3, 1) => inside
                            .iter()
                            .map(|&i| vertex(i, outside[0], &mut soup))
                            .collect(),
                        _ => [(0, 0), (0, 1), (1, 1), (1, 0)]
                            .iter()
                            .map(|&(i, o)| vertex(inside[i], outside[o], &mut soup))
                            .collect(),
                    };
                    // Face away from the solid.
                    let centre = |list: &[usize]| {
                        let sum = list
                            .iter()
                            .fold([0.0; 3], |s, &i| add(s, grid.point(corner(tet[i]))));
                        scale(sum, 1.0 / list.len() as f64)
                    };
                    let outward = sub(centre(&outside), centre(&inside));
                    for k in 1..polygon.len() - 1 {
                        let mut t = [polygon[0], polygon[k], polygon[k + 1]];
                        let n = soup.normal(t);
                        if shapeit_mesh::linalg::dot(n, outward) < 0.0 {
                            t.swap(1, 2);
                        }
                        soup.triangles.push(t);
                    }
                }
            }
        }
    }
    soup
}

/// The body with a skin of `shell` and the pattern inside.
pub fn fill(body: &Soup, lattice: &Lattice) -> Result<Soup, Error> {
    let l = *lattice;
    if body.triangles.is_empty() {
        return Err(Error::Empty);
    }
    if !body.is_closed_manifold() {
        return Err(Error::Open);
    }
    let ok = |v: f64| v.is_finite() && v > 0.0;
    if !ok(l.cell) || !ok(l.thickness) || !ok(l.step) || !l.shell.is_finite() || l.shell < 0.0 {
        return Err(Error::Range);
    }
    if l.thickness >= l.cell {
        return Err(Error::Range);
    }
    let (lo, hi) = shapeit_mesh::bounds(&body.points).ok_or(Error::Empty)?;
    let lo = [0, 1, 2].map(|k| lo[k] - 2.0 * l.step);
    let n = [0, 1, 2].map(|k| ((hi[k] + 2.0 * l.step - lo[k]) / l.step).ceil() as usize + 1);
    if n.iter().any(|&v| v > 2000) || n[0].saturating_mul(n[1]).saturating_mul(n[2]) > MAX_NODES {
        return Err(Error::TooLarge);
    }
    let grid = Grid {
        lo,
        step: l.step,
        n,
    };
    let band = l.shell + 2.0 * l.step;
    let distance = distance_field(body, &grid, band);
    let mut field = distance;
    for z in 0..n[2] {
        for y in 0..n[1] {
            for x in 0..n[0] {
                let at = grid.index([x, y, z]);
                let d = field[at];
                if d >= 0.0 {
                    continue;
                }
                let skin = if l.shell > 0.0 {
                    d.max(-d - l.shell)
                } else {
                    f64::MAX
                };
                let p = grid.point([x, y, z]);
                let inner = d.max(pattern_field(l.pattern, l.cell, l.thickness, p));
                field[at] = skin.min(inner);
            }
        }
    }
    let soup = march(&grid, &field);
    if soup.triangles.is_empty() {
        return Err(Error::Empty);
    }
    Ok(soup)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use shapeit_mesh::shapes::cube;

    fn lattice(pattern: Pattern) -> Lattice {
        Lattice {
            pattern,
            cell: 10.0,
            thickness: 1.2,
            shell: 1.0,
            step: 0.5,
        }
    }

    #[test]
    fn every_pattern_gives_a_closed_mesh_lighter_than_the_body() {
        let cube = cube([0.0; 3], [20.0; 3]);
        for pattern in [
            Pattern::Gyroid,
            Pattern::SchwarzP,
            Pattern::Honeycomb,
            Pattern::Struts,
        ] {
            let out = fill(&cube, &lattice(pattern)).unwrap();
            assert!(out.is_closed_manifold(), "{pattern:?}");
            let v = out.volume();
            assert!(v > 1500.0 && v < 7000.0, "{pattern:?}: {v}");
        }
    }

    #[test]
    fn the_gyroid_fraction_grows_with_the_wall() {
        let cube = cube([0.0; 3], [20.0; 3]);
        let mut l = lattice(Pattern::Gyroid);
        l.shell = 0.0;
        let thin = fill(&cube, &l).unwrap().volume();
        l.thickness = 2.4;
        let thick = fill(&cube, &l).unwrap().volume();
        // A thin gyroid sheet has an area of about 3.09 a² per cell.
        let analytic = 3.09 * 100.0 * 1.2 * 8.0;
        assert!((thin - analytic).abs() < analytic * 0.2, "{thin}");
        assert!(thick > thin * 1.5);
    }

    #[test]
    fn the_shell_alone_fills_a_thin_body() {
        let slab = cube([0.0; 3], [20.0, 20.0, 2.0]);
        let out = fill(&slab, &lattice(Pattern::Gyroid)).unwrap();
        assert!(
            (out.volume() - 800.0).abs() < 800.0 * 0.1,
            "{}",
            out.volume()
        );
    }

    #[test]
    fn bad_input_is_refused() {
        let cube = cube([0.0; 3], [20.0; 3]);
        let mut open = cube.clone();
        open.triangles.pop();
        let l = lattice(Pattern::Gyroid);
        assert_eq!(fill(&open, &l), Err(Error::Open));
        assert_eq!(fill(&Soup::default(), &l), Err(Error::Empty));
        let tiny = Lattice { step: 0.001, ..l };
        assert_eq!(fill(&cube, &tiny), Err(Error::TooLarge));
        let thick = Lattice {
            thickness: 20.0,
            ..l
        };
        assert_eq!(fill(&cube, &thick), Err(Error::Range));
    }
}
