//! Faceted bodies: a closed triangle mesh that stands in for a body when the
//! kernel cannot do a boolean exactly (curved faces crossing, bodies that
//! touch along a face, one body inside another). The booleans on meshes come
//! from `boolmesh`, a pure Rust port of Manifold. Each triangle remembers the
//! face of the body it came from, so faces stay pickable and edges are drawn
//! where faces meet, not along every triangle.

use rustc_hash::{FxHashMap, FxHashSet};

use boolmesh::prelude::{Manifold, OpType, compute_boolean};

use crate::body::Boolean;
use crate::error::{CoreError, ErrorKind, Result};
use crate::mesh::{MassProperties, Mesh};

/// Chord tolerance of the facets, relative to the size of the bodies of a
/// boolean, and its floor in millimetres. 0.0002 of a 50 mm part is 0.01 mm:
/// below what a printer or a mill makes.
pub(crate) const RELATIVE_TOLERANCE: f64 = 0.0002;
pub(crate) const MIN_TOLERANCE: f64 = 0.001;
/// How far the flat end of a cutting tool is lifted off the face it is
/// level with.
pub(crate) const CLEARANCE: f64 = 0.02;

/// Above this angle between the normals of two triangles of one face the
/// shading keeps a crease instead of smoothing it.
const CREASE_COS: f64 = 0.5;

/// Points to put on edge `.0 → .1` of a triangle, by their place along it.
type Split = (u32, u32, Vec<(f64, u32)>);

/// A loose vertex this close to an open edge, relative to the size of a
/// mesh, lies on it.
const T_JUNCTION: f64 = 1e-6;

/// How far from a normal a triangle of a wall along it may lean: a long
/// thin facet of a round wall tips by several degrees, a chamfer by much
/// more.
const WALL_LEAN: f64 = 0.45;

/// How far a hole goes along its axis: the wall, and the bottom beyond it.
#[derive(Default)]
pub(crate) struct Reach {
    /// The radius of the wall.
    radius: f64,
    /// The lowest and the highest place of the bottom along the axis.
    ends: Option<(f64, f64)>,
}

impl Reach {
    fn place(p: [f64; 3], base: [f64; 3], axis: [f64; 3]) -> (f64, f64) {
        let d = [0, 1, 2].map(|k| p[k] - base[k]);
        let along = (0..3).map(|k| d[k] * axis[k]).sum::<f64>();
        let off = (0..3)
            .map(|k| (d[k] - along * axis[k]).powi(2))
            .sum::<f64>();
        (along, off.sqrt())
    }

    pub(crate) fn wall(
        &mut self,
        points: impl Iterator<Item = [f64; 3]>,
        base: [f64; 3],
        axis: [f64; 3],
    ) {
        for p in points {
            self.radius = self.radius.max(Self::place(p, base, axis).1);
        }
    }

    /// Whether `p` is no farther from the axis than the wall.
    pub(crate) fn holds(&self, p: [f64; 3], base: [f64; 3], axis: [f64; 3]) -> bool {
        Self::place(p, base, axis).1 <= self.radius * 1.001 + 1e-4
    }

    pub(crate) fn bottom(
        &mut self,
        points: impl Iterator<Item = [f64; 3]>,
        base: [f64; 3],
        axis: [f64; 3],
    ) {
        for p in points {
            let (at, _) = Self::place(p, base, axis);
            let (low, high) = self.ends.unwrap_or((at, at));
            self.ends = Some((low.min(at), high.max(at)));
        }
    }

    /// How far the bottom goes beyond a wall `height` long at its two ends,
    /// in radii.
    pub(crate) fn point(&self, height: f64) -> [f64; 2] {
        let Some((low, high)) = self.ends else {
            return [0.0; 2];
        };
        [-low, high - height].map(|d| if d > 1e-3 { d / self.radius } else { 0.0 })
    }
}

/// Points closer than this share a vertex, relative to the size of a mesh.
const WELD: f64 = 1e-7;

/// What there is at an end of a hole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// It opens in a flat face across it; `whole` when the rim there is a
    /// full circle.
    Open { whole: bool },
    /// It is closed, with a point that goes `point` radii further.
    Bottom { point: f64 },
    /// It runs out into another face.
    Other,
}

/// A closed, manifold triangle mesh with a face id per triangle.
#[derive(Clone, Debug, Default)]
pub(crate) struct Facets {
    pub(crate) positions: Vec<[f64; 3]>,
    /// Counter-clockwise seen from outside.
    pub(crate) triangles: Vec<[u32; 3]>,
    /// The face of each triangle, `0..face_count`.
    pub(crate) faces: Vec<u32>,
    pub(crate) face_count: u32,
}

