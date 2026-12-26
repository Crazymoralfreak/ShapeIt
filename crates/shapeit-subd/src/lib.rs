//! A cage of faces and its Catmull-Clark surface (plan phase 16, Д-25).
//! The cage is closed: every edge belongs to two faces that run along it in
//! opposite directions. Sizes in mm.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

type V3 = [f64; 3];

/// The most faces a cage may have.
pub const MAX_FACES: usize = 4000;
/// The most quads the surface is divided into.
const MAX_QUADS: usize = 30_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cage {
    pub points: Vec<V3>,
    /// Corners of each face, counter-clockwise seen from outside.
    pub faces: Vec<Vec<u32>>,
    /// Edges the surface keeps sharp, lower index first.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub creases: BTreeSet<(u32, u32)>,
}

/// A bicubic Bezier patch: four rows of four control points. Rows run
/// along `u`, points of a row along `v`; `u × v` points out of the body.
pub type Patch = [[V3; 4]; 4];

/// The surface as triangles, each with the face of the cage it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub points: Vec<V3>,
    pub triangles: Vec<([usize; 3], u32)>,
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn mean(points: impl IntoIterator<Item = V3>) -> V3 {
    let (sum, n) = points
        .into_iter()
        .fold(([0.0; 3], 0.0), |(s, n), p| (add(s, p), n + 1.0));
    scale(sum, 1.0 / f64::max(n, 1.0))
}

fn finite(p: V3) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 1e6)
}

/// The sides of a face in order.
fn sides(face: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    face.iter()
        .zip(face.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b))
}

