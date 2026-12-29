//! The solver of sketches (plan phase 3): finds values of the variables
//! that make every equation zero.
//!
//! - Equations that share no variable are solved apart (connected parts),
//!   so one part's conflict never moves another.
//! - Each part is solved by Levenberg-Marquardt with Marquardt's scaling;
//!   a part with freedom left moves as little as it must, which is what
//!   dragging an underdefined sketch wants.
//! - At the solution the rank of the Jacobian says how many degrees of
//!   freedom remain and which variables can still move.
//! - A part that cannot be solved names the equations in conflict: those
//!   without which it solves.
//!
//! Soft equations (`weight < 1`) only pull: dragging uses them; they never
//! count as conflicts and never fix a variable.

use nalgebra::{DMatrix, DVector};

/// One equation: zero when it holds.
pub trait Equation: Send + Sync {
    /// The variables it reads.
    fn vars(&self) -> &[usize];
    /// Its value at `x`.
    fn eval(&self, x: &[f64]) -> f64;
    /// Its derivatives by [`Equation::vars`], in that order; `false` leaves
    /// them to the solver, which differentiates numerically.
    fn grad(&self, _x: &[f64], _out: &mut [f64]) -> bool {
        false
    }
    /// 1 for an equation that must hold; less for one that only pulls.
    fn weight(&self) -> f64 {
        1.0
    }
}

/// How close to zero counts as holding, in model units (millimetres).
pub const TOLERANCE: f64 = 1e-7;

/// The result of [`solve`].
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    /// The variables, solved where they could be.
    pub x: Vec<f64>,
    /// The value of every equation at `x`.
    pub residuals: Vec<f64>,
    /// Whether every hard equation holds.
    pub solved: bool,
    /// Per variable: whether it can still move without breaking an equation.
    pub free: Vec<bool>,
    /// Degrees of freedom left.
    pub dof: usize,
    /// Equations in conflict, by index; empty when solved.
    pub conflicting: Vec<usize>,
    /// Hard equations that say again what others say.
    pub redundant: usize,
}

/// Limits of one solve.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub iterations: usize,
    /// Parts larger than this are not searched for the equations in
    /// conflict (each try is a solve); their unmet equations are named.
    pub conflict_search: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            iterations: 60,
            conflict_search: 64,
        }
    }
}

/// Solves `equations` starting from `x`.
pub fn solve(x: &[f64], equations: &[&dyn Equation], options: Options) -> Solution {
    let mut x = x.to_vec();
    let n = x.len();
    let mut free = vec![true; n];
    let mut dof = 0;
    let mut conflicting = Vec::new();
    let mut redundant = 0;
    for part in parts(n, equations) {
        let mut result = solve_part(&mut x, equations, &part, options.iterations);
        let hard = Part {
            equations: part
                .equations
                .iter()
                .copied()
                .filter(|&i| equations[i].weight() >= 1.0)
                .collect(),
            vars: part.vars.clone(),
        };
        if hard.equations.len() < part.equations.len() {
            // Pulls bend the hard equations a little: settle them alone,
            // from where the pull left the variables.
            result = solve_part(&mut x, equations, &hard, options.iterations);
        }
        let analysis = analyse(&x, equations, &part);
        for (k, &v) in part.vars.iter().enumerate() {
            free[v] = analysis.free[k];
        }
        dof += analysis.dof;
        redundant += analysis.redundant;
        if !result {
            conflicting.extend(conflicts(&x, equations, &part, options));
        }
    }
    // Variables no equation reads are free; they count in the freedom.
    let mut read = vec![false; n];
    for e in equations {
        for &v in e.vars() {
            if let Some(r) = read.get_mut(v) {
                *r = true;
            }
        }
    }
    dof += read.iter().filter(|r| !**r).count();
    let residuals: Vec<f64> = equations.iter().map(|e| e.eval(&x)).collect();
    let solved = conflicting.is_empty()
        && equations
            .iter()
            .zip(&residuals)
            .all(|(e, r)| e.weight() < 1.0 || r.abs() <= TOLERANCE);
    conflicting.sort_unstable();
    Solution {
        x,
        residuals,
        solved,
        free,
        dof,
        conflicting,
        redundant,
    }
}

/// Equations and variables that depend on each other.
#[derive(Clone, Debug, Default)]
struct Part {
    equations: Vec<usize>,
    vars: Vec<usize>,
}

fn parts(n: usize, equations: &[&dyn Equation]) -> Vec<Part> {
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut v: usize) -> usize {
        while parent[v] != v {
            parent[v] = parent[parent[v]];
            v = parent[v];
        }
        v
    }
    for e in equations {
        let vars: Vec<usize> = e.vars().iter().copied().filter(|&v| v < n).collect();
        for pair in vars.windows(2) {
            let (a, b) = (root(&mut parent, pair[0]), root(&mut parent, pair[1]));
            if a != b {
                parent[a] = b;
            }
        }
    }
    let mut by_root: std::collections::BTreeMap<usize, Part> = Default::default();
    for (i, e) in equations.iter().enumerate() {
        if let Some(&v) = e.vars().iter().find(|&&v| v < n) {
            let r = root(&mut parent, v);
            by_root.entry(r).or_default().equations.push(i);
        }
    }
    let mut seen = vec![false; n];
    for part in by_root.values_mut() {
        for &i in &part.equations {
            for &v in equations[i].vars() {
                if v < n && !seen[v] {
                    seen[v] = true;
                    part.vars.push(v);
                }
            }
        }
        part.vars.sort_unstable();
    }
    by_root.into_values().collect()
}

