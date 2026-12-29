//! Which triangles of a mesh a ray can touch at all. Picking asks under the
//! pointer at every frame, and a threaded part has a million triangles: they
//! are sorted into small boxes once, and a ray looks only into the boxes it
//! goes through.

use crate::mesh::Mesh;

/// Triangles in a box, and boxes in a bigger box.
const LEAF: usize = 32;

#[derive(Clone, Copy, Debug)]
struct Box3 {
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Box3 {
    const EMPTY: Self = Self {
        lo: [f32::INFINITY; 3],
        hi: [f32::NEG_INFINITY; 3],
    };

    fn add(&mut self, p: [f32; 3]) {
        for ((lo, hi), v) in self.lo.iter_mut().zip(&mut self.hi).zip(p) {
            *lo = lo.min(v);
            *hi = hi.max(v);
        }
    }

    /// Whether the ray goes through the box, a hair wider than it is.
    fn crossed(&self, origin: [f64; 3], inverse: [f64; 3]) -> bool {
        const HAIR: f64 = 1e-3;
        let (mut near, mut far) = (0.0_f64, f64::INFINITY);
        let sides = self.lo.iter().zip(&self.hi);
        for ((lo, hi), (o, i)) in sides.zip(origin.iter().zip(inverse)) {
            let a = (f64::from(*lo) - HAIR - o) * i;
            let b = (f64::from(*hi) + HAIR - o) * i;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        near <= far
    }
}

/// The boxes of one mesh.
#[derive(Clone, Debug)]
pub(crate) struct Boxes {
    /// Triangle numbers, those near each other next to each other.
    order: Vec<u32>,
    /// One box for every [`LEAF`] of `order`.
    leaves: Vec<Box3>,
    /// One box for every [`LEAF`] of `leaves`.
    groups: Vec<Box3>,
}

/// The bits of `v` with two clear bits after each, so that three numbers
/// interleave into a place along a curve that keeps neighbours together.
fn spread(v: u32) -> u64 {
    let mut x = u64::from(v) & 0x3ff;
    x = (x | (x << 16)) & 0x0300_00ff;
    x = (x | (x << 8)) & 0x0300_f00f;
    x = (x | (x << 4)) & 0x030c_30c3;
    (x | (x << 2)) & 0x0924_9249
}

impl Boxes {
    fn build(mesh: &Mesh) -> Self {
        let corners = |t: u32| {
            let at = t as usize * 3;
            <[u32]>::get(&mesh.indices, at..at + 3)
                .into_iter()
                .flatten()
                .filter_map(|&i| <[[f32; 3]]>::get(&mesh.positions, i as usize))
        };
        let mut all = Box3::EMPTY;
        for &p in &mesh.positions {
            all.add(p);
        }
        let mut keyed: Vec<(u64, u32)> = (0..mesh.triangle_count() as u32)
            .map(|t| {
                let mut own = Box3::EMPTY;
                for &p in corners(t) {
                    own.add(p);
                }
                let mut key = 0;
                let sides = own.lo.iter().zip(&own.hi);
                for (axis, ((a, b), (lo, hi))) in sides.zip(all.lo.iter().zip(&all.hi)).enumerate()
                {
                    let share = ((a + b) / 2.0 - lo) / (hi - lo).max(f32::MIN_POSITIVE);
                    key |= spread((share.clamp(0.0, 1.0) * 1023.0) as u32) << axis;
                }
                (key, t)
            })
            .collect();
        keyed.sort_unstable();
        let order: Vec<u32> = keyed.into_iter().map(|(_, t)| t).collect();
        let leaves: Vec<Box3> = order
            .chunks(LEAF)
            .map(|leaf| {
                let mut b = Box3::EMPTY;
                for &p in leaf.iter().flat_map(|&t| corners(t)) {
                    b.add(p);
                }
                b
            })
            .collect();
        let groups = leaves
            .chunks(LEAF)
            .map(|group| {
                let mut b = Box3::EMPTY;
                for leaf in group {
                    b.add(leaf.lo);
                    b.add(leaf.hi);
                }
                b
            })
            .collect();
        Self {
            order,
            leaves,
            groups,
        }
    }
}

impl Mesh {
    /// The triangles the ray from `origin` along `direction` may hit, in
    /// their own order: every one it does hit is among them.
    pub fn along_ray(&self, origin: [f64; 3], direction: [f64; 3]) -> Vec<u32> {
        let boxes = self.members.boxes.get_or_init(|| Boxes::build(self));
        // A ray that runs along a side never leaves that pair of walls.
        let inverse = direction.map(|d| 1.0 / if d.abs() < 1e-12 { 1e-12 } else { d });
        let mut out = Vec::new();
        let groups = boxes.groups.iter().zip(boxes.leaves.chunks(LEAF));
        for (g, (group, leaves)) in groups.enumerate() {
            if !group.crossed(origin, inverse) {
                continue;
            }
            for (l, leaf) in leaves.iter().enumerate() {
                if leaf.crossed(origin, inverse) {
                    let from = (g * LEAF + l) * LEAF;
                    out.extend(boxes.order.iter().skip(from).take(LEAF));
                }
            }
        }
        out.sort_unstable();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_is_given_every_triangle_it_crosses_and_few_others() {
        // A flat floor of 100 × 100 squares, listed in a scattered order.
        let mut mesh = Mesh::default();
        for n in 0..10_000u32 {
            let k = n * 7919 % 10_000;
            let (x, y) = ((k % 100) as f32, (k / 100) as f32);
            let at = mesh.positions.len() as u32;
            for p in [[x, y], [x + 1.0, y], [x + 1.0, y + 1.0], [x, y + 1.0]] {
                mesh.positions.push([p[0], p[1], 0.0]);
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i: u32| at + i));
        }
        let found = mesh.along_ray([12.6, 40.3, 10.0], [0.0, 0.0, -1.0]);
        // The lower triangle of the square at (12, 40).
        let square = (0..10_000u32).position(|n| n * 7919 % 10_000 == 4012);
        assert!(square.is_some_and(|n| found.contains(&(n as u32 * 2))));
        assert!(found.len() < 400, "{}", found.len());
        assert!(
            mesh.along_ray([500.0, 0.0, 10.0], [0.0, 0.0, -1.0])
                .is_empty()
        );
    }
}
