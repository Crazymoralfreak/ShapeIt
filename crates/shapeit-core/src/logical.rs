//! What the user means by "a face" and "an edge". The kernel cuts a
//! cylinder into halves and a mesh boolean cuts a circle into segments;
//! here the pieces of one surface become one face and the pieces of one
//! line or circle one edge. Each group is named by its lowest piece.

use std::sync::OnceLock;

use std::collections::{BTreeSet, HashMap};

use rustc_hash::FxHashMap;

use crate::measure::{Cylinder, fit_cylinder, one_wall};
use crate::mesh::Mesh;

/// Group of an edge that separates nothing: a seam inside one face.
pub(crate) const SEAM: u32 = u32::MAX;

/// Curved pieces meeting at less than this angle (cos) may be one surface.
const SMOOTH_COS: f64 = 0.906;

/// Flat strips turning less than this from one to the next (cos of 15°),
const STRIP_COS: f64 = 0.965;
/// and at least this many in a row, are a curved surface drawn flat: the
/// wall of a sweep of a smooth curve.
const STRIPS: usize = 4;

type Key = [i64; 3];
/// The faces either side of a triangle edge, each with that triangle's normal.
type Sides = FxHashMap<(Key, Key), Vec<(usize, [f64; 3])>>;

struct Sets(Vec<u32>);

impl Sets {
    fn new(n: usize) -> Sets {
        Sets((0..n as u32).collect())
    }

    fn root(&mut self, i: usize) -> usize {
        let mut i = i;
        while self.0[i] as usize != i {
            self.0[i] = self.0[self.0[i] as usize];
            i = self.0[i] as usize;
        }
        i
    }

    /// The lower root stays the name of the group.
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b) as u32;
    }

    fn roots(mut self) -> Vec<u32> {
        (0..self.0.len()).map(|i| self.root(i) as u32).collect()
    }
}