/// The weighted residuals and Jacobian of a part at `x`.
fn linearise(
    x: &mut [f64],
    equations: &[&dyn Equation],
    part: &Part,
    index: &dyn Fn(usize) -> usize,
) -> (DVector<f64>, DMatrix<f64>) {
    let m = part.equations.len();
    let n = part.vars.len();
    let mut r = DVector::zeros(m);
    let mut j = DMatrix::zeros(m, n);
    let mut grad = Vec::new();
    for (row, &i) in part.equations.iter().enumerate() {
        let e = equations[i];
        let w = e.weight().sqrt();
        r[row] = w * e.eval(x);
        let vars = e.vars();
        grad.clear();
        grad.resize(vars.len(), 0.0);
        if !e.grad(x, &mut grad) {
            for (k, &v) in vars.iter().enumerate() {
                let keep = x[v];
                let h = 1e-7 * keep.abs().max(1.0);
                x[v] = keep + h;
                let up = e.eval(x);
                x[v] = keep - h;
                let down = e.eval(x);
                x[v] = keep;
                grad[k] = (up - down) / (2.0 * h);
            }
        }
        for (k, &v) in vars.iter().enumerate() {
            j[(row, index(v))] += w * grad[k];
        }
    }
    (r, j)
}

fn local_index(part: &Part) -> impl Fn(usize) -> usize + '_ {
    move |v| part.vars.binary_search(&v).unwrap_or(0)
}

/// Solves one part in place; `true` if every hard equation holds.
///
/// Gauss-Newton with the minimum-norm step (the pseudo-inverse of the
/// Jacobian, by SVD) and a backtracking line search: where freedom is left
/// the variables move as little as they must.
fn solve_part(x: &mut [f64], equations: &[&dyn Equation], part: &Part, iterations: usize) -> bool {
    let index = local_index(part);
    let holds = |x: &[f64]| {
        part.equations.iter().all(|&i| {
            let e = equations[i];
            e.weight() < 1.0 || e.eval(x).abs() <= TOLERANCE
        })
    };
    let cost_at = |x: &[f64]| -> f64 {
        part.equations
            .iter()
            .map(|&i| {
                let e = equations[i];
                e.weight() * e.eval(x).powi(2)
            })
            .sum()
    };
    // Well inside the tolerance, so a solved sketch is exact to print.
    let target = (TOLERANCE * 1e-4).powi(2);
    for _ in 0..iterations {
        let (r, j) = linearise(x, equations, part, &index);
        let cost = r.norm_squared();
        if cost <= target {
            break;
        }
        let svd = j.svd(true, true);
        let largest = svd.singular_values.iter().copied().fold(0.0, f64::max);
        let Ok(delta) = svd.solve(&(-&r), 1e-12 * largest.max(1e-300)) else {
            break;
        };
        let mut alpha = 1.0;
        let mut moved = false;
        for _ in 0..30 {
            let mut trial = x.to_vec();
            for (k, &v) in part.vars.iter().enumerate() {
                trial[v] += alpha * delta[k];
            }
            let trial_cost = cost_at(&trial);
            if trial_cost.is_finite() && trial_cost < cost {
                x.copy_from_slice(&trial);
                moved = true;
                break;
            }
            alpha *= 0.5;
        }
        if !moved {
            break;
        }
    }
    holds(x)
}

struct Analysis {
    free: Vec<bool>,
    dof: usize,
    redundant: usize,
}

/// Rank of the hard equations' Jacobian: what is still free.
fn analyse(x: &[f64], equations: &[&dyn Equation], part: &Part) -> Analysis {
    let n = part.vars.len();
    let hard = Part {
        equations: part
            .equations
            .iter()
            .copied()
            .filter(|&i| equations[i].weight() >= 1.0)
            .collect(),
        vars: part.vars.clone(),
    };
    let mut x = x.to_vec();
    let (_, j) = linearise(&mut x, equations, &hard, &local_index(&hard));
    let m = j.nrows();
    // Square it with zero rows so the SVD gives every right singular vector.
    let mut square = DMatrix::zeros(m.max(n), n);
    square.view_mut((0, 0), (m, n)).copy_from(&j);
    let svd = square.svd(false, true);
    let largest = svd.singular_values.iter().copied().fold(0.0, f64::max);
    let cut = 1e-9 * largest.max(1.0);
    let rank = svd.singular_values.iter().filter(|s| **s > cut).count();
    let mut free = vec![false; n];
    if let Some(v_t) = &svd.v_t {
        for (k, s) in svd.singular_values.iter().enumerate() {
            if *s <= cut {
                for (c, f) in free.iter_mut().enumerate() {
                    if v_t[(k, c)].abs() > 1e-6 {
                        *f = true;
                    }
                }
            }
        }
    }
    Analysis {
        free,
        dof: n - rank,
        redundant: m.saturating_sub(rank),
    }
}

/// The hard equations of an unsolvable part without which it solves.
fn conflicts(x: &[f64], equations: &[&dyn Equation], part: &Part, options: Options) -> Vec<usize> {
    let hard: Vec<usize> = part
        .equations
        .iter()
        .copied()
        .filter(|&i| equations[i].weight() >= 1.0)
        .collect();
    let unmet = || -> Vec<usize> {
        hard.iter()
            .copied()
            .filter(|&i| equations[i].eval(x).abs() > TOLERANCE)
            .collect()
    };
    if hard.len() > options.conflict_search {
        return unmet();
    }
    let mut found = Vec::new();
    for &skip in &hard {
        let rest = Part {
            equations: part
                .equations
                .iter()
                .copied()
                .filter(|&i| i != skip)
                .collect(),
            vars: part.vars.clone(),
        };
        let mut trial = x.to_vec();
        if solve_part(&mut trial, equations, &rest, options.iterations) {
            found.push(skip);
        }
    }
    if found.is_empty() { unmet() } else { found }
}

#[cfg(test)]
mod tests;