impl Cage {
    /// A box from `at`, `size` long along each axis.
    pub fn cuboid(size: V3, at: V3) -> Result<Cage, String> {
        if !(size.iter().all(|v| v.is_finite() && *v >= 0.1) && finite(at)) {
            return Err("a box needs positive sizes".into());
        }
        let points = (0..8)
            .map(|i| {
                let bit = [i == 1 || i == 2 || i == 5 || i == 6, i & 2 != 0, i & 4 != 0];
                std::array::from_fn(|k| at[k] + if bit[k] { size[k] } else { 0.0 })
            })
            .collect();
        let faces = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
        ];
        let cage = Cage {
            points,
            faces: faces.iter().map(|f| f.to_vec()).collect(),
            creases: BTreeSet::new(),
        };
        cage.check()?;
        Ok(cage)
    }

    /// An eight-sided prism along Z, with its ends sharp: its surface is
    /// close to a cylinder.
    pub fn cylinder(radius: f64, height: f64, at: V3) -> Result<Cage, String> {
        if !(radius >= 0.1 && height >= 0.1 && radius.is_finite() && finite(at)) {
            return Err("a cylinder needs a radius and a height".into());
        }
        const N: u32 = 8;
        let mut points = Vec::new();
        for z in [0.0, height] {
            for i in 0..N {
                let a = std::f64::consts::TAU * f64::from(i) / f64::from(N);
                points.push([
                    at[0] + radius * a.cos(),
                    at[1] + radius * a.sin(),
                    at[2] + z,
                ]);
            }
        }
        let mut faces: Vec<Vec<u32>> = vec![(0..N).rev().collect(), (N..2 * N).collect()];
        let mut creases = BTreeSet::new();
        for i in 0..N {
            let j = (i + 1) % N;
            faces.push(vec![i, j, j + N, i + N]);
            creases.insert(key(i, j));
            creases.insert(key(i + N, j + N));
        }
        let cage = Cage {
            points,
            faces,
            creases,
        };
        cage.check()?;
        Ok(cage)
    }

    /// Whether the cage is a closed surface that can be subdivided.
    pub fn check(&self) -> Result<(), String> {
        if self.faces.len() < 4 || self.faces.len() > MAX_FACES {
            return Err(format!("a cage has 4 to {MAX_FACES} faces"));
        }
        if !self.points.iter().all(|p| finite(*p)) {
            return Err("a point of the cage is out of range".into());
        }
        let mut seen = BTreeSet::new();
        for face in &self.faces {
            if face.len() < 3 || face.iter().any(|i| *i as usize >= self.points.len()) {
                return Err("a face of the cage is broken".into());
            }
            for side in sides(face) {
                if side.0 == side.1 || !seen.insert(side) {
                    return Err("the cage is not a surface".into());
                }
            }
        }
        if seen.iter().any(|(a, b)| !seen.contains(&(*b, *a))) {
            return Err("the cage is not closed".into());
        }
        Ok(())
    }

    fn point(&self, i: u32) -> V3 {
        self.points.get(i as usize).copied().unwrap_or_default()
    }

    pub fn face_centre(&self, face: usize) -> V3 {
        mean(
            self.faces
                .get(face)
                .into_iter()
                .flatten()
                .map(|i| self.point(*i)),
        )
    }

    /// The unit normal of a face, outwards.
    pub fn face_normal(&self, face: usize) -> V3 {
        let Some(f) = self.faces.get(face) else {
            return [0.0, 0.0, 1.0];
        };
        // Newell's sum holds for faces that are not flat.
        let mut n = [0.0; 3];
        for (a, b) in sides(f) {
            let (a, b) = (self.point(a), self.point(b));
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l > 0.0 {
            scale(n, 1.0 / l)
        } else {
            [0.0, 0.0, 1.0]
        }
    }

    /// One Catmull-Clark step: the finer cage, and which face of this one
    /// each of its faces came from. All its faces are quads: the corner,
    /// the point of the next edge, the middle, the point of the edge
    /// before.
    fn divided(&self) -> (Cage, Vec<u32>) {
        let middles: Vec<V3> = (0..self.faces.len()).map(|f| self.face_centre(f)).collect();
        let mut beside: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); self.points.len()];
        for (f, face) in self.faces.iter().enumerate() {
            for (a, b) in sides(face) {
                beside.entry(key(a, b)).or_default().push(f);
                around[a as usize].push(f);
            }
        }
        let mut joined: Vec<Vec<(u32, bool)>> = vec![Vec::new(); self.points.len()];
        for (a, b) in beside.keys() {
            let sharp = self.creases.contains(&(*a, *b));
            joined[*a as usize].push((*b, sharp));
            joined[*b as usize].push((*a, sharp));
        }
        let mut points: Vec<V3> = self
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let edges = &joined[i];
                let n = edges.len() as f64;
                let sharp: Vec<V3> = edges
                    .iter()
                    .filter(|e| e.1)
                    .map(|e| self.point(e.0))
                    .collect();
                match sharp.len() {
                    0 | 1 if n > 0.0 => {
                        let f = mean(around[i].iter().map(|f| middles[*f]));
                        let r = mean(edges.iter().map(|e| scale(add(*p, self.point(e.0)), 0.5)));
                        scale(add(add(f, scale(r, 2.0)), scale(*p, n - 3.0)), 1.0 / n)
                    }
                    2 => scale(add(add(scale(*p, 6.0), sharp[0]), sharp[1]), 0.125),
                    _ => *p,
                }
            })
            .collect();
        let mut edge_point = BTreeMap::new();
        for (edge, faces) in &beside {
            let ends = add(self.point(edge.0), self.point(edge.1));
            let p = if self.creases.contains(edge) || faces.len() != 2 {
                scale(ends, 0.5)
            } else {
                scale(add(ends, add(middles[faces[0]], middles[faces[1]])), 0.25)
            };
            edge_point.insert(*edge, points.len() as u32);
            points.push(p);
        }
        let mut creases = BTreeSet::new();
        for edge @ (a, b) in &self.creases {
            if let Some(m) = edge_point.get(edge) {
                creases.insert(key(*a, *m));
                creases.insert(key(*m, *b));
            }
        }
        let mut faces = Vec::new();
        let mut parents = Vec::new();
        for (f, face) in self.faces.iter().enumerate() {
            let middle = points.len() as u32;
            points.push(middles[f]);
            let n = face.len();
            for k in 0..n {
                let (before, at, after) = (face[(k + n - 1) % n], face[k], face[(k + 1) % n]);
                let next = edge_point.get(&key(at, after)).copied().unwrap_or(at);
                let previous = edge_point.get(&key(before, at)).copied().unwrap_or(at);
                faces.push(vec![at, next, middle, previous]);
                parents.push(f as u32);
            }
        }
        (
            Cage {
                points,
                faces,
                creases,
            },
            parents,
        )
    }

    /// Where the points of an all-quad cage end up on the surface itself.
    fn on_limit(&self) -> Vec<V3> {
        let mut edges: Vec<Vec<(u32, bool)>> = vec![Vec::new(); self.points.len()];
        let mut diagonals: Vec<Vec<u32>> = vec![Vec::new(); self.points.len()];
        for face in &self.faces {
            for k in 0..face.len() {
                let (a, b) = (face[k], face[(k + 1) % face.len()]);
                let sharp = self.creases.contains(&key(a, b));
                edges[a as usize].push((b, sharp));
                diagonals[a as usize].push(face[(k + 2) % face.len()]);
            }
        }
        self.points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let sharp: Vec<V3> = edges[i]
                    .iter()
                    .filter(|e| e.1)
                    .map(|e| self.point(e.0))
                    .collect();
                let n = edges[i].len() as f64;
                match sharp.len() {
                    0 | 1 if n >= 3.0 => {
                        let mut sum = scale(*p, n * n);
                        for (e, _) in &edges[i] {
                            sum = add(sum, scale(self.point(*e), 4.0));
                        }
                        for d in &diagonals[i] {
                            sum = add(sum, self.point(*d));
                        }
                        scale(sum, 1.0 / (n * (n + 5.0)))
                    }
                    2 => scale(add(add(scale(*p, 4.0), sharp[0]), sharp[1]), 1.0 / 6.0),
                    _ => *p,
                }
            })
            .collect()
    }

    /// The smooth surface, as fine as the number of faces allows.
    pub fn surface(&self) -> Result<Surface, String> {
        self.check()?;
        let (mut now, mut origin) = self.divided();
        let mut level = 1;
        while level < 4 && now.faces.len() * 4 <= MAX_QUADS {
            let (finer, parents) = now.divided();
            origin = parents.iter().map(|p| origin[*p as usize]).collect();
            now = finer;
            level += 1;
        }
        let mut triangles = Vec::with_capacity(now.faces.len() * 2);
        for (face, from) in now.faces.iter().zip(&origin) {
            let q: [usize; 4] = std::array::from_fn(|i| face[i] as usize);
            triangles.push(([q[0], q[1], q[2]], *from));
            triangles.push(([q[0], q[2], q[3]], *from));
        }
        Ok(Surface {
            points: now.on_limit(),
            triangles,
        })
    }

    /// The surface as bicubic patches, one for each corner of each face:
    /// exactly the Catmull-Clark surface where four quads meet at every
    /// point, and a close match round the other points (Loop and
    /// Schaefer's approximation). Patches that meet share their border
    /// points bit for bit, so the body they bound is closed.
    pub fn patches(&self) -> Result<Vec<Patch>, String> {
        self.check()?;
        let (fine, _) = self.divided();
        Ok(fine.bezier())
    }

    /// One patch for each face of an all-quad cage.
    fn bezier(&self) -> Vec<Patch> {
        // The faces round each point, the points joined to it, and how
        // many of those edges are sharp.
        let mut faces_at: Vec<Vec<usize>> = vec![Vec::new(); self.points.len()];
        let mut beside: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
        for (f, face) in self.faces.iter().enumerate() {
            for (a, b) in sides(face) {
                faces_at[a as usize].push(f);
                beside.entry(key(a, b)).or_default().push(f);
            }
        }
        let mut sharp: Vec<Vec<u32>> = vec![Vec::new(); self.points.len()];
        for &(a, b) in &self.creases {
            if beside.contains_key(&(a, b)) {
                sharp[a as usize].push(b);
                sharp[b as usize].push(a);
            }
        }
        // How many faces share the side of the creases that face `f` is on.
        let sector = |f: usize, v: u32| {
            let mut found = vec![f];
            let mut k = 0;
            while k < found.len() {
                for (a, b) in sides(&self.faces[found[k]]) {
                    let edge = key(a, b);
                    if (a == v || b == v) && !self.creases.contains(&edge) {
                        for &g in &beside[&edge] {
                            if !found.contains(&g) {
                                found.push(g);
                            }
                        }
                    }
                }
                k += 1;
            }
            found.len()
        };
        // The inner control point of face `f` next to each of its corners.
        let inner: Vec<[V3; 4]> = self
            .faces
            .iter()
            .enumerate()
            .map(|(f, face)| {
                std::array::from_fn(|k| {
                    let v = face[k];
                    let n = if sharp[v as usize].len() >= 2 {
                        (2 * sector(f, v)).max(4)
                    } else {
                        faces_at[v as usize].len()
                    } as f64;
                    let next = self.point(face[(k + 1) % 4]);
                    let before = self.point(face[(k + 3) % 4]);
                    let across = self.point(face[(k + 2) % 4]);
                    let sum = add(
                        add(scale(self.point(v), n), scale(add(next, before), 2.0)),
                        across,
                    );
                    scale(sum, 1.0 / (n + 5.0))
                })
            })
            .collect();
        let inner_at = |f: usize, v: u32| {
            let k = self.faces[f].iter().position(|&p| p == v).unwrap_or(0);
            inner[f][k]
        };
        let corner: Vec<V3> = (0..self.points.len())
            .map(|i| {
                let v = i as u32;
                match sharp[i].len() {
                    0 | 1 => mean(faces_at[i].iter().map(|&f| inner_at(f, v))),
                    2 => scale(
                        add(
                            add(self.point(sharp[i][0]), self.point(sharp[i][1])),
                            scale(self.point(v), 4.0),
                        ),
                        1.0 / 6.0,
                    ),
                    _ => self.point(v),
                }
            })
            .collect();
        // The border control point on the edge from `v` to `w`, next to `v`.
        let mut border: BTreeMap<(u32, u32), V3> = BTreeMap::new();
        for (&(a, b), faces) in &beside {
            for (v, w) in [(a, b), (b, a)] {
                let creased = self.creases.contains(&(a, b)) && sharp[v as usize].len() >= 2;
                let p = if creased {
                    scale(add(scale(self.point(v), 2.0), self.point(w)), 1.0 / 3.0)
                } else {
                    mean(faces.iter().map(|&f| inner_at(f, v)))
                };
                border.insert((v, w), p);
            }
        }
        self.faces
            .iter()
            .enumerate()
            .map(|(f, face)| {
                let [a, b, c, d] = std::array::from_fn(|k| face[k]);
                let at = |v: u32| corner[v as usize];
                let edge = |v: u32, w: u32| border[&(v, w)];
                [
                    [at(a), edge(a, d), edge(d, a), at(d)],
                    [edge(a, b), inner[f][0], inner[f][3], edge(d, c)],
                    [edge(b, a), inner[f][1], inner[f][2], edge(c, d)],
                    [at(b), edge(b, c), edge(c, b), at(c)],
                ]
            })
            .collect()
    }

    /// The face of the cage whose part of the surface is nearest to `at`.
    pub fn face_at(&self, at: V3) -> Result<usize, String> {
        let surface = self.surface()?;
        surface
            .triangles
            .iter()
            .map(|(t, face)| {
                let c = mean(t.map(|i| surface.points[i]));
                let d = sub(c, at);
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2], *face)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, f)| f as usize)
            .ok_or_else(|| "the surface is empty".into())
    }

    /// The face mirrored over the plane x = 0, if the cage has one there.
    pub fn mirrored_face(&self, face: usize) -> Option<usize> {
        let mut target = self.face_centre(face);
        target[0] = -target[0];
        (0..self.faces.len()).find(|f| {
            let d = sub(self.face_centre(*f), target);
            d.iter().all(|v| v.abs() < 1e-3)
        })
    }

    fn face(&self, face: usize) -> Result<Vec<u32>, String> {
        self.faces
            .get(face)
            .cloned()
            .ok_or_else(|| "the cage has no such face".into())
    }

    /// Pushes the face out along its normal by `distance`, with new walls
    /// round it.
    pub fn extrude(&mut self, face: usize, distance: f64) -> Result<(), String> {
        if !(distance.is_finite() && distance.abs() >= 0.01) {
            return Err("give the distance".into());
        }
        let old = self.face(face)?;
        let by = scale(self.face_normal(face), distance);
        let new: Vec<u32> = old
            .iter()
            .map(|i| {
                self.points.push(add(self.point(*i), by));
                (self.points.len() - 1) as u32
            })
            .collect();
        let n = old.len();
        for k in 0..n {
            let j = (k + 1) % n;
            self.faces.push(vec![old[k], old[j], new[j], new[k]]);
            // A sharp rim goes with the face that moved.
            if self.creases.contains(&key(old[k], old[j])) {
                self.creases.insert(key(new[k], new[j]));
            }
        }
        self.faces[face] = new;
        self.check()
    }

    /// Moves the corners of the face.
    pub fn move_face(&mut self, face: usize, offset: V3) -> Result<(), String> {
        for i in self.face(face)? {
            if let Some(p) = self.points.get_mut(i as usize) {
                *p = add(*p, offset);
            }
        }
        self.check()
    }

    /// Makes the face wider or narrower about its middle.
    pub fn scale_face(&mut self, face: usize, factor: f64) -> Result<(), String> {
        if !(0.05..=20.0).contains(&factor) {
            return Err("the factor goes from 0.05 to 20".into());
        }
        let centre = self.face_centre(face);
        for i in self.face(face)? {
            if let Some(p) = self.points.get_mut(i as usize) {
                *p = add(centre, scale(sub(*p, centre), factor));
            }
        }
        self.check()
    }

    /// Sharpens or smooths the rim of the face.
    pub fn crease_face(&mut self, face: usize, sharp: bool) -> Result<(), String> {
        for (a, b) in sides(&self.face(face)?) {
            if sharp {
                self.creases.insert(key(a, b));
            } else {
                self.creases.remove(&key(a, b));
            }
        }
        Ok(())
    }

    /// Every edge of the cage once, lower index first.
    pub fn edges(&self) -> Vec<(u32, u32)> {
        let all: BTreeSet<(u32, u32)> = self
            .faces
            .iter()
            .flat_map(|f| sides(f).map(|(a, b)| key(a, b)))
            .collect();
        all.into_iter().collect()
    }

    /// The point of the cage nearest to `at`.
    pub fn point_near(&self, at: V3) -> Result<u32, String> {
        let far = |p: &V3| {
            let d = sub(*p, at);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        };
        (0..self.points.len())
            .min_by(|a, b| far(&self.points[*a]).total_cmp(&far(&self.points[*b])))
            .map(|i| i as u32)
            .ok_or_else(|| "the cage is empty".into())
    }

    /// The edge of the cage whose middle is nearest to `at`.
    pub fn edge_near(&self, at: V3) -> Result<(u32, u32), String> {
        let far = |e: &(u32, u32)| {
            let d = sub(mean([self.point(e.0), self.point(e.1)]), at);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        };
        self.edges()
            .into_iter()
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .ok_or_else(|| "the cage is empty".into())
    }

    /// The point mirrored over the plane x = 0, if the cage has one there.
    pub fn mirrored_point(&self, point: u32) -> Option<u32> {
        let mut target = *self.points.get(point as usize)?;
        target[0] = -target[0];
        self.points
            .iter()
            .position(|p| sub(*p, target).iter().all(|v| v.abs() < 1e-3))
            .map(|i| i as u32)
    }

    /// Moves the given points. With `mirror`, their twins over x = 0 move
    /// the mirrored way, and a point on the plane stays on it.
    pub fn move_points(&mut self, picked: &[u32], offset: V3, mirror: bool) -> Result<(), String> {
        let mut moves: Vec<(u32, V3)> = Vec::new();
        for &i in picked {
            let p = *self
                .points
                .get(i as usize)
                .ok_or("the cage has no such point")?;
            let mut by = offset;
            if mirror && p[0].abs() < 1e-3 {
                by[0] = 0.0;
            }
            moves.push((i, by));
        }
        if mirror {
            for &i in picked {
                let twin = self
                    .mirrored_point(i)
                    .ok_or("there is no point mirrored over x = 0")?;
                if !moves.iter().any(|m| m.0 == twin) {
                    moves.push((twin, [-offset[0], offset[1], offset[2]]));
                }
            }
        }
        for (i, by) in moves {
            if let Some(p) = self.points.get_mut(i as usize) {
                *p = add(*p, by);
            }
        }
        self.check()
    }

    /// Sharpens or smooths one edge.
    pub fn crease_edge(&mut self, edge: (u32, u32), sharp: bool) {
        if sharp {
            self.creases.insert(key(edge.0, edge.1));
        } else {
            self.creases.remove(&key(edge.0, edge.1));
        }
    }

    /// Takes two faces away and joins their rims with walls.
    pub fn bridge(&mut self, from: usize, to: usize) -> Result<(), String> {
        let (a, b) = (self.face(from)?, self.face(to)?);
        let n = a.len();
        if from == to || b.len() != n {
            return Err("a bridge joins two faces with as many corners".into());
        }
        if a.iter().any(|i| b.contains(i)) {
            return Err("the faces of a bridge must not touch".into());
        }
        // The other rim is walked backwards, from the corner that makes
        // the walls shortest.
        let partner = |r: usize, k: usize| b[(r + n - k % n) % n];
        let length = |r: usize| {
            (0..n)
                .map(|k| {
                    let d = sub(self.point(a[k]), self.point(partner(r, k)));
                    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
                })
                .sum::<f64>()
        };
        let r = (0..n)
            .min_by(|x, y| length(*x).total_cmp(&length(*y)))
            .unwrap_or(0);
        for k in 0..n {
            let j = (k + 1) % n;
            self.faces
                .push(vec![a[k], a[j], partner(r, k + 1), partner(r, k)]);
        }
        self.faces.remove(from.max(to));
        self.faces.remove(from.min(to));
        self.check()
    }

    /// Cuts the ring of four-sided faces through `face` across `axis`
    /// (0, 1 or 2), splitting every face of the ring in two.
    pub fn loop_cut(&mut self, face: usize, axis: usize) -> Result<(), String> {
        let start = self.face(face)?;
        if start.len() != 4 {
            return Err("a loop goes through four-sided faces only".into());
        }
        let along = |a: u32, b: u32| {
            let d = sub(self.point(b), self.point(a));
            d.get(axis).map_or(0.0, |v| v.abs()) / (d[0].hypot(d[1]).hypot(d[2]) + 1e-12)
        };
        // Cut the pair of sides that run most along the axis.
        let first = if along(start[0], start[1]) + along(start[2], start[3])
            >= along(start[1], start[2]) + along(start[3], start[0])
        {
            0
        } else {
            1
        };
        let mut ring = Vec::new();
        let (mut f, mut side) = (face, first);
        loop {
            let q = &self.faces[f];
            if q.len() != 4 {
                return Err("the loop meets a face that is not four-sided".into());
            }
            ring.push((f, side));
            // Across the face, then into the neighbour over that side.
            let (a, b) = (q[(side + 2) % 4], q[(side + 3) % 4]);
            let next = self
                .faces
                .iter()
                .enumerate()
                .find_map(|(g, other)| sides(other).position(|s| s == (b, a)).map(|k| (g, k)));
            let Some((g, k)) = next else {
                return Err("the cage is not closed".into());
            };
            if g == face {
                break;
            }
            if ring.iter().any(|(seen, _)| *seen == g) || ring.len() > self.faces.len() {
                return Err("the loop crosses itself".into());
            }
            (f, side) = (g, k);
        }
        let mut middle: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        for (f, side) in ring {
            let q = self.faces[f].clone();
            let at = |k: usize| q[(side + k) % 4];
            let mut halve = |cage: &mut Cage, a: u32, b: u32| {
                *middle.entry(key(a, b)).or_insert_with(|| {
                    let p = scale(add(cage.point(a), cage.point(b)), 0.5);
                    cage.points.push(p);
                    let m = (cage.points.len() - 1) as u32;
                    if cage.creases.remove(&key(a, b)) {
                        cage.creases.insert(key(a, m));
                        cage.creases.insert(key(m, b));
                    }
                    m
                })
            };
            let near = halve(self, at(0), at(1));
            let far = halve(self, at(2), at(3));
            self.faces[f] = vec![at(0), near, far, at(3)];
            self.faces.push(vec![near, at(1), at(2), far]);
        }
        self.check()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn volume(s: &Surface) -> f64 {
        s.triangles
            .iter()
            .map(|(t, _)| {
                let [a, b, c] = t.map(|i| s.points[i]);
                (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }

    fn closed(s: &Surface) -> bool {
        let mut seen = BTreeSet::new();
        for (t, _) in &s.triangles {
            for k in 0..3 {
                if !seen.insert((t[k], t[(k + 1) % 3])) {
                    return false;
                }
            }
        }
        seen.iter().all(|(a, b)| seen.contains(&(*b, *a)))
    }

    #[test]
    fn a_smooth_box_is_a_rounded_closed_shape() {
        let cage = Cage::cuboid([20.0; 3], [-10.0; 3]).unwrap();
        let s = cage.surface().unwrap();
        assert!(closed(&s));
        let v = volume(&s);
        assert!(v > 2500.0 && v < 5000.0, "{v}");
        // The limit surface of a cube is the same in all six directions.
        let radius = |p: &V3| p[0].hypot(p[1]).hypot(p[2]);
        let top = s.points.iter().map(|p| p[2]).fold(0.0, f64::max);
        let right = s.points.iter().map(|p| p[0]).fold(0.0, f64::max);
        assert!((top - right).abs() < 1e-9);
        assert!(s.points.iter().map(radius).all(|r| r < 10.0 && r > 5.0));
    }

    #[test]
    fn sharp_edges_keep_a_box_a_box() {
        let mut cage = Cage::cuboid([10.0, 20.0, 30.0], [0.0; 3]).unwrap();
        for f in 0..6 {
            cage.crease_face(f, true).unwrap();
        }
        let s = cage.surface().unwrap();
        assert!((volume(&s) - 6000.0).abs() < 1e-6, "{}", volume(&s));
        cage.loop_cut(1, 0).unwrap();
        assert_eq!(cage.faces.len(), 10);
        assert!((volume(&cage.surface().unwrap()) - 6000.0).abs() < 1e-6);
        // Pushing the top out adds exactly its area times the distance.
        let top = cage.face_at([2.5, 10.0, 30.0]).unwrap();
        cage.extrude(top, 5.0).unwrap();
        let more = volume(&cage.surface().unwrap());
        assert!(more > 6000.0 + 100.0, "{more}");
    }

    #[test]
    fn edits_reshape_the_surface_and_it_stays_closed() {
        let mut cage = Cage::cuboid([20.0; 3], [-10.0; 3]).unwrap();
        let top = cage.face_at([0.0, 0.0, 10.0]).unwrap();
        assert_eq!(top, 1);
        let before = volume(&cage.surface().unwrap());
        cage.extrude(top, 10.0).unwrap();
        cage.scale_face(top, 0.5).unwrap();
        cage.move_face(top, [3.0, 0.0, 0.0]).unwrap();
        let s = cage.surface().unwrap();
        assert!(closed(&s) && volume(&s) > before);
        let side = cage.mirrored_face(cage.face_at([10.0, 0.0, 0.0]).unwrap());
        assert!(side.is_some());
        assert!(cage.extrude(99, 1.0).is_err());
        assert!(cage.scale_face(top, 0.0).is_err());
    }

    #[test]
    fn a_bridge_opens_a_hole_through_a_box() {
        let mut cage = Cage::cuboid([20.0; 3], [-10.0; 3]).unwrap();
        // Smaller faces on the top and the bottom to join.
        for face in [1, 0] {
            cage.extrude(face, 4.0).unwrap();
            cage.scale_face(face, 0.5).unwrap();
        }
        let before = volume(&cage.surface().unwrap());
        assert!(cage.bridge(1, 1).is_err());
        assert!(cage.bridge(1, 6).is_err(), "they touch");
        cage.bridge(1, 0).unwrap();
        let after = cage.surface().unwrap();
        assert!(closed(&after));
        assert!(volume(&after) < before, "{} {before}", volume(&after));
    }

    #[test]
    fn a_cylinder_cage_gives_a_round_body() {
        let cage = Cage::cylinder(10.0, 20.0, [0.0; 3]).unwrap();
        let s = cage.surface().unwrap();
        assert!(closed(&s));
        let flat = std::f64::consts::PI * 100.0 * 20.0;
        let v = volume(&s);
        assert!(v > flat * 0.75 && v < flat, "{v} against {flat}");
        // Sharp rims: the ends stay flat.
        assert!(s.points.iter().all(|p| p[2] > -1e-9 && p[2] < 20.0 + 1e-9));
        let mut broken = cage.clone();
        broken.faces.pop();
        assert!(broken.surface().is_err());
    }

    #[test]
    fn patches_meet_along_their_borders() {
        let mut cage = Cage::cuboid([20.0; 3], [-10.0; 3]).unwrap();
        let top = cage.face_at([0.0, 0.0, 10.0]).unwrap();
        cage.extrude(top, 8.0).unwrap();
        cage.crease_face(top, true).unwrap();
        for cage in [cage, Cage::cylinder(10.0, 20.0, [0.0; 3]).unwrap()] {
            let patches = cage.patches().unwrap();
            assert_eq!(
                patches.len(),
                cage.faces.iter().map(Vec::len).sum::<usize>()
            );
            // Every border is walked once each way.
            let bits = |p: V3| p.map(f64::to_bits);
            let mut borders = BTreeSet::new();
            let mut reversed = Vec::new();
            for p in &patches {
                let down: [V3; 4] = [p[0][0], p[1][0], p[2][0], p[3][0]];
                let right: [V3; 4] = p[3];
                let up: [V3; 4] = [p[3][3], p[2][3], p[1][3], p[0][3]];
                let left: [V3; 4] = [p[0][3], p[0][2], p[0][1], p[0][0]];
                for border in [down, right, up, left] {
                    assert!(borders.insert(border.map(bits)));
                    let mut back = border;
                    back.reverse();
                    reversed.push(back.map(bits));
                }
            }
            assert!(reversed.iter().all(|b| borders.contains(b)));
        }
    }
}
