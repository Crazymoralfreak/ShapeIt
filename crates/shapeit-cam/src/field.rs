//! The part seen from above: its cross-section at a height as line
//! segments, the distance to it over a grid, and lines of equal distance.

use std::collections::{BTreeMap, VecDeque};

pub(crate) type P2 = [f64; 2];
pub(crate) type Segment = [P2; 2];

/// A triangle mesh of the part, mm, Z up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    pub(crate) fn corners(&self) -> impl Iterator<Item = [[f64; 3]; 3]> + '_ {
        self.triangles.iter().filter_map(|t| {
            let at = |i: u32| self.points.get(i as usize).copied();
            Some([at(t[0])?, at(t[1])?, at(t[2])?])
        })
    }

    /// The lowest and highest corner.
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in &self.points {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        (min, max)
    }

    /// Where the plane at `z` cuts the part.
    pub(crate) fn section(&self, z: f64) -> Vec<Segment> {
        let mut out = Vec::new();
        for t in self.corners() {
            let mut hits = Vec::with_capacity(2);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if (a[2] > z) != (b[2] > z) {
                    let f = (z - a[2]) / (b[2] - a[2]);
                    hits.push([a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])]);
                }
            }
            if let [a, b] = hits[..] {
                out.push([a, b]);
            }
        }
        welded(out, WELD)
    }

    /// The heights of the flat faces that look up, highest first.
    pub(crate) fn floors(&self) -> Vec<f64> {
        let mut out: Vec<f64> = self
            .corners()
            .filter(|t| {
                let flat = (t[0][2] - t[1][2]).abs() < 1e-4 && (t[0][2] - t[2][2]).abs() < 1e-4;
                flat && cross(t[0], t[1], t[2]) > 1e-9
            })
            .map(|t| t[0][2])
            .collect();
        out.sort_by(|a, b| b.total_cmp(a));
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        out
    }
}

/// Faces are meshed one by one: where two meet, their points may be this
/// far apart, mm.
const WELD: f64 = 0.01;

/// The segments with ends that nearly meet made to meet, and those that
/// became points left out. A gap would let "inside" leak along a whole row.
fn welded(segments: Vec<Segment>, tolerance: f64) -> Vec<Segment> {
    let mut ends: Vec<(P2, usize)> = segments
        .iter()
        .flatten()
        .enumerate()
        .map(|(i, p)| (*p, i))
        .collect();
    ends.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let mut to = vec![[0.0, 0.0]; ends.len()];
    let mut kept: Vec<P2> = Vec::new();
    for (p, i) in ends {
        let found = kept
            .iter()
            .rev()
            .take_while(|k| p[0] - k[0] <= tolerance)
            .find(|k| (p[0] - k[0]).hypot(p[1] - k[1]) <= tolerance)
            .copied();
        to[i] = found.unwrap_or_else(|| {
            kept.push(p);
            p
        });
    }
    to.as_chunks::<2>()
        .0
        .iter()
        .copied()
        .filter(|[a, b]| a != b)
        .collect()
}

/// Twice the signed area of the triangle seen from above.
pub(crate) fn cross(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// A grid of points over the stock.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    pub origin: P2,
    pub step: f64,
    pub nx: usize,
    pub ny: usize,
}

impl Grid {
    pub(crate) fn over(min: P2, max: P2, step: f64) -> Grid {
        let count = |a: f64, b: f64| ((b - a) / step).ceil().max(1.0) as usize + 1;
        Grid {
            origin: min,
            step,
            nx: count(min[0], max[0]),
            ny: count(min[1], max[1]),
        }
    }

    pub(crate) fn at(&self, x: usize, y: usize) -> P2 {
        [
            self.origin[0] + x as f64 * self.step,
            self.origin[1] + y as f64 * self.step,
        ]
    }

    /// The nearest node, clamped to the grid.
    pub(crate) fn nearest(&self, p: P2) -> (usize, usize) {
        let index = |v: f64, from: f64, n: usize| {
            (((v - from) / self.step).round().max(0.0) as usize).min(n - 1)
        };
        (
            index(p[0], self.origin[0], self.nx),
            index(p[1], self.origin[1], self.ny),
        )
    }
}

