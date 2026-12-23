//! Cells and their shared corners as equations, solved by conjugate
//! gradients without storing the matrix.

use crate::element::{CORNERS, Element};
use crate::grid::Grid;
use crate::{Stress, Study};

pub(crate) const PENALTY: f64 = 3.0;
/// An empty cell keeps this share of stiffness, so the equations stay
/// solvable.
const VOID: f64 = 1e-6;

pub(crate) struct Model {
    element: Element,
    /// The grid index of each element.
    cells: Vec<usize>,
    /// The nodes of each element.
    nodes: Vec<[u32; 8]>,
    pub(crate) points: Vec<[f64; 3]>,
    fixed: Vec<bool>,
    force: Vec<f64>,
    keep: Vec<bool>,
    place: Vec<[usize; 3]>,
    counts: [usize; 3],
    cell: f64,
    origin: [f64; 3],
    strength: f64,
}

/// Weights of the neighbours of each element.
pub(crate) struct Filter(Vec<Vec<(u32, f64)>>);

impl Filter {
    fn forward(&self, x: &[f64]) -> Vec<f64> {
        self.0
            .iter()
            .map(|row| row.iter().map(|(i, w)| x[*i as usize] * w).sum())
            .collect()
    }

    pub(crate) fn back(&self, y: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; y.len()];
        for (row, y) in self.0.iter().zip(y) {
            for (i, w) in row {
                out[*i as usize] += w * y;
            }
        }
        out
    }
}

impl Model {
    pub(crate) fn new(grid: &Grid, study: &Study) -> Result<Model, String> {
        let [nx, ny, nz] = grid.counts;
        let node_at = |p: [usize; 3]| p[0] + (nx + 1) * (p[1] + (ny + 1) * p[2]);
        let mut number = vec![u32::MAX; (nx + 1) * (ny + 1) * (nz + 1)];
        let mut points = Vec::new();
        let mut cells = Vec::new();
        let mut nodes = Vec::new();
        for (index, inside) in grid.inside.iter().enumerate() {
            if !inside {
                continue;
            }
            let at = grid.place(index);
            let corners = CORNERS.map(|c| {
                let p = [at[0] + c[0], at[1] + c[1], at[2] + c[2]];
                let slot = &mut number[node_at(p)];
                if *slot == u32::MAX {
                    *slot = points.len() as u32;
                    points.push([0, 1, 2].map(|k| grid.origin[k] + p[k] as f64 * grid.cell));
                }
                *slot
            });
            cells.push(index);
            nodes.push(corners);
        }
        let slack = grid.cell * 0.51;
        let fixed: Vec<bool> = points
            .iter()
            .map(|p| study.fixed.iter().any(|r| r.holds(*p, slack)))
            .collect();
        if !fixed.iter().any(|f| *f) {
            return Err("no cell touches the fixed region".into());
        }
        let mut force = vec![0.0; points.len() * 3];
        let mut loaded = vec![false; points.len()];
        for load in &study.loads {
            let on: Vec<usize> = (0..points.len())
                .filter(|i| load.at.holds(points[*i], slack))
                .collect();
            if on.is_empty() {
                return Err("no cell touches a loaded region".into());
            }
            for i in &on {
                loaded[*i] = true;
                for k in 0..3 {
                    force[i * 3 + k] += load.force[k] / on.len() as f64;
                }
            }
        }
        // Every piece with a load must be held.
        let mut reached: Vec<bool> = fixed.clone();
        loop {
            let mut grew = false;
            for corners in &nodes {
                if corners.iter().any(|n| reached[*n as usize]) {
                    for n in corners {
                        grew |= !std::mem::replace(&mut reached[*n as usize], true);
                    }
                }
            }
            if !grew {
                break;
            }
        }
        if reached.iter().any(|r| !r) {
            return Err("a piece of the part is not held by anything".into());
        }
        let keep = cells
            .iter()
            .zip(&nodes)
            .map(|(cell, corners)| {
                let centre = grid.centre(*cell);
                study.keep.iter().any(|r| r.holds(centre, slack))
                    || corners.iter().any(|n| loaded[*n as usize])
            })
            .collect();
        Ok(Model {
            element: Element::new(study.material, grid.cell),
            place: cells.iter().map(|c| grid.place(*c)).collect(),
            cells,
            nodes,
            points,
            fixed,
            force,
            keep,
            counts: grid.counts,
            cell: grid.cell,
            origin: grid.origin,
            strength: study.material.strength,
        })
    }

    /// Nodes, elements, held nodes and nodal forces, for another solver.
    #[allow(clippy::type_complexity)]
    pub(crate) fn parts(&self) -> (&[[f64; 3]], &[[u32; 8]], &[bool], &[f64]) {
        (&self.points, &self.nodes, &self.fixed, &self.force)
    }

    pub(crate) fn elements(&self) -> usize {
        self.cells.len()
    }

    pub(crate) fn kept(&self) -> &[bool] {
        &self.keep
    }