enum Surface {
    Plane([f64; 3], f64),
    Cylinder(Cylinder),
    Other,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Mesh {
    /// Fills `face_group` and `edge_group` from the triangles and edges.
    pub(crate) fn group(&mut self) {
        if self.positions.is_empty() {
            return;
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in &self.positions {
            for i in 0..3 {
                min[i] = min[i].min(f64::from(p[i]));
                max[i] = max[i].max(f64::from(p[i]));
            }
        }
        let size = (0..3).map(|i| max[i] - min[i]).fold(1e-3, f64::max);
        let cell = size * 2e-5;
        let key = |p: [f32; 3]| -> Key { p.map(|v| (f64::from(v) / cell).round() as i64) };

        // The faces on each side of each triangle edge.
        // A closed mesh has three edges for every two triangles.
        let mut sides = Sides::with_capacity_and_hasher(self.indices.len() / 2, Default::default());
        for (face, &(start, end)) in self.faces.iter().enumerate() {
            for t in start as usize..end as usize {
                let p = [0, 1, 2].map(|k| self.positions[self.indices[t * 3 + k] as usize]);
                let w = p.map(|p| p.map(f64::from));
                let (u, v) = (sub(w[1], w[0]), sub(w[2], w[0]));
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let length = dot(n, n).sqrt();
                let n = n.map(|v| if length > 0.0 { v / length } else { 0.0 });
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let (a, b) = (key(p[a]), key(p[b]));
                    if a != b {
                        sides
                            .entry((a.min(b), a.max(b)))
                            .or_default()
                            .push((face, n));
                    }
                }
            }
        }

        let surfaces: Vec<Surface> = (0..self.faces.len())
            .map(|k| {
                let info = self.face_info(k);
                if info.flat {
                    Surface::Plane(info.normal, dot(info.normal, info.centre))
                } else {
                    fit_cylinder(self, &[k]).map_or(Surface::Other, Surface::Cylinder)
                }
            })
            .collect();
        let mut faces = Sets::new(self.faces.len());
        let mut neighbours: BTreeSet<(usize, usize, bool)> = BTreeSet::new();
        for list in sides.values() {
            // One face may bring the same edge several times: a boolean
            // leaves needles lying along a seam.
            let mut two = list.clone();
            two.sort_by_key(|(face, _)| *face);
            two.dedup_by_key(|(face, _)| *face);
            if let [(a, na), (b, nb)] = two[..] {
                neighbours.insert((a.min(b), a.max(b), dot(na, nb) > SMOOTH_COS));
            }
        }
        for &(a, b, smooth) in &neighbours {
            let one = match (&surfaces[a], &surfaces[b]) {
                (Surface::Plane(n, d), Surface::Plane(m, e)) => {
                    dot(*n, *m) > 1.0 - 1e-6 && (d - e).abs() < size * 1e-4
                }
                (Surface::Cylinder(c), Surface::Cylinder(d)) => {
                    c.same(d) || (smooth && one_wall(self, c, d, [a, b]))
                }
                // A narrow sliver gives its cylinder too roughly to hold
                // the rest of the wall: the two together give it well.
                (Surface::Cylinder(c), Surface::Other) => {
                    c.holds(self, b) || (smooth && fit_cylinder(self, &[a, b]).is_some())
                }
                (Surface::Other, Surface::Cylinder(c)) => {
                    c.holds(self, a) || (smooth && fit_cylinder(self, &[a, b]).is_some())
                }
                (Surface::Other, Surface::Other) => smooth,
                _ => false,
            };
            if one {
                faces.join(a, b);
            }
        }
        // The strips of a smooth curve are one face. Two or three flats
        // at a slight angle are meant to be what they are.
        let turning = |a: usize, b: usize| match (&surfaces[a], &surfaces[b]) {
            (Surface::Plane(n, _), Surface::Plane(m, _)) => {
                let cos = dot(*n, *m);
                cos > STRIP_COS && cos < 1.0 - 1e-6
            }
            _ => false,
        };
        let mut strips = Sets::new(self.faces.len());
        for &(a, b, _) in &neighbours {
            if turning(a, b) {
                strips.join(a, b);
            }
        }
        let strips = strips.roots();
        let mut long = vec![0_usize; self.faces.len()];
        for &root in &strips {
            long[root as usize] += 1;
        }
        let mut curved = BTreeSet::new();
        for &(a, b, _) in &neighbours {
            if turning(a, b) && long[strips[a] as usize] >= STRIPS {
                faces.join(a, b);
                curved.insert(a);
                curved.insert(b);
            }
        }
        self.face_group = faces.roots();
        self.shade(&curved, key);

        // Each edge's faces, then pieces between the same two faces that
        // touch are one edge.
        let mut between: Vec<Option<Vec<u32>>> = Vec::with_capacity(self.edges.len());
        for line in &self.edges {
            let mut found = BTreeSet::new();
            let mut seam = true;
            for w in line.windows(2) {
                let (a, b) = (key(w[0]), key(w[1]));
                if a == b {
                    continue;
                }
                let list = sides.get(&(a.min(b), a.max(b)));
                let here: Vec<u32> = list
                    .map(|l| l.iter().map(|(f, _)| self.face_group[*f]).collect())
                    .unwrap_or_default();
                seam &= here.len() >= 2 && here.iter().all(|&g| g == here[0]);
                found.extend(here);
            }
            between.push((!(seam && found.len() == 1)).then(|| found.into_iter().collect()));
        }
        let mut edges = Sets::new(self.edges.len());
        let mut ends: HashMap<(Key, &[u32]), usize> = HashMap::new();
        for (i, line) in self.edges.iter().enumerate() {
            let Some(pair) = between[i].as_deref().filter(|p| !p.is_empty()) else {
                continue;
            };
            for p in [line.first(), line.last()].into_iter().flatten() {
                match ends.get(&(key(*p), pair)) {
                    Some(&j) => edges.join(i, j),
                    None => {
                        ends.insert((key(*p), pair), i);
                    }
                }
            }
        }
        // A boolean may leave a speck of another face at a rim. The stretch
        // along it is too short to see, and must not break the rim in two.
        let speck = |line: &[[f32; 3]]| {
            line.iter()
                .all(|p| (0..3).all(|k| f64::from((p[k] - line[0][k]).abs()) < cell * 3.0))
        };
        let mut at: HashMap<Key, Vec<usize>> = HashMap::new();
        for (i, line) in self.edges.iter().enumerate() {
            if between[i].as_ref().is_some_and(|p| !p.is_empty()) && !speck(line) {
                for p in [line.first(), line.last()].into_iter().flatten() {
                    at.entry(key(*p)).or_default().push(i);
                }
            }
        }
        for (i, line) in self.edges.iter().enumerate() {
            let (Some(a), Some(b)) = (line.first(), line.last()) else {
                continue;
            };
            if between[i].is_none() || !speck(line) {
                continue;
            }
            let (Some(from), Some(to)) = (at.get(&key(*a)), at.get(&key(*b))) else {
                continue;
            };
            let same = from
                .iter()
                .flat_map(|&x| to.iter().map(move |&y| (x, y)))
                .find(|&(x, y)| x != y && between[x] == between[y]);
            if let Some((x, y)) = same {
                edges.join(i, x);
                edges.join(i, y);
            }
        }
        let mut group = edges.roots();
        for (g, b) in group.iter_mut().zip(&between) {
            if b.is_none() {
                *g = SEAM;
            }
        }
        self.edge_group = group;
        self.members = Members::default();
    }

    /// Smooth shading across the strips of a curved face, its creases
    /// kept.
    fn shade(&mut self, curved: &BTreeSet<usize>, key: impl Fn([f32; 3]) -> Key) {
        let mut sums: FxHashMap<(Key, u32), [f64; 3]> = FxHashMap::default();
        let mut corners = Vec::new();
        for &face in curved {
            let (start, end) = self.faces[face];
            let group = self.face_group[face];
            for t in start as usize..end as usize {
                let at = [0, 1, 2].map(|k| self.indices[t * 3 + k] as usize);
                let w = at.map(|i| self.positions[i].map(f64::from));
                let (u, v) = (sub(w[1], w[0]), sub(w[2], w[0]));
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let length = dot(n, n).sqrt();
                if length <= 0.0 {
                    continue;
                }
                for i in at {
                    let sum = sums.entry((key(self.positions[i]), group)).or_default();
                    *sum = [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]];
                    corners.push((i, group, n.map(|x| x / length)));
                }
            }
        }
        for (i, group, flat) in corners {
            let Some(sum) = sums.get(&(key(self.positions[i]), group)) else {
                continue;
            };
            let length = dot(*sum, *sum).sqrt();
            if length <= 0.0 {
                continue;
            }
            let smooth = sum.map(|x| x / length);
            if dot(smooth, flat) > SMOOTH_COS
                && let Some(normal) = self.normals.get_mut(i)
            {
                *normal = smooth.map(|x| x as f32);
            }
        }
    }

