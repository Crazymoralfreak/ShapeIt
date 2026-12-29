//! The stock as a height map, cut by the toolpaths.

use serde::Serialize;

use crate::Job;
use crate::field::{Field, Grid, Mesh, cross};
use crate::paths::{MoveKind, Toolpath};

/// Rapid travel assumed for the time, mm/min.
const RAPID: f64 = 3000.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Simulation {
    /// Material taken off the stock, mm³.
    pub removed: f64,
    /// Material taken out of the part itself, mm³; anything but zero is a
    /// mistake.
    pub gouged: f64,
    /// Rapid moves that would run through material.
    pub collisions: usize,
    pub minutes: f64,
    /// What is left, row by row from the lowest Y: the height of each cell.
    #[serde(skip)]
    pub heights: Vec<f32>,
    #[serde(skip)]
    pub size: [usize; 2],
}

/// The highest point of the part over each node.
fn tops(part: &Mesh, grid: Grid) -> Vec<f64> {
    let mut out = vec![f64::NEG_INFINITY; grid.nx * grid.ny];
    for t in part.corners() {
        let area = cross(t[0], t[1], t[2]);
        if area.abs() < 1e-9 {
            continue;
        }
        let span = |i: usize| {
            let v = [t[0][i], t[1][i], t[2][i]];
            (
                v.iter().copied().fold(f64::INFINITY, f64::min),
                v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            )
        };
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        let (from, to) = (grid.nearest([x0, y0]), grid.nearest([x1, y1]));
        for y in from.1..=to.1 {
            for x in from.0..=to.0 {
                let p = grid.at(x, y);
                let at = [p[0], p[1], 0.0];
                let w = [
                    cross(t[1], t[2], at) / area,
                    cross(t[2], t[0], at) / area,
                    cross(t[0], t[1], at) / area,
                ];
                if w.iter().all(|w| *w >= -1e-9) {
                    let z = w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2];
                    let i = y * grid.nx + x;
                    out[i] = out[i].max(z);
                }
            }
        }
    }
    out
}

pub fn simulate(job: &Job, part: &Mesh, paths: &[Toolpath]) -> Simulation {
    let stock = job.stock(part);
    let (w, h) = (stock.max[0] - stock.min[0], stock.max[1] - stock.min[1]);
    let step = (w.max(h) / 500.0).max(0.1);
    // Nodes in the middle of their cells.
    let grid = Grid {
        origin: [stock.min[0] + step / 2.0, stock.min[1] + step / 2.0],
        step,
        nx: ((w / step).round() as usize).max(1),
        ny: ((h / step).round() as usize).max(1),
    };
    let mut heights = vec![stock.max[2]; grid.nx * grid.ny];
    let mut collisions = 0;
    let mut minutes = 0.0;
    let index = |v: f64, from: f64| ((v - from) / step).ceil() as isize;
    for path in paths {
        let radius = path.tool.diameter / 2.0;
        let mut at: Option<[f64; 3]> = None;
        for m in &path.moves {
            let from = at.unwrap_or(m.to);
            at = Some(m.to);
            let d = [m.to[0] - from[0], m.to[1] - from[1], m.to[2] - from[2]];
            let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            minutes += length
                / match m.kind {
                    MoveKind::Rapid => RAPID,
                    MoveKind::Plunge => path.tool.plunge,
                    MoveKind::Cut => path.tool.feed,
                };
            // Straight down or above the stock: nothing to sample along.
            if m.kind == MoveKind::Rapid && from[2].min(m.to[2]) >= stock.max[2] {
                continue;
            }
            let n = (d[0].hypot(d[1]) / step).ceil().max(1.0) as usize;
            let mut hit = false;
            for k in 0..=n {
                let f = k as f64 / n as f64;
                let p = [from[0] + d[0] * f, from[1] + d[1] * f];
                // A move straight down ends at its lowest.
                let z = if n == 1 && d[0] == 0.0 && d[1] == 0.0 {
                    from[2].min(m.to[2])
                } else {
                    from[2] + d[2] * f
                };
                let x0 = index(p[0] - radius, grid.origin[0]).max(0);
                let x1 = index(p[0] + radius, grid.origin[0]).min(grid.nx as isize);
                let y0 = index(p[1] - radius, grid.origin[1]).max(0);
                let y1 = index(p[1] + radius, grid.origin[1]).min(grid.ny as isize);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let c = grid.at(x as usize, y as usize);
                        if (c[0] - p[0]).hypot(c[1] - p[1]) > radius {
                            continue;
                        }
                        let cell = &mut heights[y as usize * grid.nx + x as usize];
                        if z < *cell - 1e-6 {
                            // A rapid going down into a hole already there
                            // is not a cut.
                            if m.kind == MoveKind::Rapid {
                                hit = true;
                            }
                            *cell = z;
                        }
                    }
                }
            }
            collisions += usize::from(hit);
        }
    }
    let top = tops(part, grid);
    // Cells on a wall may belong to either side of it.
    let inside = Field::new(
        grid,
        &part.section((stock.min[2] + part.bounds().1[2]) / 2.0),
    );
    let mut removed = 0.0;
    let mut gouged = 0.0;
    let area = step * step;
    for (i, left) in heights.iter().enumerate() {
        removed += (stock.max[2] - left.max(stock.min[2])).max(0.0) * area;
        let keep = top[i];
        let deep_inside = inside.values[i] < -1.5 * step;
        if keep.is_finite() && *left < keep - 0.05 && deep_inside {
            gouged += (keep - left.max(stock.min[2])) * area;
        }
    }
    Simulation {
        removed,
        gouged,
        collisions,
        minutes,
        heights: heights.iter().map(|h| *h as f32).collect(),
        size: [grid.nx, grid.ny],
    }
}
