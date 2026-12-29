//! The cubic brick: stiffness with the nine incompatible modes condensed
//! out, and the strains at its corners.

use crate::Material;

/// Corners in the order of the grid and of CalculiX C3D8.
pub(crate) const CORNERS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [1, 1, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [1, 1, 1],
    [0, 1, 1],
];

type Rows = Vec<[f64; 6]>;

fn law(m: Material) -> [[f64; 6]; 6] {
    let l = m.young * m.poisson / ((1.0 + m.poisson) * (1.0 - 2.0 * m.poisson));
    let g = m.young / (2.0 * (1.0 + m.poisson));
    let mut d = [[0.0; 6]; 6];
    for i in 0..3 {
        d[i][..3].fill(l);
        d[i][i] += 2.0 * g;
        d[i + 3][i + 3] = g;
    }
    d
}

/// The strain (xx, yy, zz, xy, yz, zx) a unit of one degree of freedom
/// makes, from the gradient `g` of its shape function, along axis `k`.
fn column(g: [f64; 3], k: usize) -> [f64; 6] {
    let mut c = [0.0; 6];
    c[k] = g[k];
    let shear = [[0, 1], [1, 2], [2, 0]];
    for (row, [a, b]) in shear.iter().enumerate() {
        if k == *a {
            c[3 + row] = g[*b];
        } else if k == *b {
            c[3 + row] = g[*a];
        }
    }
    c
}

/// Columns of the 24 corner freedoms and of the 9 inner modes at the point
/// `at` of the cube from -1 to 1.
fn columns(at: [f64; 3], h: f64) -> (Rows, Rows) {
    let scale = 2.0 / h;
    let mut outer = Vec::with_capacity(24);
    for corner in CORNERS {
        let s = corner.map(|c| if c == 0 { -1.0 } else { 1.0 });
        let f = [0, 1, 2].map(|k| 1.0 + s[k] * at[k]);
        let g = [
            s[0] * f[1] * f[2] / 8.0 * scale,
            f[0] * s[1] * f[2] / 8.0 * scale,
            f[0] * f[1] * s[2] / 8.0 * scale,
        ];
        outer.extend((0..3).map(|k| column(g, k)));
    }
    let mut inner = Vec::with_capacity(9);
    for (axis, a) in at.iter().enumerate() {
        let mut g = [0.0; 3];
        g[axis] = -2.0 * a * scale;
        inner.extend((0..3).map(|k| column(g, k)));
    }
    (outer, inner)
}

fn product(d: &[[f64; 6]; 6], v: &[f64; 6]) -> [f64; 6] {
    std::array::from_fn(|i| (0..6).map(|j| d[i][j] * v[j]).sum())
}

fn dot(a: &[f64; 6], b: &[f64; 6]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(crate) struct Element {
    /// 24 by 24.
    pub(crate) stiffness: Vec<f64>,
    /// The inner modes a displacement causes: 9 by 24.
    modes: Vec<f64>,
    d: [[f64; 6]; 6],
    h: f64,
}

impl Element {
    pub(crate) fn new(material: Material, h: f64) -> Element {
        let d = law(material);
        let mut kuu = vec![0.0; 24 * 24];
        let mut kau = vec![0.0; 9 * 24];
        let mut kaa = vec![0.0; 9 * 9];
        let g = 1.0 / 3.0_f64.sqrt();
        let weight = h * h * h / 8.0;
        for corner in CORNERS {
            let at = corner.map(|c| if c == 0 { -g } else { g });
            let (outer, inner) = columns(at, h);
            let du: Rows = outer.iter().map(|c| product(&d, c)).collect();
            let da: Rows = inner.iter().map(|c| product(&d, c)).collect();
            for i in 0..24 {
                for j in 0..24 {
                    kuu[i * 24 + j] += dot(&outer[i], &du[j]) * weight;
                }
            }
            for i in 0..9 {
                for j in 0..24 {
                    kau[i * 24 + j] += dot(&inner[i], &du[j]) * weight;
                }
                for j in 0..9 {
                    kaa[i * 9 + j] += dot(&inner[i], &da[j]) * weight;
                }
            }
        }
        // Solve kaa * modes = -kau by elimination; kaa is positive.
        let mut modes: Vec<f64> = kau.iter().map(|v| -v).collect();
        for p in 0..9 {
            let pivot = kaa[p * 9 + p];
            for r in 0..9 {
                if r == p {
                    continue;
                }
                let k = kaa[r * 9 + p] / pivot;
                for c in 0..9 {
                    kaa[r * 9 + c] -= k * kaa[p * 9 + c];
                }
                for c in 0..24 {
                    modes[r * 24 + c] -= k * modes[p * 24 + c];
                }
            }
        }
        for p in 0..9 {
            let pivot = kaa[p * 9 + p];
            for c in 0..24 {
                modes[p * 24 + c] /= pivot;
            }
        }
        let mut stiffness = kuu;
        for i in 0..24 {
            for j in 0..24 {
                stiffness[i * 24 + j] += (0..9)
                    .map(|a| kau[a * 24 + i] * modes[a * 24 + j])
                    .sum::<f64>();
            }
        }
        Element {
            stiffness,
            modes,
            d,
            h,
        }
    }

    /// The highest von Mises stress at the corners, for the displacements
    /// `u` of a full cell.
    pub(crate) fn von_mises(&self, u: &[f64; 24]) -> f64 {
        let alpha: [f64; 9] =
            std::array::from_fn(|a| (0..24).map(|j| self.modes[a * 24 + j] * u[j]).sum());
        let mut worst: f64 = 0.0;
        for corner in CORNERS {
            let at = corner.map(|c| if c == 0 { -1.0 } else { 1.0 });
            let (outer, inner) = columns(at, self.h);
            let mut strain = [0.0; 6];
            for (column, v) in outer.iter().zip(u).chain(inner.iter().zip(&alpha)) {
                for i in 0..6 {
                    strain[i] += column[i] * v;
                }
            }
            let s = product(&self.d, &strain);
            let normal = (s[0] - s[1]).powi(2) + (s[1] - s[2]).powi(2) + (s[2] - s[0]).powi(2);
            let shear = s[3] * s[3] + s[4] * s[4] + s[5] * s[5];
            worst = worst.max((normal / 2.0 + 3.0 * shear).sqrt());
        }
        worst
    }
}
