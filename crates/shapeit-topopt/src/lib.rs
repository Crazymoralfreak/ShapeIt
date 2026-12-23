//! Strength and topology optimisation (plan phase 17, Д-26). The part is
//! cut into cubic cells; every cell is the same eight-node brick with
//! incompatible modes, so bending is not too stiff. Units: mm, N, MPa.

mod calculix;
mod element;
mod field;
mod grid;
mod solve;
mod surface;

use serde::{Deserialize, Serialize};

pub use calculix::{deck, read_dat};
pub use field::Field;
pub use grid::Grid;
pub use surface::surface;

type V3 = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    /// Young's modulus, MPa.
    pub young: f64,
    pub poisson: f64,
    /// The stress at which it yields, MPa.
    pub strength: f64,
}

impl Material {
    pub const PLA: Material = Material {
        young: 3500.0,
        poisson: 0.36,
        strength: 50.0,
    };
    pub const ALUMINIUM: Material = Material {
        young: 69000.0,
        poisson: 0.33,
        strength: 240.0,
    };
    pub const STEEL: Material = Material {
        young: 210_000.0,
        poisson: 0.3,
        strength: 250.0,
    };
}

impl Default for Material {
    fn default() -> Self {
        Material::PLA
    }
}

/// A box of space: what lies in it is held, loaded or kept.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub min: V3,
    pub max: V3,
}

impl Region {
    pub(crate) fn holds(&self, p: V3, slack: f64) -> bool {
        (0..3).all(|k| p[k] >= self.min[k] - slack && p[k] <= self.max[k] + slack)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Load {
    pub at: Region,
    /// The whole force on the region, N.
    pub force: V3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Study {
    pub material: Material,
    /// The edge of a cell, mm; 0 chooses one from the size of the part.
    pub cell: f64,
    pub fixed: Vec<Region>,
    pub loads: Vec<Load>,
    /// Zones the optimisation leaves alone.
    pub keep: Vec<Region>,
    /// The share of the volume the optimised part keeps.
    pub fraction: f64,
    /// Mirror the result across the middle of this axis (0, 1, 2).
    pub symmetry: Option<usize>,
    /// Keep the result the same along this axis, as for milling or a
    /// drawn profile.
    pub extrude: Option<usize>,
    /// The thinnest member, in cells.
    pub thickness: f64,
    pub iterations: usize,
}

impl Default for Study {
    fn default() -> Self {
        Study {
            material: Material::PLA,
            cell: 0.0,
            fixed: Vec::new(),
            loads: Vec::new(),
            keep: Vec::new(),
            fraction: 0.4,
            symmetry: None,
            extrude: None,
            thickness: 3.0,
            iterations: 40,
        }
    }
}

/// How the part bears its loads.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stress {
    /// The farthest any point moves, mm.
    pub deflection: f64,
    /// The highest von Mises stress, MPa. Sharp inner corners and held
    /// edges raise it as the cells get finer.
    pub stress: f64,
    /// Strength over stress.
    pub safety: f64,
    /// The work of the loads, N·mm; less is stiffer.
    pub compliance: f64,
    pub volume: f64,
    pub cells: usize,
    /// Where the stress is, for colouring the part.
    #[serde(skip)]
    pub field: std::sync::Arc<Field>,
}

/// The optimised shape.
#[derive(Clone, Debug)]
pub struct Optimised {
    /// How much of each cell stays, 0 to 1, in the order of the grid.
    pub density: Vec<f64>,
    pub grid: Grid,
    pub before: Stress,
    pub after: Stress,
    pub iterations: usize,
}

fn check(study: &Study) -> Result<(), String> {
    let m = study.material;
    if !(m.young > 0.0 && m.young.is_finite() && (0.0..0.49).contains(&m.poisson)) {
        return Err("the material needs a positive modulus and a ratio below 0.49".into());
    }
    if study.fixed.is_empty() {
        return Err("nothing holds the part: fix a face".into());
    }
    if !study
        .loads
        .iter()
        .any(|l| l.force.iter().any(|f| f.abs() > 0.0))
    {
        return Err("nothing loads the part: give a force".into());
    }
    if !(0.05..=1.0).contains(&study.fraction) {
        return Err("the share of volume goes from 0.05 to 1".into());
    }
    Ok(())
}

/// The static answer for the whole part.
pub fn analyse(points: &[V3], triangles: &[[u32; 3]], study: &Study) -> Result<Stress, String> {
    check(study)?;
    let grid = Grid::of(points, triangles, study.cell)?;
    let model = solve::Model::new(&grid, study)?;
    let full = vec![1.0; model.elements()];
    model.stress(&full, &mut Vec::new())
}

/// The stiffest shape of the share of volume asked for (SIMP with the
/// optimality criterion).
pub fn optimise(
    points: &[V3],
    triangles: &[[u32; 3]],
    study: &Study,
    step: &mut dyn FnMut(usize) -> bool,
) -> Result<Optimised, String> {
    check(study)?;
    let grid = Grid::of(points, triangles, study.cell)?;
    let model = solve::Model::new(&grid, study)?;
    let n = model.elements();
    let mut guess = Vec::new();
    let before = model.stress(&vec![1.0; n], &mut guess)?;
    let filter = model.filter((study.thickness / 2.0).max(1.2));
    let target = study.fraction * n as f64;
    let kept = model.kept();
    let held = kept.iter().filter(|k| **k).count() as f64;
    if held >= target {
        return Err("the kept zones alone are more than the share asked for".into());
    }
    let mut x = vec![study.fraction; n];
    for (x, k) in x.iter_mut().zip(kept) {
        if *k {
            *x = 1.0;
        }
    }
    let mut physical = model.shaped(&filter, &x, study);
    let mut done = 0;
    let mut u = Vec::new();
    while done < study.iterations.clamp(1, 200) {
        if !step(done) {
            return Err("stopped".into());
        }
        let energy = model.energies(&physical, &mut u)?;
        // The gain of each cell, passed back through the filter.
        let gain: Vec<f64> = physical
            .iter()
            .zip(&energy)
            .map(|(x, e)| solve::PENALTY * x.powf(solve::PENALTY - 1.0) * e)
            .collect();
        let gain = filter.back(&gain);
        let weight = filter.back(&vec![1.0; n]);
        let (mut low, mut high) = (1e-12, 1e12);
        let mut next = x.clone();
        while (high - low) / (high + low) > 1e-4 {
            let middle = f64::sqrt(low * high);
            for i in 0..n {
                next[i] = if kept[i] {
                    1.0
                } else {
                    let b = (gain[i].max(0.0) / (weight[i].max(1e-9) * middle)).sqrt();
                    (x[i] * b).clamp(x[i] - 0.2, x[i] + 0.2).clamp(0.001, 1.0)
                };
            }
            if model.shaped(&filter, &next, study).iter().sum::<f64>() > target {
                low = middle;
            } else {
                high = middle;
            }
        }
        let change = x
            .iter()
            .zip(&next)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        x = next;
        physical = model.shaped(&filter, &x, study);
        done += 1;
        if change < 0.01 {
            break;
        }
    }
    // What is kept in the end is solid or gone.
    let level = model.cut(&physical, target);
    let solid: Vec<f64> = physical
        .iter()
        .zip(kept)
        .map(|(x, k)| if *k || *x >= level { 1.0 } else { 0.0 })
        .collect();
    let joined = model.joined(&solid)?;
    let after = model.stress(&joined, &mut Vec::new())?;
    let density = model.spread(&physical, &joined, level);
    Ok(Optimised {
        density,
        grid,
        before,
        after,
        iterations: done,
    })
}

#[cfg(test)]
mod tests;
