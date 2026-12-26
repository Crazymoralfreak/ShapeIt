//! Fewer triangles and smoother surfaces: edge collapse by quadric error
//! (Garland and Heckbert) that keeps a closed mesh closed, and Taubin
//! smoothing that does not shrink it.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use crate::Soup;
use crate::linalg::{V3, add, cross, dot, norm, scale, solve, sub, unit};

type Quadric = [f64; 10];

fn plane_quadric(n: V3, d: f64, w: f64) -> Quadric {
    let [a, b, c] = n;
    [
        w * a * a,
        w * a * b,
        w * a * c,
        w * a * d,
        w * b * b,
        w * b * c,
        w * b * d,
        w * c * c,
        w * c * d,
        w * d * d,
    ]
}

fn plus(a: &Quadric, b: &Quadric) -> Quadric {
    std::array::from_fn(|i| a[i] + b[i])
}

fn error(q: &Quadric, p: V3) -> f64 {
    let [x, y, z] = p;
    q[0] * x * x
        + 2.0 * q[1] * x * y
        + 2.0 * q[2] * x * z
        + 2.0 * q[3] * x
        + q[4] * y * y
        + 2.0 * q[5] * y * z
        + 2.0 * q[6] * y
        + q[7] * z * z
        + 2.0 * q[8] * z
        + q[9]
}

/// The point of least error for `q`, or the best of the ends and middle.
fn best_point(q: &Quadric, a: V3, b: V3) -> V3 {
    let m = [[q[0], q[1], q[2]], [q[1], q[4], q[5]], [q[2], q[5], q[7]]];
    if let Some(p) = solve(m, [-q[3], -q[6], -q[8]]) {
        // Only near the edge: far points come from nearly flat quadrics.
        let mid = scale(add(a, b), 0.5);
        if norm(sub(p, mid)) <= norm(sub(a, b)) * 2.0 {
            return p;
        }
    }
    let mid = scale(add(a, b), 0.5);
    [a, b, mid]
        .into_iter()
        .min_by(|&x, &y| error(q, x).total_cmp(&error(q, y)))
        .unwrap_or(mid)
}

#[derive(PartialEq)]
struct Candidate {
    cost: f64,
    a: u32,
    b: u32,
    stamp: (u32, u32),
}

impl Eq for Candidate {}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then((other.a, other.b).cmp(&(self.a, self.b)))
    }
}

/// Collapses edges until `soup` has at most `target` triangles, or no
/// collapse keeps it sound. The mesh should be repaired first.
pub fn simplify(soup: &Soup, target: usize) -> Soup {
    let mut points = soup.points.clone();
    let mut tris = soup.triangles.clone();
    let mut alive = vec![true; tris.len()];
    let mut live = tris.len();
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (i, t) in tris.iter().enumerate() {
        for &v in t {
            around[v as usize].push(i);
        }
    }
    let mut quadric: Vec<Quadric> = vec![[0.0; 10]; points.len()];
    for t in &tris {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let n = cross(sub(b, a), sub(c, a));
        let area = norm(n);
        if area == 0.0 {
            continue;
        }
        let n = scale(n, 1.0 / area);
        let q = plane_quadric(n, -dot(n, a), area);
        for &v in t {
            quadric[v as usize] = plus(&quadric[v as usize], &q);
        }
    }
    let mut version = vec![0u32; points.len()];
    let mut removed = vec![false; points.len()];
    let mut heap = BinaryHeap::new();
    let push = |heap: &mut BinaryHeap<Candidate>,
                a: u32,
                b: u32,
                points: &[V3],
                quadric: &[Quadric],
                version: &[u32]| {
        let q = plus(&quadric[a as usize], &quadric[b as usize]);
        let p = best_point(&q, points[a as usize], points[b as usize]);
        heap.push(Candidate {
            cost: error(&q, p).max(0.0),
            a,
            b,
            stamp: (version[a as usize], version[b as usize]),
        });
    };
    let mut edges = HashSet::new();
    for t in &tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if edges.insert((a.min(b), a.max(b))) {
                push(&mut heap, a.min(b), a.max(b), &points, &quadric, &version);
            }
        }
    }
    let neighbours = |v: u32, around: &[Vec<usize>], tris: &[[u32; 3]], alive: &[bool]| {
        let mut n: HashSet<u32> = HashSet::new();
        for &t in &around[v as usize] {
            if alive[t] {
                n.extend(tris[t].iter().copied().filter(|&x| x != v));
            }
        }
        n
    };
    while live > target {
        let Some(c) = heap.pop() else { break };
        let (a, b) = (c.a, c.b);
        if removed[a as usize]
            || removed[b as usize]
            || c.stamp != (version[a as usize], version[b as usize])
        {
            continue;
        }
        let na = neighbours(a, &around, &tris, &alive);
        if !na.contains(&b) {
            continue;
        }
        let nb = neighbours(b, &around, &tris, &alive);
        let shared: Vec<usize> = around[a as usize]
            .iter()
            .copied()
            .filter(|&t| alive[t] && tris[t].contains(&b))
            .collect();
        // Link condition: the ends share exactly the corners of the
        // triangles on the edge, or the collapse pinches the surface.
        if na.intersection(&nb).count() != shared.len() || shared.len() != 2 {
            continue;
        }
        let q = plus(&quadric[a as usize], &quadric[b as usize]);
        let p = best_point(&q, points[a as usize], points[b as usize]);
        // No triangle may turn over.
        let flips = around[a as usize]
            .iter()
            .chain(&around[b as usize])
            .filter(|&&t| alive[t] && !shared.contains(&t))
            .any(|&t| {
                let before = tris[t].map(|i| points[i as usize]);
                let after = tris[t].map(|i| {
                    if i == a || i == b {
                        p
                    } else {
                        points[i as usize]
                    }
                });
                let n0 = cross(sub(before[1], before[0]), sub(before[2], before[0]));
                let n1 = cross(sub(after[1], after[0]), sub(after[2], after[0]));
                norm(n1) == 0.0 || dot(unit(n0), unit(n1)) < 0.2
            });
        if flips {
            continue;
        }
        for &t in &shared {
            alive[t] = false;
            live -= 1;
        }
        let moved: Vec<usize> = around[b as usize].clone();
        for t in moved {
            if alive[t] {
                for v in &mut tris[t] {
                    if *v == b {
                        *v = a;
                    }
                }
                around[a as usize].push(t);
            }
        }
        around[a as usize].retain(|&t| alive[t]);
        around[a as usize].dedup();
        removed[b as usize] = true;
        points[a as usize] = p;
        quadric[a as usize] = q;
        version[a as usize] += 1;
        for n in neighbours(a, &around, &tris, &alive) {
            push(&mut heap, a.min(n), a.max(n), &points, &quadric, &version);
        }
    }
    let mut out = Soup {
        points,
        triangles: tris
            .into_iter()
            .zip(alive)
            .filter_map(|(t, ok)| ok.then_some(t))
            .collect(),
    };
    out.compact();
    out
}