impl Facets {
    /// Welds points closer than [`WELD`] of the size of the mesh (the ends of
    /// a seam of a revolved face, or of an intersection curve seen from its
    /// two faces, differ in the last digits) and drops
    /// triangles that collapse.
    pub(crate) fn from_triangles(points: &[[f64; 3]], triangles: &[([usize; 3], u32)]) -> Facets {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in points {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        let size = (0..3)
            .map(|i| (max[i] - min[i]).max(0.0))
            .fold(0.0, f64::max);
        let eps = (size * WELD).max(f64::MIN_POSITIVE);
        let cell = |p: &[f64; 3]| p.map(|v| (v / eps).floor() as i64);
        let mut grid: FxHashMap<[i64; 3], Vec<u32>> = FxHashMap::default();
        let mut map = Vec::with_capacity(points.len());
        let mut positions: Vec<[f64; 3]> = Vec::new();
        for p in points {
            let c = cell(p);
            let mut found = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let near = [c[0] + dx, c[1] + dy, c[2] + dz];
                        for &i in grid.get(&near).map_or(&[][..], Vec::as_slice) {
                            let q = positions[i as usize];
                            if (0..3).all(|k| (q[k] - p[k]).abs() <= eps) {
                                found = Some(i);
                                break 'search;
                            }
                        }
                    }
                }
            }
            let i = found.unwrap_or_else(|| {
                positions.push(*p);
                let i = positions.len() as u32 - 1;
                grid.entry(c).or_default().push(i);
                i
            });
            map.push(i);
        }
        let mut out = Facets {
            positions,
            ..Facets::default()
        };
        let mut renumber = FxHashMap::default();
        for (corners, face) in triangles {
            let t = corners.map(|c| map[c]);
            if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
                continue;
            }
            let next = renumber.len() as u32;
            let face = *renumber.entry(*face).or_insert(next);
            out.triangles.push(t);
            out.faces.push(face);
        }
        out.face_count = renumber.len() as u32;
        out
    }

    /// `self` combined with `other`; faces of `other` follow those of `self`.
    pub(crate) fn boolean(&self, operation: Boolean, other: &Facets) -> Result<Facets> {
        let a = self.manifold(0)?;
        let b = other.manifold(self.face_count)?;
        let op = match operation {
            Boolean::Union => OpType::Add,
            Boolean::Difference => OpType::Subtract,
            Boolean::Intersection => OpType::Intersect,
        };
        let result = compute_boolean(&a, &b, op)
            .map_err(|e| CoreError::new(ErrorKind::Unsupported, format!("mesh boolean: {e}")))?;
        let points: Vec<[f64; 3]> = result.ps.iter().map(|p| [p.x, p.y, p.z]).collect();
        let triangles: Vec<([usize; 3], u32)> = result
            .hs
            .chunks(3)
            .enumerate()
            .filter(|(_, h)| h.len() == 3 && h.iter().all(|h| h.tail < points.len()))
            .map(|(t, h)| {
                let face = result
                    .vals
                    .get(3 * t)
                    .copied()
                    .unwrap_or(0.0)
                    .round()
                    .max(0.0) as u32;
                ([h[0].tail, h[1].tail, h[2].tail], face)
            })
            .collect();
        if triangles.is_empty() {
            return Err(match operation {
                Boolean::Intersection => {
                    CoreError::new(ErrorKind::InvalidInput, "the bodies have nothing in common")
                }
                Boolean::Difference => {
                    CoreError::new(ErrorKind::NothingLeft, "the result is empty")
                }
                Boolean::Union => CoreError::new(ErrorKind::InvalidResult, "the result is empty"),
            });
        }
        // Manifold's output shares its vertices already; welding again may
        // join two that are near but apart and tear it.
        let facets = Facets::indexed(points, &triangles);
        let result = if facets.check().is_ok() {
            facets.without_sheets().unwrap_or(facets)
        } else {
            let welded = Facets::from_triangles(&facets.positions, &triangles);
            welded.check()?;
            welded
        };
        // A boolean leaves points along every seam it crossed.
        let mut thinned = result.clone();
        thinned.thin();
        let result = match thinned.check() {
            Ok(()) => thinned,
            Err(_) => result,
        };
        // A shape that only touches itself along an edge looks closed, but
        // nothing can be combined with it afterwards.
        result.manifold(0)?;
        Ok(result)
    }

    /// The mesh without the films of no thickness that coplanar faces can
    /// leave: pairs of triangles on the same points facing opposite ways.
    /// `None` when there are none, or the rest would not be closed.
    fn without_sheets(&self) -> Option<Facets> {
        let corners: Vec<([usize; 3], u32)> = self
            .triangles
            .iter()
            .zip(&self.faces)
            .map(|(t, &f)| (t.map(|i| i as usize), f))
            .collect();
        let welded = Facets::from_triangles(&self.positions, &corners);
        // Each set of three points, and how often it faces each way.
        let turned = |t: &[u32; 3]| {
            let mut set = *t;
            set.sort_unstable();
            let first = t.iter().position(|&i| i == set[0]).unwrap_or(0);
            (set, t[(first + 1) % 3] == set[1])
        };
        let mut net: FxHashMap<[u32; 3], i32> = FxHashMap::default();
        for t in &welded.triangles {
            let (set, way) = turned(t);
            *net.entry(set).or_default() += if way { 1 } else { -1 };
        }
        let mut out = Facets {
            positions: welded.positions.clone(),
            face_count: welded.face_count,
            ..Facets::default()
        };
        for (t, &face) in welded.triangles.iter().zip(&welded.faces) {
            let (set, way) = turned(t);
            let left = net.entry(set).or_default();
            if *left != 0 && (*left > 0) == way {
                *left -= if way { 1 } else { -1 };
                out.triangles.push(*t);
                out.faces.push(face);
            }
        }
        if out.triangles.len() == self.triangles.len() {
            return None;
        }
        out.check().ok()?;
        Some(out)
    }

    /// Triangles on shared points, without welding; collapsed ones dropped.
    fn indexed(positions: Vec<[f64; 3]>, triangles: &[([usize; 3], u32)]) -> Facets {
        let mut out = Facets {
            positions,
            ..Facets::default()
        };
        let mut renumber = FxHashMap::default();
        for (corners, face) in triangles {
            let t = corners.map(|c| c as u32);
            if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
                continue;
            }
            let next = renumber.len() as u32;
            let face = *renumber.entry(*face).or_insert(next);
            out.triangles.push(t);
            out.faces.push(face);
        }
        out.face_count = renumber.len() as u32;
        out
    }

    /// Takes a round hole out of the mesh: the triangles of the `wall`
    /// faces (and of a bottom they alone surround) go, and each opening is
    /// closed flat. `None` unless every opening lies across `axis`, as it
    /// does when nothing else crosses the hole. Also says whether the hole
    /// was open at its lower and at its upper end, and how far the point of
    /// the drill went beyond the wall there ([`Reach::point`]).
    pub(crate) fn unholed(
        &self,
        wall: &[u32],
        base: [f64; 3],
        axis: [f64; 3],
        height: f64,
    ) -> Option<(Facets, [bool; 2], [f64; 2])> {
        let sides = |t: &[u32; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
        let mut gone: Vec<bool> = self.faces.iter().map(|f| wall.contains(f)).collect();
        let rim: FxHashSet<(u32, u32)> = self
            .triangles
            .iter()
            .zip(&gone)
            .filter(|(_, g)| **g)
            .flat_map(|(t, _)| sides(t))
            .collect();
        let within = |a: u32, b: u32| rim.contains(&(a, b)) || rim.contains(&(b, a));
        // The bottom of a blind hole: a face whose every outer side is the
        // wall's.
        let mut of_face: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
        for (i, &face) in self.faces.iter().enumerate() {
            of_face.entry(face).or_default().push(i);
        }
        for (face, own) in of_face {
            if wall.contains(&face) {
                continue;
            }
            let edges: FxHashSet<(u32, u32)> = own
                .iter()
                .flat_map(|&i| sides(&self.triangles[i]))
                .collect();
            let mut outer = edges
                .iter()
                .filter(|&&(a, b)| !edges.contains(&(b, a)))
                .peekable();
            if outer.peek().is_some() && outer.all(|&(a, b)| within(a, b)) {
                for i in own {
                    gone[i] = true;
                }
            }
        }
        // A bottom of several faces: once the wall is gone nothing joins it
        // to the rest, and it is no wider than the hole.
        let corners = |i: usize| self.triangles[i].map(|c| self.positions[c as usize]);
        let mut reach = Reach::default();
        for (i, face) in self.faces.iter().enumerate() {
            if wall.contains(face) {
                reach.wall(corners(i).into_iter(), base, axis);
            }
        }
        let mut owner: FxHashMap<(u32, u32), usize> = FxHashMap::default();
        for (i, t) in self.triangles.iter().enumerate() {
            if !gone[i] {
                owner.extend(sides(t).map(|e| (e, i)));
            }
        }
        let mut beside_wall: Vec<usize> = (owner.iter())
            .filter(|((a, b), _)| within(*a, *b))
            .map(|(_, i)| *i)
            .collect();
        beside_wall.sort_unstable();
        // Which walk came to a triangle first.
        let mut seen: FxHashMap<usize, usize> = FxHashMap::default();
        for start in beside_wall {
            if seen.contains_key(&start) {
                continue;
            }
            seen.insert(start, start);
            let mut piece = vec![start];
            let mut at = 0;
            let mut inside = true;
            while inside && at < piece.len() {
                let i = piece[at];
                at += 1;
                inside = corners(i).into_iter().all(|p| reach.holds(p, base, axis));
                for (a, b) in sides(&self.triangles[i]) {
                    let Some(&next) = owner.get(&(b, a)) else {
                        continue;
                    };
                    match seen.get(&next) {
                        None => {
                            seen.insert(next, start);
                            piece.push(next);
                        }
                        // Joined to what an earlier walk left as outside.
                        Some(&by) => inside &= by == start,
                    }
                }
            }
            if inside {
                for i in piece {
                    gone[i] = true;
                }
            }
        }
        for (i, face) in self.faces.iter().enumerate() {
            if gone[i] && !wall.contains(face) {
                reach.bottom(corners(i).into_iter(), base, axis);
            }
        }
        let removed: FxHashMap<(u32, u32), ()> = self
            .triangles
            .iter()
            .zip(&gone)
            .filter(|(_, g)| **g)
            .flat_map(|(t, _)| sides(t))
            .map(|e| (e, ()))
            .collect();
        // The face of the triangle left on the other side of each rim edge.
        let mut beside = FxHashMap::default();
        for (i, t) in self.triangles.iter().enumerate() {
            if !gone[i] {
                for (a, b) in sides(t) {
                    if removed.contains_key(&(b, a)) {
                        beside.insert((b, a), self.faces[i]);
                    }
                }
            }
        }
        let mut next: FxHashMap<u32, u32> = FxHashMap::default();
        for &(a, b) in beside.keys() {
            if next.insert(a, b).is_some() {
                return None;
            }
        }
        if next.is_empty() {
            return None;
        }
        let mut out = Facets {
            positions: self.positions.clone(),
            face_count: self.face_count,
            ..Facets::default()
        };
        for (i, t) in self.triangles.iter().enumerate() {
            if !gone[i] {
                out.triangles.push(*t);
                out.faces.push(self.faces[i]);
            }
        }
        let along = |p: [f64; 3]| (0..3).map(|k| (p[k] - base[k]) * axis[k]).sum::<f64>();
        let flat = (height * 1e-3).max(1e-3);
        let mut open = [false; 2];
        let mut starts: Vec<u32> = next.keys().copied().collect();
        starts.sort_unstable();
        for start in starts {
            if !next.contains_key(&start) {
                continue;
            }
            let mut ring = vec![start];
            let mut at = next.remove(&start)?;
            while at != start {
                ring.push(at);
                at = next.remove(&at)?;
            }
            if ring.len() < 3 {
                return None;
            }
            let points: Vec<[f64; 3]> = ring.iter().map(|&i| self.positions[i as usize]).collect();
            let level = along(points[0]);
            if points.iter().any(|&p| (along(p) - level).abs() > flat) {
                return None;
            }
            let centre =
                [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64);
            let middle = out.positions.len() as u32;
            out.positions.push(centre);
            let mut facing = 0.0;
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let t = [a, b, middle];
                // Every piece of the lid faces the same way.
                let way: f64 = (0..3).map(|k| out.normal(&t)[k] * axis[k]).sum();
                if way * facing < 0.0 {
                    return None;
                }
                if way != 0.0 {
                    facing = way;
                }
                out.triangles.push(t);
                out.faces.push(*beside.get(&(a, b))?);
            }
            open[usize::from(level > height / 2.0)] = true;
        }
        out.check().ok()?;
        Some((out, open, reach.point(height)))
    }

    /// The mesh with what ends less than a `hair` from the plane through
    /// `at` across `axis`, within `radius` of `at`, drawn onto that plane
    /// and made one with the face there. `None` when it does not close.
    pub(crate) fn levelled(
        &self,
        at: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        hair: f64,
    ) -> Option<Facets> {
        let mut out = self.clone();
        let mut level = vec![false; out.positions.len()];
        let mut near: Vec<u32> = Vec::new();
        for (i, p) in out.positions.iter_mut().enumerate() {
            let d = sub(*p, at);
            let along = dot(d, axis);
            let across = [0, 1, 2].map(|k| d[k] - along * axis[k]);
            if along.abs() > hair * 1.5 {
                continue;
            }
            level[i] = true;
            if dot(across, across).sqrt() <= radius * 1.01 {
                *p = [0, 1, 2].map(|k| p[k] - along * axis[k]);
                near.push(i as u32);
            }
        }
        let mut to: Vec<u32> = (0..out.positions.len() as u32).collect();
        for (n, &i) in near.iter().enumerate() {
            let p = out.positions[i as usize];
            let twin = near[..n].iter().find(|&&j| {
                let d = sub(out.positions[j as usize], p);
                to[j as usize] == j && dot(d, d) <= hair * hair
            });
            if let Some(&j) = twin {
                to[i as usize] = j;
            }
        }
        // The face the end belongs to: the one in the plane that goes on
        // past the hole.
        let facing = |t: &[u32; 3]| {
            t.iter().all(|&v| level[v as usize])
                && out
                    .unit_normal(t)
                    .is_some_and(|n| dot(n, axis).abs() > 0.999)
        };
        let past = |t: &[u32; 3]| {
            t.iter().any(|&v| {
                let d = sub(out.positions[v as usize], at);
                dot(d, d).sqrt() > radius * 1.01
            })
        };
        let face = out
            .triangles
            .iter()
            .zip(&out.faces)
            .find(|(t, _)| facing(t) && past(t))
            .map(|(_, f)| *f)?;
        let triangles: Vec<([usize; 3], u32)> = out
            .triangles
            .iter()
            .zip(&out.faces)
            .map(|(t, &f)| {
                let own = if facing(t) { face } else { f };
                (t.map(|v| to[v as usize] as usize), own)
            })
            .collect();
        let joined = Facets::indexed(out.positions, &triangles);
        let joined = joined.without_sheets().unwrap_or(joined);
        joined.check().ok()?;
        let mut thinned = joined.clone();
        thinned.thin();
        let result = match thinned.check() {
            Ok(()) => thinned,
            Err(_) => joined,
        };
        result.manifold(0).ok()?;
        Some(result)
    }

    /// How far along `axis` from `base` the corners of the faces `wall` go.
    pub(crate) fn reach_along(&self, wall: &[u32], base: [f64; 3], axis: [f64; 3]) -> [f64; 2] {
        let mut reach = [f64::INFINITY, f64::NEG_INFINITY];
        for (t, face) in self.triangles.iter().zip(&self.faces) {
            if wall.contains(face) {
                for i in *t {
                    let p = self.positions[i as usize];
                    let along = (0..3).map(|k| (p[k] - base[k]) * axis[k]).sum::<f64>();
                    reach = [reach[0].min(along), reach[1].max(along)];
                }
            }
        }
        reach
    }

    /// What there is at the lower and at the upper end of a hole.
    pub(crate) fn ends(
        &self,
        wall: &[u32],
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        height: f64,
    ) -> [End; 2] {
        let mut open: FxHashSet<(u32, u32)> = FxHashSet::default();
        for (t, face) in self.triangles.iter().zip(&self.faces) {
            if wall.contains(face) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    if !open.remove(&(b, a)) {
                        open.insert((a, b));
                    }
                }
            }
        }
        let flat = (height * 1e-3).max(1e-3);
        let off = |i: u32| {
            let p = self.positions[i as usize];
            let d = [0, 1, 2].map(|k| p[k] - base[k]);
            let along = (0..3).map(|k| d[k] * axis[k]).sum::<f64>();
            (along, [0, 1, 2].map(|k| d[k] - along * axis[k]))
        };
        let mut turned = [0.0_f64; 2];
        let rim = open;
        for &(a, b) in &rim {
            let ((at, u), (to, v)) = (off(a), off(b));
            for (end, level) in [0.0, height].into_iter().enumerate() {
                if (at - level).abs() <= flat && (to - level).abs() <= flat {
                    let cross = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    let sin = (0..3).map(|k| cross[k] * axis[k]).sum::<f64>();
                    let cos = (0..3).map(|k| u[k] * v[k]).sum::<f64>();
                    turned[end] += sin.atan2(cos);
                }
            }
        }
        // The faces that go on from the wall there: across the axis and
        // outside the hole, or inside it.
        let mut flat_round = [false; 2];
        let mut bottom: [Option<f64>; 2] = [None; 2];
        for (t, face) in self.triangles.iter().zip(&self.faces) {
            let edge = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
                .into_iter()
                .find(|&(a, b)| rim.contains(&(b, a)));
            let Some((a, b)) = edge.filter(|_| !wall.contains(face)) else {
                continue;
            };
            let placed = t.map(off);
            let middle = [0, 1, 2].map(|k| placed.iter().map(|p| p.1[k]).sum::<f64>() / 3.0);
            let inside = dot(middle, middle).sqrt() < radius;
            for (end, level) in [0.0, height].into_iter().enumerate() {
                if [a, b].iter().any(|&v| (off(v).0 - level).abs() > flat) {
                    continue;
                }
                let out = if end == 0 { -1.0 } else { 1.0 };
                let beyond = placed
                    .iter()
                    .map(|p| (p.0 - level) * out)
                    .fold(0.0, f64::max);
                let across = self
                    .unit_normal(t)
                    .is_some_and(|n| dot(n, axis).abs() > 0.999);
                if inside && beyond < radius * 1.2 {
                    let deepest = bottom[end].unwrap_or(0.0).max(beyond / radius);
                    bottom[end] = Some(deepest);
                } else if !inside && across {
                    flat_round[end] = true;
                }
            }
        }
        [0, 1].map(|end| match bottom[end] {
            Some(point) => End::Bottom {
                point: if point > 0.1 { point } else { 0.0 },
            },
            None if flat_round[end] => End::Open {
                whole: (turned[end].abs() - std::f64::consts::TAU).abs() < 1e-3,
            },
            None => End::Other,
        })
    }

    /// Numbers the faces anew, without those that have no triangle left.
    pub(crate) fn renumber(&mut self) {
        let mut numbers: FxHashMap<u32, u32> = FxHashMap::default();
        for face in &mut self.faces {
            let next = numbers.len() as u32;
            *face = *numbers.entry(*face).or_insert(next);
        }
        self.face_count = numbers.len() as u32;
    }

    /// Splits triangles whose edge has open vertices of the other side on
    /// it, so the two sides share every vertex.
    pub(crate) fn close_t_junctions(&mut self) {
        let (min, max) = self.bounds();
        let size = (0..3)
            .map(|i| (max[i] - min[i]).max(0.0))
            .fold(0.0, f64::max);
        let near = size * T_JUNCTION;
        for _ in 0..4 {
            let mut edges: FxHashMap<(u32, u32), usize> = FxHashMap::default();
            for (i, t) in self.triangles.iter().enumerate() {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    edges.insert((a, b), i);
                }
            }
            let open: Vec<((u32, u32), usize)> = edges
                .iter()
                .filter(|&(&(a, b), _)| !edges.contains_key(&(b, a)))
                .map(|(&e, &t)| (e, t))
                .collect();
            if open.is_empty() {
                return;
            }
            let mut loose: Vec<u32> = open.iter().flat_map(|&((a, b), _)| [a, b]).collect();
            loose.sort_unstable();
            loose.dedup();
            // For each triangle, the points to put on each of its edges.
            let mut splits: FxHashMap<usize, Vec<Split>> = FxHashMap::default();
            for &((a, b), t) in &open {
                let (pa, pb) = (self.positions[a as usize], self.positions[b as usize]);
                let ab = sub(pb, pa);
                let length2 = dot(ab, ab);
                if length2 <= 0.0 {
                    continue;
                }
                let mut on: Vec<(f64, u32)> = loose
                    .iter()
                    .filter(|&&v| v != a && v != b)
                    .filter_map(|&v| {
                        let pv = self.positions[v as usize];
                        let s = dot(sub(pv, pa), ab) / length2;
                        let foot = [pa[0] + ab[0] * s, pa[1] + ab[1] * s, pa[2] + ab[2] * s];
                        let d = sub(pv, foot);
                        (s > 1e-9 && s < 1.0 - 1e-9 && dot(d, d) <= near * near).then_some((s, v))
                    })
                    .collect();
                if !on.is_empty() {
                    on.sort_by(|x, y| x.0.total_cmp(&y.0));
                    splits.entry(t).or_default().push((a, b, on));
                }
            }
            if splits.is_empty() {
                return;
            }
            let mut triangles = Vec::with_capacity(self.triangles.len() + splits.len() * 2);
            let mut faces = Vec::with_capacity(triangles.capacity());
            for (i, t) in self.triangles.iter().enumerate() {
                let Some(list) = splits.get(&i) else {
                    triangles.push(*t);
                    faces.push(self.faces[i]);
                    continue;
                };
                // The polygon of the triangle with the new points inserted.
                let mut polygon = Vec::new();
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    polygon.push(a);
                    if let Some((_, _, on)) = list.iter().find(|(x, y, _)| (*x, *y) == (a, b)) {
                        polygon.extend(on.iter().map(|&(_, v)| v));
                    }
                }
                // Fan from the corner that got no new points opposite it:
                // a corner of the triangle that is not on a split edge, or
                // the first corner.
                let corner = (0..polygon.len())
                    .find(|&k| {
                        t.contains(&polygon[k])
                            && !list
                                .iter()
                                .any(|(x, y, _)| *x == polygon[k] || *y == polygon[k])
                    })
                    .unwrap_or(0);
                let n = polygon.len();
                for k in 1..n - 1 {
                    let tri = [
                        polygon[corner],
                        polygon[(corner + k) % n],
                        polygon[(corner + k + 1) % n],
                    ];
                    if tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0] {
                        triangles.push(tri);
                        faces.push(self.faces[i]);
                    }
                }
            }
            self.triangles = triangles;
            self.faces = faces;
        }
    }

    /// Takes out the vertices the shape does not need: inside a flat piece,
    /// or in the middle of a straight stretch where two flat pieces meet.
    /// The surface stays exactly where it was; a mesh of a cylinder or one
    /// left by a boolean can be many times smaller for it.
    pub(crate) fn thin(&mut self) {
        let (min, max) = self.bounds();
        let size = (0..3)
            .map(|i| (max[i] - min[i]).max(0.0))
            .fold(0.0, f64::max);
        let near = (size * 1e-9).max(1e-9);
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); self.positions.len()];
        for (i, t) in self.triangles.iter().enumerate() {
            for &v in t {
                around[v as usize].push(i);
            }
        }
        let mut alive = vec![true; self.triangles.len()];
        for _ in 0..8 {
            let mut changed = false;
            for v in 0..self.positions.len() as u32 {
                if let Some(u) = self.removable(v, &around, near) {
                    self.collapse(v, u, &mut around, &mut alive);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut kept = alive.iter();
        self.triangles
            .retain(|_| kept.next().copied().unwrap_or(false));
        let mut kept = alive.iter();
        self.faces.retain(|_| kept.next().copied().unwrap_or(false));
        let mut renumber = vec![u32::MAX; self.positions.len()];
        let mut positions = Vec::new();
        for t in &mut self.triangles {
            for v in t.iter_mut() {
                let at = *v as usize;
                if renumber[at] == u32::MAX {
                    renumber[at] = positions.len() as u32;
                    positions.push(self.positions[at]);
                }
                *v = renumber[at];
            }
        }
        self.positions = positions;
    }

    /// The neighbour `v` can be merged into without moving the surface.
    fn removable(&self, v: u32, around: &[Vec<usize>], near: f64) -> Option<u32> {
        let own = &around[v as usize];
        if own.len() < 3 {
            return None;
        }
        // The flat pieces round the vertex: a face and a direction.
        let mut pieces: Vec<(u32, [f64; 3])> = Vec::new();
        let mut piece_of = Vec::with_capacity(own.len());
        for &i in own {
            let n = self.unit_normal(&self.triangles[i])?;
            let face = self.faces[i];
            let found = pieces
                .iter()
                .position(|&(f, m)| f == face && dot(m, n) > 1.0 - 1e-10);
            piece_of.push(found.unwrap_or_else(|| {
                pieces.push((face, n));
                pieces.len() - 1
            }));
            if pieces.len() > 2 {
                return None;
            }
        }
        // The edges from `v` and the pieces on either side of each.
        let mut edges: FxHashMap<u32, Vec<usize>> = FxHashMap::default();
        for (&i, &piece) in own.iter().zip(&piece_of) {
            for &w in &self.triangles[i] {
                if w != v {
                    edges.entry(w).or_default().push(piece);
                }
            }
        }
        if edges.values().any(|p| p.len() != 2) {
            return None;
        }
        let mut creases: Vec<u32> = edges
            .iter()
            .filter(|(_, p)| p[0] != p[1])
            .map(|(&w, _)| w)
            .collect();
        creases.sort_unstable();
        let mut candidates: Vec<u32> = match (pieces.len(), creases.as_slice()) {
            (1, []) => edges.keys().copied().collect(),
            (2, &[a, b]) => {
                let at = self.positions[v as usize];
                let (pa, pb) = (self.positions[a as usize], self.positions[b as usize]);
                let line = sub(pb, pa);
                let length2 = dot(line, line);
                let s = dot(sub(at, pa), line) / length2;
                let foot = [0, 1, 2].map(|k| pa[k] + line[k] * s);
                let off = sub(at, foot);
                if !(s > 0.0 && s < 1.0 && dot(off, off) <= near * near) {
                    return None;
                }
                vec![a, b]
            }
            _ => return None,
        };
        candidates.sort_unstable();
        candidates.into_iter().find(|&u| {
            // Merging must not pinch the surface.
            let mut shared = 0;
            let others: FxHashSet<u32> = around[u as usize]
                .iter()
                .flat_map(|&i| self.triangles[i])
                .collect();
            for &w in edges.keys() {
                shared += usize::from(w != u && others.contains(&w));
            }
            let target = self.positions[u as usize];
            shared == 2
                && own.iter().zip(&piece_of).all(|(&i, &piece)| {
                    let t = self.triangles[i];
                    if t.contains(&u) {
                        return true;
                    }
                    let n = pieces[piece].1;
                    let off = dot(n, sub(target, self.positions[v as usize]));
                    let moved = t.map(|w| if w == v { u } else { w });
                    let now = self.normal(&moved);
                    off.abs() <= near && dot(now, n) > near * near
                })
        })
    }

    fn unit_normal(&self, t: &[u32; 3]) -> Option<[f64; 3]> {
        let n = self.normal(t);
        let length = dot(n, n).sqrt();
        (length > 0.0).then(|| n.map(|v| v / length))
    }

    fn collapse(&mut self, v: u32, u: u32, around: &mut [Vec<usize>], alive: &mut [bool]) {
        for i in std::mem::take(&mut around[v as usize]) {
            if self.triangles[i].contains(&u) {
                alive[i] = false;
                for w in self.triangles[i] {
                    if w != v {
                        around[w as usize].retain(|&t| t != i);
                    }
                }
            } else {
                for w in &mut self.triangles[i] {
                    if *w == v {
                        *w = u;
                    }
                }
                around[u as usize].push(i);
            }
        }
    }

    /// Every edge is shared by exactly two triangles running opposite ways.
    pub(crate) fn check(&self) -> Result<()> {
        let mut edges: FxHashMap<(u32, u32), i32> = FxHashMap::default();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a, b)).or_default() += 1;
            }
        }
        let open = edges
            .iter()
            .any(|(&(a, b), &n)| n != 1 || edges.get(&(b, a)) != Some(&1));
        if open || self.triangles.is_empty() {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the mesh is not closed and manifold",
            ));
        }
        Ok(())
    }

    /// Whether `p` is inside: a ray from it leaves through an odd number
    /// of triangles.
    pub(crate) fn holds(&self, p: [f64; 3]) -> bool {
        // Askew to every axis, so that it runs along no flat face.
        const RAY: [f64; 3] = [0.5773, 0.5921, 0.5617];
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let crossed = self
            .triangles
            .iter()
            .filter(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize]);
                let (u, v) = (sub(b, a), sub(c, a));
                let h = cross(RAY, v);
                let det = dot(u, h);
                if det.abs() < 1e-12 {
                    return false;
                }
                let w = sub(p, a);
                let s = dot(w, h) / det;
                let q = cross(w, u);
                let r = dot(RAY, q) / det;
                s >= 0.0 && r >= 0.0 && s + r <= 1.0 && dot(v, q) / det > 0.0
            })
            .count();
        crossed % 2 == 1
    }

    fn manifold(&self, face_offset: u32) -> Result<Manifold<f64>> {
        let positions: Vec<f64> = self.positions.iter().flatten().copied().collect();
        let indices: Vec<usize> = self
            .triangles
            .iter()
            .flatten()
            .map(|&i| i as usize)
            .collect();
        let values: Vec<f64> = self
            .faces
            .iter()
            .flat_map(|&f| [f64::from(f + face_offset); 3])
            .collect();
        Manifold::new_with_values(&positions, &indices, &values)
            .map_err(|e| CoreError::new(ErrorKind::InvalidResult, format!("mesh: {e}")))
    }

    /// The body with the flat faces `members` moved `distance` along their
    /// `normal`, by moving points alone: nothing is cut or joined, so no
    /// slivers are left round the holes. The walls under the face, down to
    /// the nearest step of the body, are drawn out or pressed together.
    /// `None` when that is not the whole answer: something other than walls
    /// along the normal reaches up to the face, the move goes past the
    /// step, or something stands in the way.
    pub(crate) fn shifted(
        &self,
        members: &[usize],
        normal: [f64; 3],
        distance: f64,
    ) -> Option<Facets> {
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let height = |i: u32| dot(self.positions[i as usize], normal);
        let slack = 1e-6;
        let member: Vec<bool> = self
            .faces
            .iter()
            .map(|&f| members.contains(&(f as usize)))
            .collect();
        let first = member.iter().position(|&m| m)?;
        let top = height(self.triangles[first][0]);
        // Which triangles are walls along the normal. A sliver with no area
        // has no direction of its own and goes with them.
        let wall: Vec<bool> = self
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize]);
                let (u, v) = (sub(b, a), sub(c, a));
                let across = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let area = dot(across, across).sqrt();
                area < 1e-9 || dot(across, normal).abs() <= WALL_LEAN * area
            })
            .collect();
        // The points that go with the face: its own, and those reached
        // from them over the walls. A face at the same height that no wall
        // joins to it (the end of a sleeve inside a groove) stays.
        let mut touching = vec![Vec::new(); self.positions.len()];
        for (k, t) in self.triangles.iter().enumerate() {
            if wall[k] {
                for &i in t {
                    touching[i as usize].push(k);
                }
            }
        }
        let mut joined = vec![false; self.positions.len()];
        let mut reached: Vec<u32> = Vec::new();
        for (t, _) in self.triangles.iter().zip(&member).filter(|(_, m)| **m) {
            for &i in t {
                if !std::mem::replace(&mut joined[i as usize], true) {
                    reached.push(i);
                }
            }
        }
        while let Some(i) = reached.pop() {
            for &k in &touching[i as usize] {
                for &j in &self.triangles[k] {
                    if !std::mem::replace(&mut joined[j as usize], true) {
                        reached.push(j);
                    }
                }
            }
        }
        // The highest step below the face among what goes with it. A step
        // in the way of the face from elsewhere stops the move too.
        let mut step = f64::NEG_INFINITY;
        for (k, t) in self.triangles.iter().enumerate() {
            if member[k] || wall[k] {
                continue;
            }
            for &i in t {
                let h = height(i);
                if joined[i as usize] {
                    if h <= top + slack {
                        step = step.max(h);
                    }
                } else if distance < 0.0 && h < top - slack && h > top + distance - slack {
                    return None;
                }
            }
        }
        // Level with another face that stays put, there is no wall to draw out.
        if !step.is_finite() || step > top - slack || top + distance <= step + slack {
            return None;
        }
        let scale = (top + distance - step) / (top - step);
        let mut out = self.clone();
        for (i, p) in out.positions.iter_mut().enumerate() {
            let h = dot(*p, normal);
            if h > top + slack {
                if h <= top + distance + slack {
                    return None;
                }
            } else if joined[i] && h > step + slack {
                let by = (h - step) * scale - (h - step);
                *p = [0, 1, 2].map(|k| p[k] + normal[k] * by);
            }
        }
        Some(out)
    }

    /// This mesh, as a tool to cut `body` with: its flat faces lying in a
    /// flat face of the body, looking the same way, are lifted `by` out of
    /// it. Cutting in the very plane of a face leaves slivers along every
    /// edge of the cut.
    pub(crate) fn clear_of(&self, body: &Facets, by: f64) -> Facets {
        let theirs: Vec<([f64; 3], f64)> = body.planes().into_iter().flatten().collect();
        // The pieces of one plane are lifted together.
        let mine = self.planes();
        let mut done = vec![false; mine.len()];
        let mut out = self.clone();
        for (face, plane) in mine.iter().enumerate() {
            let Some((normal, offset)) = *plane else {
                continue;
            };
            let same = |(n, o): &([f64; 3], f64)| {
                (0..3).map(|i| n[i] * normal[i]).sum::<f64>() > 1.0 - 1e-9
                    && (o - offset).abs() < 1e-6 * (1.0 + offset.abs())
            };
            if done[face] || !theirs.iter().any(same) {
                continue;
            }
            let members: Vec<usize> = (face..mine.len())
                .filter(|&k| mine[k].as_ref().is_some_and(same))
                .collect();
            for &k in &members {
                done[k] = true;
            }
            if let Some(lifted) = out.shifted(&members, normal, by) {
                out = lifted;
            }
        }
        out
    }

    /// The plane of each face that is flat: its unit normal and how far
    /// along it the face lies.
    fn planes(&self) -> Vec<Option<([f64; 3], f64)>> {
        let mut out: Vec<Option<([f64; 3], f64)>> = vec![None; self.face_count as usize];
        let mut curved = vec![false; self.face_count as usize];
        for (t, &face) in self.triangles.iter().zip(&self.faces) {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            let u = [0, 1, 2].map(|i| b[i] - a[i]);
            let v = [0, 1, 2].map(|i| c[i] - a[i]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let length = n.iter().map(|x| x * x).sum::<f64>().sqrt();
            let (Some(seen), Some(bent)) =
                (out.get_mut(face as usize), curved.get_mut(face as usize))
            else {
                continue;
            };
            if length < 1e-9 || *bent {
                continue;
            }
            let n = n.map(|x| x / length);
            let offset = (0..3).map(|i| n[i] * a[i]).sum::<f64>();
            match seen {
                None => *seen = Some((n, offset)),
                Some((m, o)) => {
                    let turned = (0..3).map(|i| m[i] * n[i]).sum::<f64>() < 1.0 - 1e-6;
                    if turned || (*o - offset).abs() > 1e-4 {
                        *seen = None;
                        *bent = true;
                    }
                }
            }
        }
        out
    }

    /// The flat faces `members` as a solid: moved by `from`, then swept
    /// along `by`, which must point to the side the faces look to.
    pub(crate) fn prism(&self, members: &[usize], from: [f64; 3], by: [f64; 3]) -> Result<Facets> {
        let top: Vec<[u32; 3]> = self
            .triangles
            .iter()
            .zip(&self.faces)
            .filter(|(_, f)| members.contains(&(**f as usize)))
            .map(|(t, _)| *t)
            .collect();
        let mut index: FxHashMap<u32, u32> = FxHashMap::default();
        let mut used = Vec::new();
        for &p in top.iter().flatten() {
            index.entry(p).or_insert_with(|| {
                used.push(p);
                used.len() as u32 - 1
            });
        }
        let n = used.len() as u32;
        let low: Vec<[f64; 3]> = used
            .iter()
            .map(|&p| {
                let q = self.positions[p as usize];
                [q[0] + from[0], q[1] + from[1], q[2] + from[2]]
            })
            .collect();
        let mut positions = low.clone();
        positions.extend(
            low.iter()
                .map(|q| [q[0] + by[0], q[1] + by[1], q[2] + by[2]]),
        );
        let mut edges: FxHashMap<(u32, u32), ()> = FxHashMap::default();
        let mut triangles = Vec::new();
        for t in &top {
            let [a, b, c] = t.map(|p| index[&p]);
            // The far cap looks as the face does, the near one back.
            triangles.push(([a + n, b + n, c + n].map(|v| v as usize), 0));
            triangles.push(([a, c, b].map(|v| v as usize), 1));
            for e in [(a, b), (b, c), (c, a)] {
                edges.insert(e, ());
            }
        }
        // A wall on every side that no other triangle of the face shares.
        let mut border: Vec<(u32, u32)> = edges
            .keys()
            .filter(|&&(a, b)| !edges.contains_key(&(b, a)))
            .copied()
            .collect();
        border.sort_unstable();
        for (k, (a, b)) in border.into_iter().enumerate() {
            let face = 2 + k as u32;
            triangles.push(([a, b, b + n].map(|v| v as usize), face));
            triangles.push(([a, b + n, a + n].map(|v| v as usize), face));
        }
        let prism = Facets::indexed(positions, &triangles);
        prism.check()?;
        Ok(prism)
    }

    /// The points moved by `m`, a 3×4 affine matrix by rows.
    pub(crate) fn transformed(&self, m: [[f64; 4]; 3]) -> Facets {
        let mut out = self.clone();
        for p in &mut out.positions {
            let q = *p;
            *p = [0, 1, 2].map(|r| m[r][0] * q[0] + m[r][1] * q[1] + m[r][2] * q[2] + m[r][3]);
        }
        out
    }

    pub(crate) fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in &self.positions {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        (min, max)
    }

    fn normal(&self, t: &[u32; 3]) -> [f64; 3] {
        let [a, b, c] = t.map(|i| self.positions[i as usize]);
        cross(sub(b, a), sub(c, a))
    }

    /// The display mesh: triangles grouped by face, normals smoothed within
    /// a face except across creases, edges where faces meet.
    pub(crate) fn mesh(&self) -> Mesh {
        let normals: Vec<[f64; 3]> = self
            .triangles
            .iter()
            .map(|t| unit(self.normal(t)))
            .collect();
        // Area-weighted normal of each point within each face.
        let mut smooth: FxHashMap<(u32, u32), [f64; 3]> =
            FxHashMap::with_capacity_and_hasher(self.triangles.len(), Default::default());
        for (i, t) in self.triangles.iter().enumerate() {
            let n = self.normal(t);
            for &p in t {
                let s = smooth.entry((p, self.faces[i])).or_default();
                *s = [s[0] + n[0], s[1] + n[1], s[2] + n[2]];
            }
        }
        let mut order: Vec<usize> = (0..self.triangles.len()).collect();
        order.sort_by_key(|&i| self.faces[i]);
        let mut mesh = Mesh::default();
        let mut face = None;
        for i in order {
            if face != Some(self.faces[i]) {
                let end = mesh.triangle_count() as u32;
                if face.is_some()
                    && let Some(last) = mesh.faces.last_mut()
                {
                    last.1 = end;
                }
                // Faces without triangles keep their number with an empty run.
                let next = face.map_or(0, |f| f + 1);
                for _ in next..self.faces[i] {
                    let at = mesh.triangle_count() as u32;
                    mesh.faces.push((at, at));
                }
                mesh.faces.push((mesh.triangle_count() as u32, 0));
                face = Some(self.faces[i]);
            }
            for &p in &self.triangles[i] {
                let s = unit(
                    smooth
                        .get(&(p, self.faces[i]))
                        .copied()
                        .unwrap_or(normals[i]),
                );
                let n = if dot(s, normals[i]) < CREASE_COS {
                    normals[i]
                } else {
                    s
                };
                let q = self.positions[p as usize];
                mesh.indices.push(mesh.positions.len() as u32);
                mesh.positions.push(q.map(|v| v as f32));
                mesh.normals.push(n.map(|v| v as f32));
            }
        }
        let end = mesh.triangle_count() as u32;
        if let Some(last) = mesh.faces.last_mut() {
            last.1 = end;
        }
        while (mesh.faces.len() as u32) < self.face_count {
            let at = mesh.triangle_count() as u32;
            mesh.faces.push((at, at));
        }
        // Edges: where the faces on the two sides differ.
        let mut side: FxHashMap<(u32, u32), u32> =
            FxHashMap::with_capacity_and_hasher(3 * self.triangles.len(), Default::default());
        for (i, t) in self.triangles.iter().enumerate() {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                side.insert((a, b), self.faces[i]);
            }
        }
        for (&(a, b), &f) in &side {
            if a < b && side.get(&(b, a)).is_some_and(|&g| g != f) {
                mesh.edges.push(vec![
                    self.positions[a as usize].map(|v| v as f32),
                    self.positions[b as usize].map(|v| v as f32),
                ]);
            }
        }
        // The order of a hash map differs from run to run; numbers of
        // edges must not.
        mesh.edges
            .sort_by_cached_key(|l| l.iter().flatten().map(|v| v.to_bits()).collect::<Vec<_>>());
        mesh.group();
        mesh
    }

    pub(crate) fn mass_properties(&self) -> MassProperties {
        let (min, max) = self.bounds();
        let (mut volume, mut area) = (0.0, 0.0);
        let mut moment = [0.0; 3];
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            area += dot(n, n).sqrt() / 2.0;
            let tetra = dot(a, cross(b, c)) / 6.0;
            volume += tetra;
            for i in 0..3 {
                moment[i] += tetra * (a[i] + b[i] + c[i]) / 4.0;
            }
        }
        let centroid = if volume.abs() > 0.0 {
            moment.map(|m| m / volume)
        } else {
            [0.0; 3]
        };
        MassProperties {
            volume,
            area,
            centroid,
            min,
            max,
        }
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    if l > 0.0 { a.map(|v| v / l) } else { a }
}
/// A mesh made ready once to be compared with many others.
pub(crate) struct Solidified(Manifold<f64>);

impl Solidified {
    pub(crate) fn new(facets: &Facets) -> Result<Self> {
        facets.manifold(0).map(Self)
    }

    /// What both fill, as it comes: empty when there is nothing.
    pub(crate) fn shared(&self, other: &Self) -> Result<Facets> {
        let result = match compute_boolean(&self.0, &other.0, OpType::Intersect) {
            Ok(result) => result,
            // This is how it says that nothing is left.
            Err(e) if e.contains("empty") => return Ok(Facets::default()),
            Err(e) => {
                let why = format!("mesh boolean: {e}");
                return Err(CoreError::new(ErrorKind::Unsupported, why));
            }
        };
        let positions: Vec<[f64; 3]> = result.ps.iter().map(|p| [p.x, p.y, p.z]).collect();
        let triangles: Vec<_> = result
            .hs
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|h| h.iter().all(|h| h.tail < positions.len()))
            .map(|h| ([h[0].tail, h[1].tail, h[2].tail], 0))
            .collect();
        Ok(Facets::indexed(positions, &triangles))
    }
}