    fn local(&self, e: usize, u: &[f64]) -> [f64; 24] {
        std::array::from_fn(|i| u[self.nodes[e][i / 3] as usize * 3 + i % 3])
    }

    fn times(&self, stiffness: &[f64], u: &[f64], out: &mut [f64]) {
        out.fill(0.0);
        for (e, corners) in self.nodes.iter().enumerate() {
            let v = self.local(e, u);
            for i in 0..24 {
                let row = &self.element.stiffness[i * 24..i * 24 + 24];
                let sum: f64 = row.iter().zip(&v).map(|(k, v)| k * v).sum();
                out[corners[i / 3] as usize * 3 + i % 3] += sum * stiffness[e];
            }
        }
        self.hold(out);
    }

    fn hold(&self, v: &mut [f64]) {
        for (i, fixed) in self.fixed.iter().enumerate() {
            if *fixed {
                v[i * 3..i * 3 + 3].fill(0.0);
            }
        }
    }

    /// Displacements under the loads for the stiffness of each element;
    /// `u` is the starting guess and the answer.
    fn solve(&self, stiffness: &[f64], u: &mut Vec<f64>) -> Result<(), String> {
        let n = self.force.len();
        u.resize(n, 0.0);
        self.hold(u);
        let mut diagonal = vec![0.0; n];
        for (e, corners) in self.nodes.iter().enumerate() {
            for i in 0..24 {
                diagonal[corners[i / 3] as usize * 3 + i % 3] +=
                    self.element.stiffness[i * 25] * stiffness[e];
            }
        }
        let mut force = self.force.clone();
        self.hold(&mut force);
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let goal = dot(&force, &force).sqrt() * 1e-6;
        if goal <= 0.0 {
            return Err("the loads are only on held faces".into());
        }
        let mut q = vec![0.0; n];
        self.times(stiffness, u, &mut q);
        let mut r: Vec<f64> = force.iter().zip(&q).map(|(f, q)| f - q).collect();
        let precondition = |r: &[f64]| -> Vec<f64> {
            r.iter()
                .zip(&diagonal)
                .map(|(r, d)| if *d > 0.0 { r / d } else { 0.0 })
                .collect()
        };
        let mut z = precondition(&r);
        let mut p = z.clone();
        let mut rz = dot(&r, &z);
        for _ in 0..20_000 {
            if dot(&r, &r).sqrt() <= goal {
                return Ok(());
            }
            self.times(stiffness, &p, &mut q);
            let along = dot(&p, &q);
            if !(along.is_finite() && along > 0.0) {
                break;
            }
            let a = rz / along;
            for i in 0..n {
                u[i] += a * p[i];
                r[i] -= a * q[i];
            }
            z = precondition(&r);
            let next = dot(&r, &z);
            for i in 0..n {
                p[i] = z[i] + next / rz * p[i];
            }
            rz = next;
        }
        Err("the equations did not converge: check that the part is held".into())
    }

    fn stiffness_of(density: &[f64]) -> Vec<f64> {
        density
            .iter()
            .map(|x| VOID + x.powf(PENALTY) * (1.0 - VOID))
            .collect()
    }

    /// Twice the strain energy of each element as if it were full.
    pub(crate) fn energies(&self, density: &[f64], u: &mut Vec<f64>) -> Result<Vec<f64>, String> {
        self.solve(&Self::stiffness_of(density), u)?;
        Ok((0..self.elements())
            .map(|e| {
                let v = self.local(e, u);
                (0..24)
                    .map(|i| {
                        let row = &self.element.stiffness[i * 24..i * 24 + 24];
                        v[i] * row.iter().zip(&v).map(|(k, v)| k * v).sum::<f64>()
                    })
                    .sum()
            })
            .collect())
    }

    /// The answer for a shape of full and empty cells.
    pub(crate) fn stress(&self, density: &[f64], u: &mut Vec<f64>) -> Result<Stress, String> {
        self.solve(&Self::stiffness_of(density), u)?;
        let solid = |e: usize| density[e] > 0.5;
        let mut used = vec![false; self.points.len()];
        let mut stress: f64 = 0.0;
        let mut values = vec![-1.0_f32; self.counts.iter().product()];
        for e in (0..self.elements()).filter(|e| solid(*e)) {
            let here = self.element.von_mises(&self.local(e, u));
            stress = stress.max(here);
            if let Some(v) = values.get_mut(self.cells[e]) {
                *v = here as f32;
            }
            for n in self.nodes[e] {
                used[n as usize] = true;
            }
        }
        let deflection = (0..self.points.len())
            .filter(|i| used[*i])
            .map(|i| u[i * 3].hypot(u[i * 3 + 1]).hypot(u[i * 3 + 2]))
            .fold(0.0, f64::max);
        let cells = (0..self.elements()).filter(|e| solid(*e)).count();
        Ok(Stress {
            deflection,
            stress,
            safety: if stress > 0.0 {
                self.strength / stress
            } else {
                f64::INFINITY
            },
            compliance: self.force.iter().zip(u.iter()).map(|(f, u)| f * u).sum(),
            volume: cells as f64 * self.cell.powi(3),
            cells,
            field: std::sync::Arc::new(crate::Field {
                origin: self.origin,
                cell: self.cell,
                counts: self.counts,
                values,
            }),
        })
    }

