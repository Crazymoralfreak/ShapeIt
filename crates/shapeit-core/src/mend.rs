//! Closing the hair cracks of a mesh.
//!
//! The faces of an exact body are meshed one by one. Where two of them meet
//! along a curve that each knows a little differently, their points differ
//! by microns: too far to weld, and a mesh with such a crack is no solid.
//! The cracks are sewn up with slivers, and what then touches itself along
//! an edge is told apart into sheets with points of their own.

use rustc_hash::FxHashMap;

use crate::facets::Facets;

type Point = [f64; 3];

/// Cracks with more points than this are not hair cracks.
const LONGEST: usize = 4000;

/// How far apart sheets that touch are put, relative to the size of a mesh.
const HAIR: f64 = 1e-9;

/// How often edges that two sheets share are looked for anew.
const PASSES: usize = 6;

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(a: Point) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}

fn area([a, b, c]: [Point; 3]) -> f64 {
    let (u, v) = (sub(b, a), sub(c, a));
    length([
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]) / 2.0
}

impl Facets {
    /// The mesh with its cracks no wider than `width` sewn up; `None` when
    /// it has a wider one, or is still not closed.
    pub(crate) fn mended(&self, width: f64) -> Option<Facets> {
        let mut out = self.clone();
        for ring in self.cracks()? {
            out.sew(&ring, width)?;
        }
        let mut out = out.apart();
        for _ in 0..PASSES {
            if !out.halve_doubled() {
                break;
            }
        }
        out.check().ok()?;
        out.part_doubles();
        Some(out)
    }

    /// Moves points at one place a hair apart, each into its own sheet:
    /// the boolean goes by where points are and would join the sheets.
    fn part_doubles(&mut self) {
        let mut seen: FxHashMap<[u64; 3], u32> = FxHashMap::default();
        // Zero and minus zero are one place.
        let doubled: Vec<bool> = (self.positions.iter())
            .map(|p| {
                let count = seen.entry(p.map(|v| (v + 0.0).to_bits())).or_default();
                *count += 1;
                *count > 1
            })
            .collect();
        if !doubled.contains(&true) {
            return;
        }
        let (min, max) = self.bounds();
        let hair = length(sub(max, min)) * HAIR;
        // Towards the middle of the largest triangle at the point.
        let mut ways: FxHashMap<u32, (f64, Point)> = FxHashMap::default();
        for t in &self.triangles {
            let corners = t.map(|i| self.positions[i as usize]);
            let size = area(corners);
            let middle = [0, 1, 2].map(|i| corners.iter().map(|c| c[i]).sum::<f64>() / 3.0);
            for (&i, corner) in t.iter().zip(corners) {
                let largest = ways.get(&i).map_or(-1.0, |(size, _)| *size);
                if doubled[i as usize] && size > largest {
                    ways.insert(i, (size, sub(middle, corner)));
                }
            }
        }
        for (i, (_, way)) in ways {
            let long = length(way);
            if long > 0.0 {
                let step = hair.min(long) / long;
                let p = &mut self.positions[i as usize];
                *p = [0, 1, 2].map(|k| p[k] + way[k] * step);
            }
        }
    }