    /// Works out now what is else worked out when first asked for, so that
    /// asking later costs nothing: for a thread the window does not wait on.
    pub fn prepare(&self) {
        self.face_members(0);
        if let Some(first) = self.edge_roots().next() {
            self.edge_members(first);
        }
        self.corners();
        self.along_ray([0.0; 3], [0.0, 0.0, 1.0]);
    }

    /// The face that piece `k` belongs to.
    pub fn face_root(&self, k: usize) -> usize {
        self.face_group.get(k).map_or(k, |&g| g as usize)
    }

    /// The pieces of the face that piece `k` belongs to.
    pub fn face_members(&self, k: usize) -> Vec<usize> {
        if self.face_group.is_empty() {
            return (k < self.faces.len()).then_some(k).into_iter().collect();
        }
        let lists = self
            .members
            .faces
            .get_or_init(|| listed(self.faces.len(), |i| Some(self.face_root(i))));
        lists
            .get(self.face_root(k))
            .map(|list| list.to_vec())
            .unwrap_or_default()
    }

    /// Every face once.
    pub fn face_roots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.faces.len()).filter(|&k| self.face_root(k) == k)
    }

    /// The edge that piece `k` belongs to; `None` for a seam inside a face.
    pub fn edge_root(&self, k: usize) -> Option<usize> {
        match self.edge_group.get(k) {
            Some(&SEAM) => None,
            Some(&g) => Some(g as usize),
            None => (k < self.edges.len()).then_some(k),
        }
    }

    /// The pieces of the edge that piece `k` belongs to.
    pub fn edge_members(&self, k: usize) -> Vec<usize> {
        let Some(root) = self.edge_root(k) else {
            return Vec::new();
        };
        if self.edge_group.is_empty() {
            return vec![root];
        }
        let lists = self
            .members
            .edges
            .get_or_init(|| listed(self.edges.len(), |i| self.edge_root(i)));
        lists
            .get(root)
            .map(|list| list.to_vec())
            .unwrap_or_default()
    }

    /// Every edge once, seams left out.
    pub fn edge_roots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.edges.len()).filter(|&k| self.edge_root(k) == Some(k))
    }

    /// The whole edge `k` as one line, its pieces put end to end.
    pub fn edge_line(&self, k: usize) -> Vec<[f32; 3]> {
        let members = self.edge_members(k);
        join_lines(members.iter().map(|&i| self.edges[i].as_slice()).collect())
    }
}