    /// Weights falling to nothing `radius` cells away.
    pub(crate) fn filter(&self, radius: f64) -> Filter {
        let mut at = vec![u32::MAX; self.counts.iter().product()];
        for (e, cell) in self.cells.iter().enumerate() {
            at[*cell] = e as u32;
        }
        let reach = radius.min(6.0).ceil() as isize;
        Filter(
            self.place
                .iter()
                .map(|p| {
                    let mut row = Vec::new();
                    for dz in -reach..=reach {
                        for dy in -reach..=reach {
                            for dx in -reach..=reach {
                                let w = radius - ((dx * dx + dy * dy + dz * dz) as f64).sqrt();
                                let q = [
                                    p[0].checked_add_signed(dx),
                                    p[1].checked_add_signed(dy),
                                    p[2].checked_add_signed(dz),
                                ];
                                let [Some(x), Some(y), Some(z)] = q else {
                                    continue;
                                };
                                let inside =
                                    x < self.counts[0] && y < self.counts[1] && z < self.counts[2];
                                if w <= 0.0 || !inside {
                                    continue;
                                }
                                let e = at[x + self.counts[0] * (y + self.counts[1] * z)];
                                if e != u32::MAX {
                                    row.push((e, w));
                                }
                            }
                        }
                    }
                    let total: f64 = row.iter().map(|r| r.1).sum();
                    row.iter_mut().for_each(|r| r.1 /= total);
                    row
                })
                .collect(),
        )
    }

    /// The densities the shape is built from: filtered, then made the same
    /// across the symmetry and along the drawing direction.
    pub(crate) fn shaped(&self, filter: &Filter, x: &[f64], study: &Study) -> Vec<f64> {
        let mut out = filter.forward(x);
        let [nx, ny, nz] = self.counts;
        let mut average = |key: &dyn Fn([usize; 3]) -> usize| {
            let mut sum = vec![(0.0, 0.0); nx * ny * nz];
            for (p, v) in self.place.iter().zip(&out) {
                let s = &mut sum[key(*p)];
                *s = (s.0 + v, s.1 + 1.0);
            }
            for (p, v) in self.place.iter().zip(&mut out) {
                let s = sum[key(*p)];
                *v = s.0 / s.1;
            }
        };
        let index = |p: [usize; 3]| p[0] + nx * (p[1] + ny * p[2]);
        if let Some(axis) = study.symmetry.filter(|a| *a < 3) {
            let last = self.counts[axis] - 1;
            average(&|mut p| {
                p[axis] = p[axis].min(last - p[axis]);
                index(p)
            });
        }
        if let Some(axis) = study.extrude.filter(|a| *a < 3) {
            average(&|mut p| {
                p[axis] = 0;
                index(p)
            });
        }
        for (v, keep) in out.iter_mut().zip(&self.keep) {
            if *keep {
                *v = 1.0;
            }
        }
        out
    }

    /// The density above which `target` cells remain.
    pub(crate) fn cut(&self, density: &[f64], target: f64) -> f64 {
        let mut sorted = density.to_vec();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let last = (target.round() as usize).clamp(1, sorted.len()) - 1;
        sorted[last].clamp(0.05, 0.95)
    }

    /// `solid` without the cells that hang loose from the held ones.
    pub(crate) fn joined(&self, solid: &[f64]) -> Result<Vec<f64>, String> {
        let mut reached = self.fixed.clone();
        let mut out = vec![0.0; solid.len()];
        loop {
            let mut grew = false;
            for (e, corners) in self.nodes.iter().enumerate() {
                if out[e] > 0.5 || solid[e] < 0.5 {
                    continue;
                }
                // Cells hold together by faces: four shared corners.
                if corners.iter().filter(|n| reached[**n as usize]).count() >= 4 {
                    out[e] = 1.0;
                    grew = true;
                    for n in corners {
                        reached[*n as usize] = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
        let loaded = self.force.iter().enumerate();
        if loaded
            .into_iter()
            .any(|(i, f)| *f != 0.0 && !reached[i / 3])
        {
            return Err("the optimised shape loses a load: keep more volume".into());
        }
        Ok(out)
    }

    /// Densities by grid cell for the surface: above one half exactly
    /// where the cell stays.
    pub(crate) fn spread(&self, density: &[f64], solid: &[f64], level: f64) -> Vec<f64> {
        let mut out = vec![0.0; self.counts.iter().product()];
        for (e, cell) in self.cells.iter().enumerate() {
            out[*cell] = if solid[e] > 0.5 {
                (0.5 + (density[e] - level).max(0.0) / (1.0 - level) * 0.5).max(0.55)
            } else {
                (density[e] / level * 0.5).min(0.45)
            };
        }
        out
    }
}
