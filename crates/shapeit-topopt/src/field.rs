//! The von Mises stress of every cell, asked for at any point of the part.

/// Stress by cell, x fastest; a negative value marks a cell outside the
/// part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub origin: [f64; 3],
    pub cell: f64,
    pub counts: [usize; 3],
    pub values: Vec<f32>,
}

impl Field {
    /// The stress at `point`, MPa: blended from the cells of the part round
    /// it, `None` where there are none near.
    pub fn at(&self, point: [f64; 3]) -> Option<f64> {
        if self.cell <= 0.0 {
            return None;
        }
        // In cells, from the centre of the first one.
        let place = |i: usize| (point[i] - self.origin[i]) / self.cell - 0.5;
        let p = [place(0), place(1), place(2)];
        // A wider look where the near cells are all outside.
        for reach in [1.0, 2.0] {
            let range = |i: usize| {
                let low = (p[i] - reach).ceil().max(0.0) as usize;
                let high = (p[i] + reach).floor();
                let end = if high < 0.0 {
                    0
                } else {
                    (high as usize + 1).min(self.counts[i])
                };
                low..end
            };
            let (mut sum, mut weights) = (0.0, 0.0);
            for z in range(2) {
                for y in range(1) {
                    for x in range(0) {
                        let index = x + self.counts[0] * (y + self.counts[1] * z);
                        let value = f64::from(*self.values.get(index)?);
                        if value < 0.0 {
                            continue;
                        }
                        let near =
                            |i: usize, c: usize| (1.0 - (p[i] - c as f64).abs() / reach).max(0.0);
                        let w = near(0, x) * near(1, y) * near(2, z);
                        sum += w * value;
                        weights += w;
                    }
                }
            }
            if weights > 1e-9 {
                return Some(sum / weights);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Field;

    #[test]
    fn stress_is_blended_between_cells_of_the_part() {
        let field = Field {
            origin: [0.0; 3],
            cell: 2.0,
            counts: [3, 1, 1],
            values: vec![10.0, 30.0, -1.0],
        };
        assert_eq!(field.at([1.0, 1.0, 1.0]), Some(10.0));
        assert_eq!(field.at([2.0, 1.0, 1.0]), Some(20.0));
        // The cell outside takes no part, and far away there is nothing.
        assert_eq!(field.at([5.0, 1.0, 1.0]), Some(30.0));
        assert_eq!(field.at([50.0, 1.0, 1.0]), None);
    }
}