/// The pieces of each whole face or edge, by the piece that names it:
/// found once, so that going through all of them is not a search of the
/// mesh for each.
#[derive(Clone, Debug, Default)]
pub(crate) struct Members {
    faces: OnceLock<Vec<Vec<usize>>>,
    edges: OnceLock<Vec<Vec<usize>>>,
    pub(crate) corners: OnceLock<Vec<[f32; 3]>>,
    pub(crate) boxes: OnceLock<crate::rays::Boxes>,
}

/// What was looked up is no part of what a mesh is.
impl PartialEq for Members {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

fn listed(count: usize, root: impl Fn(usize) -> Option<usize>) -> Vec<Vec<usize>> {
    let mut lists = vec![Vec::new(); count];
    for i in 0..count {
        if let Some(list) = root(i).and_then(|r| lists.get_mut(r)) {
            list.push(i);
        }
    }
    lists
}

/// Lines that share ends, strung into one. Starts at a loose end if there
/// is one.
fn join_lines(pieces: Vec<&[[f32; 3]]>) -> Vec<[f32; 3]> {
    let near = |a: [f32; 3], b: [f32; 3]| {
        let size = a.iter().fold(1.0_f32, |m, v| m.max(v.abs()));
        (0..3).all(|i| (a[i] - b[i]).abs() <= size * 4e-5)
    };
    let ends: Vec<[[f32; 3]; 2]> = pieces
        .iter()
        .filter_map(|p| Some([*p.first()?, *p.last()?]))
        .collect();
    // A seam is no edge: nothing to join.
    if ends.is_empty() {
        return Vec::new();
    }
    if ends.len() != pieces.len() {
        return pieces.concat();
    }
    let lonely = |i: usize, p: [f32; 3]| {
        !ends
            .iter()
            .enumerate()
            .any(|(j, e)| j != i && e.iter().any(|&q| near(p, q)))
    };
    let start = (0..pieces.len())
        .find_map(|i| {
            if lonely(i, ends[i][0]) {
                Some((i, false))
            } else if lonely(i, ends[i][1]) {
                Some((i, true))
            } else {
                None
            }
        })
        .unwrap_or((0, false));
    let mut used = vec![false; pieces.len()];
    let mut out: Vec<[f32; 3]> = Vec::new();
    let mut next = Some(start);
    while let Some((i, reversed)) = next {
        used[i] = true;
        let skip = usize::from(!out.is_empty());
        if reversed {
            out.extend(pieces[i].iter().rev().skip(skip));
        } else {
            out.extend(pieces[i].iter().skip(skip));
        }
        let Some(&tail) = out.last() else { break };
        next = (0..pieces.len()).filter(|&j| !used[j]).find_map(|j| {
            if near(tail, ends[j][0]) {
                Some((j, false))
            } else if near(tail, ends[j][1]) {
                Some((j, true))
            } else {
                None
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use crate::body::{Body, Boolean, Primitive};
    use crate::measure::{EdgeShape, Element, FaceShape, Measure};
    use crate::mesh::DISPLAY_TOLERANCE;

    fn counts(body: &Body) -> (usize, usize, usize) {
        let mesh = body.mesh(DISPLAY_TOLERANCE);
        (
            mesh.face_roots().count(),
            mesh.edge_roots().count(),
            mesh.corners().len(),
        )
    }

    /// Flat strips side by side, each turned `degrees` from the last.
    fn strips(count: u32, degrees: f64) -> crate::mesh::Mesh {
        let mut mesh = crate::mesh::Mesh::default();
        let mut at = [0.0_f64, 0.0];
        for i in 0..count {
            let angle = (f64::from(i) * degrees).to_radians();
            let next = [at[0] + angle.cos(), at[1] + angle.sin()];
            let base = mesh.positions.len() as u32;
            for (p, y) in [(at, 0.0), (next, 0.0), (next, 1.0), (at, 1.0)] {
                mesh.positions.push([p[0] as f32, y, p[1] as f32]);
                mesh.normals.push([0.0; 3]);
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|k| base + k));
            mesh.faces.push((i * 2, i * 2 + 2));
            at = next;
        }
        mesh
    }

    #[test]
    fn the_strips_of_a_curve_are_one_face_and_two_slight_flats_are_two() {
        let mut curve = strips(8, 6.0);
        curve.group();
        assert_eq!(curve.face_roots().count(), 1);
        // Shaded as one: the shared corner of two strips points between.
        assert_eq!(curve.normals[1], curve.normals[4]);
        let mut roof = strips(2, 6.0);
        roof.group();
        assert_eq!(roof.face_roots().count(), 2);
        let mut hexagon = strips(5, 60.0);
        hexagon.group();
        assert_eq!(hexagon.face_roots().count(), 5);
    }

    #[test]
    fn a_needle_along_a_seam_does_not_split_a_face() {
        // Two halves of a square; the right one also has a triangle with no
        // width lying on the edge they share.
        let mut mesh = crate::mesh::Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [2.0, 0.0, 0.0],
                [2.0, 1.0, 0.0],
                [1.0, 0.5, 0.0],
            ],
            indices: vec![0, 1, 2, 0, 2, 3, 1, 4, 5, 1, 5, 2, 1, 6, 2],
            faces: vec![(0, 2), (2, 5)],
            ..Default::default()
        };
        mesh.group();
        assert_eq!(mesh.face_roots().count(), 1);
    }

    fn cuboid(size: [f64; 3], at: [f64; 3]) -> Body {
        Primitive::Box { size }.build(at).unwrap()
    }

    fn cylinder(radius: f64, height: f64, at: [f64; 3]) -> Body {
        Primitive::Cylinder { radius, height }.build(at).unwrap()
    }

    fn holed() -> Body {
        let cube = cuboid([20.0, 20.0, 20.0], [0.0; 3]);
        let pin = cylinder(4.0, 40.0, [10.0, 10.0, -10.0]);
        cube.boolean(Boolean::Difference, &pin).unwrap()
    }

    #[test]
    fn a_box_keeps_its_six_faces_and_twelve_edges() {
        assert_eq!(counts(&cuboid([10.0, 20.0, 30.0], [0.0; 3])), (6, 12, 8));
    }

    #[test]
    fn a_cylinder_is_three_faces_and_two_circles() {
        assert_eq!(counts(&cylinder(5.0, 10.0, [0.0; 3])), (3, 2, 0));
    }

    #[test]
    fn a_hole_is_one_wall_between_two_circles() {
        let body = holed();
        assert_eq!(counts(&body), (7, 14, 8));
        let mesh = body.mesh(DISPLAY_TOLERANCE);
        let circles = mesh.edge_roots().filter(|&k| mesh.edge_closed(k)).count();
        assert_eq!(circles, 2);
    }

    #[test]
    fn two_boxes_side_by_side_lose_the_line_between_them() {
        let a = cuboid([10.0, 10.0, 10.0], [0.0; 3]);
        let b = cuboid([10.0, 10.0, 10.0], [10.0, 0.0, 0.0]);
        let both = a.boolean(Boolean::Union, &b).unwrap();
        assert_eq!(counts(&both), (6, 12, 8));
    }

    #[test]
    fn the_wall_of_a_hole_is_measured_whole() {
        let body = holed();
        let mesh = body.mesh(DISPLAY_TOLERANCE);
        let wall = mesh
            .face_roots()
            .find(|&k| !mesh.face_info(k).flat)
            .unwrap();
        let measured = body.measure(Element::Face(wall)).unwrap();
        let Measure::Face {
            area,
            shape: FaceShape::Cylinder { radius, height, .. },
            ..
        } = measured.measure
        else {
            panic!("{measured:?}");
        };
        assert!((radius - 4.0).abs() < 0.02, "{radius}");
        assert!((height - 20.0).abs() < 0.02, "{height}");
        assert!((area - 502.65).abs() < 3.0, "{area}");
        let rim = mesh.edge_roots().find(|&k| mesh.edge_closed(k)).unwrap();
        let measured = body.measure(Element::Edge(rim)).unwrap();
        let Measure::Edge {
            length,
            shape: EdgeShape::Circle { radius, .. },
            ..
        } = measured.measure
        else {
            panic!("{measured:?}");
        };
        assert!((radius - 4.0).abs() < 0.02, "{radius}");
        assert!((length - 25.13).abs() < 0.1, "{length}");
    }

    #[test]
    fn a_face_of_a_drilled_cube_is_still_pushed_and_pulled() {
        let body = holed();
        let before = body.mass_properties(0.01).volume;
        let taller = body.push_pull([2.0, 2.0, 20.0], 5.0, 0.1).unwrap();
        let grown = taller.mass_properties(0.01).volume - before;
        let top = 20.0 * 20.0 - std::f64::consts::PI * 16.0;
        assert!((grown - top * 5.0).abs() < top * 0.05, "{grown}");
        let lower = body.push_pull([2.0, 2.0, 20.0], -5.0, 0.1).unwrap();
        let lost = before - lower.mass_properties(0.01).volume;
        assert!((lost - top * 5.0).abs() < top * 0.05, "{lost}");
    }

    #[test]
    fn a_hole_is_moved_resized_and_filled_cleanly() {
        let body = holed();
        let pi = std::f64::consts::PI;
        let volume = |b: &Body| b.mass_properties(0.005).volume;
        let wall = [14.0, 10.0, 10.0];

        let moved = body.move_hole(wall, [3.0, 0.0, 5.0], 0.1).unwrap();
        assert_eq!(counts(&moved), (7, 14, 8));
        assert!(moved.is_exact());
        assert!((volume(&moved) - (8000.0 - pi * 16.0 * 20.0)).abs() < 3.0);
        assert!((moved.face_near([17.0, 10.0, 10.0]).unwrap().1) < 0.1);

        let wide = body.offset_faces(&[wall], -1.0, 0.1).unwrap();
        assert_eq!(counts(&wide), (7, 14, 8));
        assert!((volume(&wide) - (8000.0 - pi * 25.0 * 20.0)).abs() < 4.0);

        let filled = body.delete_faces(&[wall], 0.1).unwrap();
        assert_eq!(counts(&filled), (6, 12, 8));
        assert!((volume(&filled) - 8000.0).abs() < 1e-3);
    }

    /// A drilled blind hole goes with its point, on an exact body and on a
    /// mesh one, and nothing of it stays inside where it was.
    #[test]
    fn a_drilled_hole_is_moved_with_its_point() {
        let cube = cuboid([200.0, 20.0, 20.0], [0.0; 3]);
        let hole = crate::hole::Hole {
            diameter: 8.0,
            depth: Some(10.0),
            flat: false,
            head: None,
        };
        let drilled = cube.hole([10.0, 10.0, 20.0], &hole, 0.1).unwrap();
        let meshed = Body {
            shown: Default::default(),
            shape: crate::body::Shape::Faceted(drilled.facets(0.01).unwrap()),
        };
        for body in [drilled, meshed] {
            let volume = |b: &Body| b.mass_properties(0.005).volume;
            let before = volume(&body);
            assert!(80_000.0 - before > std::f64::consts::PI * 16.0 * 10.0 + 30.0);
            let moved = body.move_hole([14.0, 10.0, 15.0], [25.0, 0.0, 0.0], 0.1);
            let moved = moved.unwrap();
            assert!((volume(&moved) - before).abs() < 3.0, "{}", volume(&moved));
            assert_eq!(counts(&moved).0, counts(&body).0);
            assert_eq!(moved.is_exact(), body.is_exact());
            // It is a hole still, and can be taken on.
            let back = moved.move_hole([39.0, 10.0, 15.0], [-25.0, 0.0, 0.0], 0.1);
            assert!((volume(&back.unwrap()) - before).abs() < 3.0);
            let filled = moved.delete_faces(&[[39.0, 10.0, 15.0]], 0.1).unwrap();
            assert!((volume(&filled) - 80_000.0).abs() < 1e-2);
            assert_eq!(counts(&filled).0, 6);
        }
    }

    #[test]
    fn a_hole_crossed_by_another_leaves_no_outline_when_moved() {
        let cube = cuboid([60.0, 20.0, 20.0], [0.0; 3]);
        let down = cylinder(4.0, 20.0, [10.0, 10.0, 6.0]);
        let across = cylinder(2.0, 40.0, [0.0; 3])
            .rotated([0.0; 3], [1.0, 0.0, 0.0], 90.0)
            .unwrap()
            .translated([10.0, 30.0, 12.0]);
        let drilled = cube.boolean(Boolean::Difference, &down).unwrap();
        let drilled = drilled.boolean(Boolean::Difference, &across).unwrap();
        let meshed = Body {
            shown: Default::default(),
            shape: crate::body::Shape::Faceted(drilled.facets(0.01).unwrap()),
        };
        // Nothing but the ends of the narrow hole is left empty.
        let filled = meshed.delete_faces(&[[14.0, 10.0, 18.0]], 0.1).unwrap();
        let left = 24_000.0 - filled.mass_properties(0.005).volume;
        assert!((130.0..160.0).contains(&left), "{left}");
        let moved = meshed.move_hole([14.0, 10.0, 18.0], [25.0, 0.0, 0.0], 0.1);
        let mesh = moved.unwrap().mesh(DISPLAY_TOLERANCE);
        // On the top: the four sides and the rim of the hole.
        let on_top = |k: &usize| {
            mesh.edge_line(*k)
                .iter()
                .all(|p| (p[2] - 20.0).abs() < 1e-3)
        };
        assert_eq!(mesh.edge_roots().filter(on_top).count(), 5);
    }

    #[test]
    fn a_hole_run_into_a_channel_beside_it_is_moved_without_a_trace() {
        let cube = cuboid([60.0, 40.0, 40.0], [0.0; 3]);
        let lying = |radius: f64, height: f64, at: [f64; 3]| {
            cylinder(radius, height, [0.0; 3])
                .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
                .unwrap()
                .translated(at)
        };
        let channel = lying(6.0, 100.0, [-20.0, 19.0, 20.0]);
        let body = cube.boolean(Boolean::Difference, &channel).unwrap();
        let body = Body {
            shown: Default::default(),
            shape: crate::body::Shape::Faceted(body.facets(0.01).unwrap()),
        };
        let hole = lying(6.0, 25.0, [-10.0, 22.0, 20.0]);
        let body = body.boolean(Boolean::Difference, &hole).unwrap();
        let moved = body.move_hole([5.0, 28.0, 20.0], [0.0, -3.0, 0.0], 0.1);
        let mesh = moved.unwrap().mesh(DISPLAY_TOLERANCE);
        let near = |k: &usize| {
            let line = mesh.edge_line(*k);
            line.iter()
                .all(|p| p[0] < 1.0 && (p[1] - 20.0).hypot(p[2] - 20.0) < 12.0)
        };
        assert_eq!(mesh.edge_roots().filter(near).count(), 1);
    }

    #[test]
    fn a_sleeve_put_on_a_bored_end_stays_closed() {
        // The bores meet in one circle, divided at other places on each.
        let bored = |height: f64, turn: f64| {
            let rod = cylinder(20.0, height, [0.0; 3]);
            let bore = cylinder(7.25, height + 2.0, [0.0, 0.0, -1.0]);
            (rod.boolean(Boolean::Difference, &bore).unwrap())
                .rotated([0.0; 3], [0.0, 0.0, 1.0], turn)
                .unwrap()
        };
        let nose = bored(40.0, 30.0);
        let sleeve = bored(20.0, 0.0).translated([0.0, 0.0, 40.0]);
        let whole = nose.boolean(Boolean::Union, &sleeve).unwrap();
        for tolerance in [0.2, 0.05, 0.01] {
            whole.facets(tolerance).unwrap();
        }
        let volume = std::f64::consts::PI * (400.0 - 7.25 * 7.25) * 60.0;
        let found = whole.mass_properties(0.005).volume;
        assert!((found - volume).abs() < 2e-3 * volume, "{found} {volume}");
    }

    #[test]
    fn small_holes_through_the_wall_of_a_tube_leave_it_closed() {
        let tube = cylinder(9.5, 100.0, [0.0; 3])
            .boolean(Boolean::Difference, &cylinder(6.0, 102.0, [0.0, 0.0, -1.0]))
            .unwrap();
        let mut drilled = tube;
        for z in [20.0, 50.0, 80.0] {
            let pin = cylinder(1.5, 20.0, [0.0; 3])
                .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
                .unwrap()
                .translated([0.0, 0.0, z]);
            drilled = drilled.boolean(Boolean::Difference, &pin).unwrap();
        }
        for tolerance in [0.2, 0.05, 0.02, 0.01] {
            drilled.facets(tolerance).unwrap();
        }
    }

    #[test]
    fn a_blind_hole_is_moved_and_filled() {
        let cube = cuboid([20.0, 20.0, 20.0], [0.0; 3]);
        let pin = cylinder(4.0, 20.0, [10.0, 10.0, 12.0]);
        let body = cube.boolean(Boolean::Difference, &pin).unwrap();
        let wall = [14.0, 10.0, 16.0];
        let moved = body.move_hole(wall, [-3.0, 0.0, 0.0], 0.1).unwrap();
        let hole = std::f64::consts::PI * 16.0 * 8.0;
        assert!((moved.mass_properties(0.005).volume - (8000.0 - hole)).abs() < 3.0);
        assert_eq!(counts(&moved).0, 8);
        let filled = body.delete_faces(&[wall], 0.1).unwrap();
        assert!((filled.mass_properties(0.005).volume - 8000.0).abs() < 1e-3);
    }
}