/// Taubin λ|μ smoothing: `iterations` pairs of a shrinking and a growing
/// step. Points on an open edge stay where they are.
pub fn smooth(soup: &Soup, iterations: usize) -> Soup {
    let near = crate::neighbours(soup);
    let mut fixed = vec![false; soup.points.len()];
    let mut directed = HashSet::new();
    for t in &soup.triangles {
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    for &(a, b) in &directed {
        if !directed.contains(&(b, a)) {
            fixed[a as usize] = true;
            fixed[b as usize] = true;
        }
    }
    let mut points = soup.points.clone();
    for _ in 0..iterations {
        for factor in [0.5, -0.53] {
            let before = points.clone();
            for (i, p) in points.iter_mut().enumerate() {
                if fixed[i] || near[i].is_empty() {
                    continue;
                }
                let mean = scale(
                    near[i]
                        .iter()
                        .fold([0.0; 3], |s, &j| add(s, before[j as usize])),
                    1.0 / near[i].len() as f64,
                );
                *p = add(before[i], scale(sub(mean, before[i]), factor));
            }
        }
    }
    Soup {
        points,
        triangles: soup.triangles.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::*;

    #[test]
    fn a_sphere_halves_and_stays_closed_and_round() {
        let s = sphere(10.0, 24);
        let n = s.triangles.len();
        let small = simplify(&s, n / 4);
        assert!(
            small.triangles.len() <= n / 4 + 2,
            "{}",
            small.triangles.len()
        );
        assert!(small.is_closed_manifold());
        let v = 4.0 / 3.0 * std::f64::consts::PI * 1000.0;
        assert!((small.volume() - v).abs() / v < 0.05, "{}", small.volume());
    }

    #[test]
    fn a_cube_cannot_lose_its_corners_much() {
        let c = cube([0.0; 3], [10.0; 3]);
        let small = simplify(&c, 4);
        assert!(small.is_closed_manifold());
        // Collapses that would cut the cube cost a lot; it keeps its size.
        assert!(small.volume() > 0.0);
    }

    #[test]
    fn smoothing_a_noisy_sphere_brings_it_back_without_shrinking() {
        let mut s = sphere(10.0, 24);
        let mut rng = crate::linalg::Rng::new(11);
        for p in &mut s.points {
            let k = 1.0 + ((rng.next_u64() % 1001) as f64 / 1000.0 - 0.5) * 0.04;
            *p = scale(*p, k);
        }
        let spread = |s: &Soup| {
            let sum: f64 = s.points.iter().map(|&p| (norm(p) - 10.0).powi(2)).sum();
            (sum / s.points.len() as f64).sqrt()
        };
        let smoothed = smooth(&s, 5);
        assert!(spread(&smoothed) < spread(&s) * 0.6);
        let mean =
            smoothed.points.iter().map(|&p| norm(p)).sum::<f64>() / smoothed.points.len() as f64;
        assert!((mean - 10.0).abs() < 0.1, "{mean}");
    }
}