fn distance(p: P2, s: &Segment) -> f64 {
    let d = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 {
        (((p[0] - s[0][0]) * d[0] + (p[1] - s[0][1]) * d[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - s[0][0] - t * d[0]).hypot(p[1] - s[0][1] - t * d[1])
}

/// The signed distance to the section at each node: negative inside the
/// material.
pub(crate) struct Field {
    pub grid: Grid,
    pub values: Vec<f64>,
}

impl Field {
    pub(crate) fn new(grid: Grid, section: &[Segment]) -> Field {
        let mut values = Vec::with_capacity(grid.nx * grid.ny);
        for y in 0..grid.ny {
            // Where this row crosses the outline: an odd count to the left
            // means inside. The row is nudged off the corners.
            let row = grid.origin[1] + y as f64 * grid.step + grid.step * 1e-6;
            let mut crossings: Vec<f64> = section
                .iter()
                .filter(|s| (s[0][1] > row) != (s[1][1] > row))
                .map(|s| {
                    let f = (row - s[0][1]) / (s[1][1] - s[0][1]);
                    s[0][0] + f * (s[1][0] - s[0][0])
                })
                .collect();
            crossings.sort_by(f64::total_cmp);
            for x in 0..grid.nx {
                let p = grid.at(x, y);
                let near = section
                    .iter()
                    .map(|s| distance(p, s))
                    .fold(f64::INFINITY, f64::min)
                    .min(1e9);
                let inside = crossings.partition_point(|c| *c < p[0]) % 2 == 1;
                values.push(if inside { -near } else { near });
            }
        }
        Field { grid, values }
    }

    pub(crate) fn value(&self, x: usize, y: usize) -> f64 {
        self.values[y * self.grid.nx + x]
    }

    pub(crate) fn sample(&self, p: P2) -> f64 {
        let (x, y) = self.grid.nearest(p);
        self.value(x, y)
    }

    /// Which free region each node is in: 0 material, 1 the one that
    /// reaches the edge of the grid, 2 and up the enclosed ones.
    pub(crate) fn regions(&self) -> Vec<u32> {
        let (nx, ny) = (self.grid.nx, self.grid.ny);
        let mut out = vec![0u32; nx * ny];
        let mut queue = VecDeque::new();
        let fill = |out: &mut Vec<u32>, queue: &mut VecDeque<usize>, label: u32| {
            while let Some(i) = queue.pop_front() {
                let (x, y) = (i % nx, i / nx);
                let mut visit = |j: usize| {
                    if out[j] == 0 && self.values[j] > 0.0 {
                        out[j] = label;
                        queue.push_back(j);
                    }
                };
                if x > 0 {
                    visit(i - 1);
                }
                if x + 1 < nx {
                    visit(i + 1);
                }
                if y > 0 {
                    visit(i - nx);
                }
                if y + 1 < ny {
                    visit(i + nx);
                }
            }
        };
        for i in 0..nx * ny {
            let (x, y) = (i % nx, i / nx);
            let edge = x == 0 || y == 0 || x + 1 == nx || y + 1 == ny;
            if edge && self.values[i] > 0.0 {
                out[i] = 1;
                queue.push_back(i);
            }
        }
        fill(&mut out, &mut queue, 1);
        let mut label = 2;
        for i in 0..nx * ny {
            if out[i] == 0 && self.values[i] > 0.0 {
                out[i] = label;
                queue.push_back(i);
                fill(&mut out, &mut queue, label);
                label += 1;
            }
        }
        out
    }

    /// The closed lines where the distance equals `level`.
    pub(crate) fn contours(&self, level: f64) -> Vec<Vec<P2>> {
        let g = self.grid;
        // A crossing lies on a grid edge: (node, 0 to the right or 1 up).
        type Edge = (usize, u8);
        let mut links: BTreeMap<Edge, Vec<Edge>> = BTreeMap::new();
        let mut at: BTreeMap<Edge, P2> = BTreeMap::new();
        for y in 0..g.ny - 1 {
            for x in 0..g.nx - 1 {
                let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
                let v = corners.map(|(i, j)| self.value(i, j) - level);
                let edges: [Edge; 4] = [
                    (y * g.nx + x, 0),
                    (y * g.nx + x + 1, 1),
                    ((y + 1) * g.nx + x, 0),
                    (y * g.nx + x, 1),
                ];
                let mut crossed = Vec::new();
                for (k, edge) in edges.iter().enumerate() {
                    let (a, b) = (k, (k + 1) % 4);
                    if (v[a] >= 0.0) != (v[b] >= 0.0) {
                        let f = v[a] / (v[a] - v[b]);
                        let (p, q) = (
                            g.at(corners[a].0, corners[a].1),
                            g.at(corners[b].0, corners[b].1),
                        );
                        at.insert(*edge, [p[0] + f * (q[0] - p[0]), p[1] + f * (q[1] - p[1])]);
                        crossed.push(k);
                    }
                }
                let mut join = |a: usize, b: usize| {
                    links.entry(edges[a]).or_default().push(edges[b]);
                    links.entry(edges[b]).or_default().push(edges[a]);
                };
                match crossed[..] {
                    [a, b] => join(a, b),
                    [a, b, c, d] => {
                        // A saddle: the middle says which corners connect.
                        let middle = v.iter().sum::<f64>() / 4.0;
                        if (middle >= 0.0) == (v[0] >= 0.0) {
                            join(a, b);
                            join(c, d);
                        } else {
                            join(d, a);
                            join(b, c);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        let starts: Vec<Edge> = links.keys().copied().collect();
        for start in starts {
            if !links.contains_key(&start) {
                continue;
            }
            let mut line = Vec::new();
            let mut now = start;
            while let Some(mut next) = links.remove(&now) {
                line.extend(at.get(&now).copied());
                next.retain(|e| links.contains_key(e));
                let Some(n) = next.first() else { break };
                now = *n;
            }
            if line.len() > 2 {
                out.push(simplified(&line, g.step * 0.05));
            }
        }
        out
    }
}

/// The line without the points that are on it anyway (Douglas-Peucker).
pub(crate) fn simplified(line: &[P2], tolerance: f64) -> Vec<P2> {
    if line.len() < 4 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    let half = line.len() / 2;
    keep[0] = true;
    keep[half] = true;
    keep[line.len() - 1] = true;
    let mut spans = vec![(0, half), (half, line.len() - 1)];
    while let Some((a, b)) = spans.pop() {
        let chord = [line[a], line[b]];
        let far = (a + 1..b)
            .map(|i| (i, distance(line[i], &chord)))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = far
            && d > tolerance
        {
            keep[i] = true;
            spans.push((a, i));
            spans.push((i, b));
        }
    }
    line.iter()
        .zip(&keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}