    /// The rings of the edges that lack a partner, each the way round that
    /// the triangles closing it go.
    fn cracks(&self) -> Option<Vec<Vec<u32>>> {
        // How many more triangles go from the one end than from the other.
        let mut net: FxHashMap<(u32, u32), i32> = FxHashMap::default();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (edge, way) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
                *net.entry(edge).or_default() += way;
            }
        }
        // What is missing goes the other way.
        let mut next: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
        for (&(a, b), &n) in &net {
            for _ in 0..n.unsigned_abs() {
                let (from, to) = if n > 0 { (b, a) } else { (a, b) };
                next.entry(from).or_default().push(to);
            }
        }
        // The same answer every time, whatever order the map has.
        for ends in next.values_mut() {
            ends.sort_unstable();
        }
        let mut starts: Vec<u32> = next.keys().copied().collect();
        starts.sort_unstable();
        let mut rings = Vec::new();
        for start in starts {
            while next.get(&start).is_some_and(|ends| !ends.is_empty()) {
                // Walk on; whenever the way crosses itself a ring is done.
                let mut way = vec![start];
                while let Some(&at) = way.last() {
                    let Some(to) = next.get_mut(&at).and_then(Vec::pop) else {
                        if way.len() == 1 {
                            break;
                        }
                        return None;
                    };
                    match way.iter().position(|&p| p == to) {
                        Some(k) => {
                            rings.push(way.split_off(k));
                            way.push(to);
                        }
                        None => way.push(to),
                    }
                    if way.len() > LONGEST {
                        return None;
                    }
                }
            }
        }
        Some(rings)
    }

    /// Fills one ring, always across its narrowest place.
    fn sew(&mut self, ring: &[u32], width: f64) -> Option<()> {
        let mut ring = ring.to_vec();
        // The slivers belong to the face beside them.
        let face = self
            .triangles
            .iter()
            .position(|t| t.contains(&ring[0]))
            .and_then(|i| self.faces.get(i).copied())
            .unwrap_or(0);
        let round: f64 = (0..ring.len())
            .map(|k| {
                let next = ring[(k + 1) % ring.len()];
                length(sub(
                    self.positions[ring[k] as usize],
                    self.positions[next as usize],
                ))
            })
            .sum();
        let mut filled = 0.0;
        while ring.len() > 2 {
            let n = ring.len();
            let at = |k: usize| self.positions[ring[k % n] as usize];
            let k = (0..n).min_by(|&x, &y| {
                let across = |k: usize| length(sub(at(k + n - 1), at(k + 1)));
                across(x).total_cmp(&across(y))
            })?;
            let corners = [(k + n - 1) % n, k, (k + 1) % n].map(|i| ring[i]);
            filled += area(corners.map(|i| self.positions[i as usize]));
            self.triangles.push(corners);
            self.faces.push(face);
            ring.remove(k);
        }
        // A crack is as long as half the way round it.
        (filled <= width * round / 2.0).then_some(())
    }

    /// Two sheets that still go through both ends of an edge get a point of
    /// their own halfway along it. Says whether there was such an edge.
    fn halve_doubled(&mut self) -> bool {
        let mut sides: FxHashMap<(u32, u32), Vec<usize>> = FxHashMap::default();
        for (i, t) in self.triangles.iter().enumerate() {
            for k in 0..3 {
                let side = (t[k], t[(k + 1) % 3]);
                sides.entry(side).or_default().push(3 * i + k);
            }
        }
        let mut doubled: Vec<(usize, usize)> = Vec::new();
        for (&(a, b), ones) in sides
            .iter()
            .filter(|((a, b), ones)| a < b && ones.len() > 1)
        {
            let others = sides.get(&(b, a)).map_or(&[][..], Vec::as_slice);
            doubled.extend(ones.iter().copied().zip(others.iter().copied()).skip(1));
        }
        doubled.sort_unstable();
        let found = !doubled.is_empty();
        // A triangle is cut once at a time: the rest waits for the next pass.
        let mut cut = rustc_hash::FxHashSet::default();
        for (one, other) in doubled {
            if one / 3 == other / 3 || !cut.insert(one / 3) || !cut.insert(other / 3) {
                continue;
            }
            let ends = [one, one - one % 3 + (one % 3 + 1) % 3]
                .map(|corner| self.positions[self.triangles[corner / 3][corner % 3] as usize]);
            let middle = self.positions.len() as u32;
            self.positions
                .push([0, 1, 2].map(|i| (ends[0][i] + ends[1][i]) / 2.0));
            for corner in [one, other] {
                let (i, k) = (corner / 3, corner % 3);
                let old = self.triangles[i];
                self.triangles[i][(k + 1) % 3] = middle;
                let mut rest = old;
                rest[k] = middle;
                self.triangles.push(rest);
                self.faces.push(self.faces[i]);
            }
        }
        found
    }

    /// The same triangles, with a point of its own for every sheet that
    /// goes through one: an edge then has two triangles, not four.
    fn apart(&self) -> Facets {
        let mut sides: FxHashMap<(u32, u32), Vec<usize>> = FxHashMap::default();
        // A corner is `3 * triangle + place`; a side goes by its first.
        for (i, t) in self.triangles.iter().enumerate() {
            for k in 0..3 {
                let side = (t[k], t[(k + 1) % 3]);
                sides.entry(side).or_default().push(3 * i + k);
            }
        }
        let mut leader: Vec<usize> = (0..3 * self.triangles.len()).collect();
        fn first(leader: &mut [usize], mut k: usize) -> usize {
            while leader[k] != k {
                leader[k] = leader[leader[k]];
                k = leader[k];
            }
            k
        }
        let after = |corner: usize| corner - corner % 3 + (corner % 3 + 1) % 3;
        for (&(a, b), ones) in &sides {
            if a > b {
                continue;
            }
            let others = sides.get(&(b, a)).map_or(&[][..], Vec::as_slice);
            for (&one, &other) in ones.iter().zip(others) {
                for (x, y) in [(one, after(other)), (after(one), other)] {
                    let (x, y) = (first(&mut leader, x), first(&mut leader, y));
                    leader[x] = y;
                }
            }
        }
        let mut out = Facets {
            face_count: self.face_count,
            faces: self.faces.clone(),
            ..Facets::default()
        };
        let mut points: FxHashMap<usize, u32> = FxHashMap::default();
        for (i, t) in self.triangles.iter().enumerate() {
            let corners = [0, 1, 2].map(|k| {
                let sheet = first(&mut leader, 3 * i + k);
                *points.entry(sheet).or_insert_with(|| {
                    out.positions.push(self.positions[t[k] as usize]);
                    out.positions.len() as u32 - 1
                })
            });
            out.triangles.push(corners);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::body::Primitive;

    fn block() -> Facets {
        Primitive::Box { size: [10.0; 3] }
            .build([0.0; 3])
            .unwrap()
            .facets(0.1)
            .unwrap()
    }

    #[test]
    fn a_hair_crack_is_sewn_and_a_hole_is_not() {
        let whole = block();
        assert!(whole.mended(0.01).is_some());
        // One triangle's corner a few microns away from the others'.
        let mut cracked = whole.clone();
        let moved = whole.triangles[0][0];
        cracked
            .positions
            .push(whole.positions[moved as usize].map(|v| v + 0.003));
        cracked.triangles[0][0] = whole.positions.len() as u32;
        assert!(cracked.check().is_err());
        let sewn = cracked.mended(0.01).unwrap();
        assert!((sewn.mass_properties().volume - 1000.0).abs() < 0.3);
        assert!(cracked.mended(0.0005).is_none(), "wider than allowed");
        // A side that is missing is no crack.
        let mut open = whole;
        open.triangles.pop();
        open.faces.pop();
        assert!(open.mended(0.01).is_none());
    }

    #[test]
    fn boxes_that_share_an_edge_become_two_sheets() {
        let one = block();
        let mut both = one.clone();
        let base = both.positions.len() as u32;
        both.positions.extend(
            one.positions
                .iter()
                .map(|p| [p[0] + 10.0, p[1] + 10.0, p[2]]),
        );
        both.triangles
            .extend(one.triangles.iter().map(|t| t.map(|i| i + base)));
        both.faces.extend(one.faces.iter());
        let corners: Vec<_> = (both.triangles.iter().zip(&both.faces))
            .map(|(t, &f)| (t.map(|i| i as usize), f))
            .collect();
        let welded = Facets::from_triangles(&both.positions, &corners);
        assert!(welded.check().is_err(), "four triangles on one edge");
        let parted = welded.mended(0.01).unwrap();
        assert!(crate::facets::Solidified::new(&parted).is_ok());
        assert!((parted.mass_properties().volume - 2000.0).abs() < 1e-3);
    }
}
