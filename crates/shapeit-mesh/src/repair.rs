//! Repair of a mesh read from a file: welds points that are the same,
//! drops triangles that are degenerate, repeated or too many on one edge,
//! turns triangles so that neighbours agree and shells face out, and fills
//! holes. What it did goes into a [`Report`].

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::linalg::{V3, add, cross, dot, norm, scale, sub, unit};
use crate::{Soup, size};

/// What [`repair`] found and did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Points merged into another at the same place.
    pub welded: usize,
    /// Triangles dropped because two corners were one point.
    pub degenerate: usize,
    /// Triangles dropped because another had the same corners.
    pub duplicates: usize,
    /// Triangles dropped from edges that had more than two.
    pub non_manifold: usize,
    /// Triangles turned to agree with their neighbours or to face out.
    pub flipped: usize,
    /// Holes closed with new triangles.
    pub holes_filled: usize,
    /// Separate closed pieces in the result.
    pub shells: usize,
    /// Pairs of triangles that cut through each other (found, not changed).
    pub self_intersections: usize,
    /// Whether the result is closed and manifold.
    pub closed: bool,
}

impl Report {
    /// Whether the mesh needed nothing.
    pub fn is_clean(&self) -> bool {
        self.welded == 0
            && self.degenerate == 0
            && self.duplicates == 0
            && self.non_manifold == 0
            && self.flipped == 0
            && self.holes_filled == 0
            && self.self_intersections == 0
            && self.closed
    }
}

/// Points closer than this share one, relative to the size of the mesh.
pub const WELD: f64 = 1e-7;
/// The longest hole that is filled, in edges.
pub const MAX_HOLE: usize = 10_000;

/// Repairs `soup`. The result has no unused points.
pub fn repair(soup: &Soup) -> (Soup, Report) {
    let mut report = Report::default();
    let mut soup = weld(soup, &mut report);
    drop_repeats(&mut soup, &mut report);
    drop_non_manifold(&mut soup, &mut report);
    let mut shells = orient(&mut soup, &mut report);
    fill_holes(&mut soup, &mut report);
    if report.holes_filled > 0 {
        shells = components(&soup);
    }
    face_out(&mut soup, &shells, &mut report);
    soup.compact();
    report.shells = components(&soup).len();
    report.self_intersections = crate::deviation::self_intersections(&soup, 1_000_000);
    report.closed = soup.is_closed_manifold();
    (soup, report)
}

fn weld(soup: &Soup, report: &mut Report) -> Soup {
    let tolerance = (size(&soup.points) * WELD).max(1e-12);
    let key = |p: V3| p.map(|v| (v / tolerance).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    let mut points: Vec<V3> = Vec::new();
    let mut map = Vec::with_capacity(soup.points.len());
    for &p in &soup.points {
        if !p.iter().all(|v| v.is_finite()) {
            map.push(u32::MAX);
            continue;
        }
        let k = key(p);
        let mut found = None;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(list) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz])
                        && let Some(&i) = list
                            .iter()
                            .find(|&&i| norm(sub(points[i as usize], p)) <= tolerance)
                    {
                        found = Some(i);
                        break 'search;
                    }
                }
            }
        }
        let i = found.unwrap_or_else(|| {
            let i = points.len() as u32;
            points.push(p);
            grid.entry(k).or_default().push(i);
            i
        });
        if found.is_some() {
            report.welded += 1;
        }
        map.push(i);
    }
    let mut triangles = Vec::with_capacity(soup.triangles.len());
    for t in &soup.triangles {
        let t = t.map(|v| map.get(v as usize).copied().unwrap_or(u32::MAX));
        if t.contains(&u32::MAX) || t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            report.degenerate += 1;
        } else {
            triangles.push(t);
        }
    }
    Soup { points, triangles }
}

fn drop_repeats(soup: &mut Soup, report: &mut Report) {
    let mut seen = HashSet::new();
    let before = soup.triangles.len();
    soup.triangles.retain(|t| {
        let mut k = *t;
        k.sort_unstable();
        seen.insert(k)
    });
    report.duplicates += before - soup.triangles.len();
}

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Keeps the two largest triangles on an edge that has more.
fn drop_non_manifold(soup: &mut Soup, report: &mut Report) {
    loop {
        let mut on: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, t) in soup.triangles.iter().enumerate() {
            for k in 0..3 {
                on.entry(edge_key(t[k], t[(k + 1) % 3]))
                    .or_default()
                    .push(i);
            }
        }
        let mut drop: HashSet<usize> = HashSet::new();
        for list in on.values().filter(|l| l.len() > 2) {
            let mut list = list.clone();
            list.sort_by(|&a, &b| {
                norm(soup.normal(soup.triangles[b]))
                    .total_cmp(&norm(soup.normal(soup.triangles[a])))
            });
            drop.extend(list.into_iter().skip(2));
        }
        if drop.is_empty() {
            return;
        }
        report.non_manifold += drop.len();
        let mut i = 0;
        soup.triangles.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
    }
}

/// Triangles that share an edge, for each triangle.
fn adjacency(soup: &Soup) -> Vec<Vec<usize>> {
    let mut on: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in soup.triangles.iter().enumerate() {
        for k in 0..3 {
            on.entry(edge_key(t[k], t[(k + 1) % 3]))
                .or_default()
                .push(i);
        }
    }
    let mut adj = vec![Vec::new(); soup.triangles.len()];
    for list in on.values() {
        if let [a, b] = list[..] {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    adj
}

/// The triangles of each connected piece.
pub(crate) fn components(soup: &Soup) -> Vec<Vec<usize>> {
    let adj = adjacency(soup);
    let mut seen = vec![false; soup.triangles.len()];
    let mut out = Vec::new();
    for start in 0..soup.triangles.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut piece = vec![start];
        let mut queue = VecDeque::from([start]);
        while let Some(t) = queue.pop_front() {
            for &n in &adj[t] {
                if !seen[n] {
                    seen[n] = true;
                    piece.push(n);
                    queue.push_back(n);
                }
            }
        }
        out.push(piece);
    }
    out
}

/// Whether two triangles go along their shared edge the same way.
fn same_way(a: [u32; 3], b: [u32; 3]) -> bool {
    (0..3).any(|i| {
        let (p, q) = (a[i], a[(i + 1) % 3]);
        (0..3).any(|j| b[j] == p && b[(j + 1) % 3] == q)
    })
}

/// Turns triangles to agree with the first of their piece; returns the
/// pieces.
fn orient(soup: &mut Soup, report: &mut Report) -> Vec<Vec<usize>> {
    let adj = adjacency(soup);
    let mut done = vec![false; soup.triangles.len()];
    let mut pieces = Vec::new();
    for start in 0..soup.triangles.len() {
        if done[start] {
            continue;
        }
        done[start] = true;
        let mut piece = vec![start];
        let mut queue = VecDeque::from([start]);
        while let Some(t) = queue.pop_front() {
            for &n in &adj[t] {
                if done[n] {
                    continue;
                }
                done[n] = true;
                if same_way(soup.triangles[t], soup.triangles[n]) {
                    soup.triangles[n].swap(1, 2);
                    report.flipped += 1;
                }
                piece.push(n);
                queue.push_back(n);
            }
        }
        pieces.push(piece);
    }
    pieces
}

/// Loops of edges that have a triangle on one side only, in the direction
/// the triangles go along them.
fn holes(soup: &Soup) -> Vec<Vec<u32>> {
    let mut directed: HashSet<(u32, u32)> = HashSet::new();
    for t in &soup.triangles {
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut open: Vec<(u32, u32)> = directed
        .iter()
        .filter(|&&(a, b)| !directed.contains(&(b, a)))
        .copied()
        .collect();
    open.sort_unstable();
    for &(a, b) in &open {
        next.entry(a).or_default().push(b);
    }
    let mut used: HashSet<(u32, u32)> = HashSet::new();
    let mut loops = Vec::new();
    for &(a, b) in &open {
        if used.contains(&(a, b)) {
            continue;
        }
        let mut path = vec![a];
        let mut at = (a, b);
        let mut closed = false;
        while path.len() <= MAX_HOLE {
            used.insert(at);
            let (_, to) = at;
            if to == a {
                closed = true;
                break;
            }
            path.push(to);
            let Some(n) = next
                .get(&to)
                .and_then(|l| l.iter().find(|&&n| !used.contains(&(to, n))))
            else {
                break;
            };
            at = (to, *n);
        }
        if closed && path.len() >= 3 {
            loops.push(path);
        }
    }
    loops
}

/// Closes each hole: ear clipping in the plane of the hole, or a fan to a
/// new middle point when that fails.
fn fill_holes(soup: &mut Soup, report: &mut Report) {
    for hole in holes(soup) {
        // The new triangles go along the hole's edges the other way.
        let ring: Vec<u32> = hole.iter().rev().copied().collect();
        let corners: Vec<V3> = ring.iter().map(|&i| soup.points[i as usize]).collect();
        // The hole's normal (Newell) and its plane.
        let mut normal = [0.0; 3];
        for i in 0..corners.len() {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            normal = add(normal, cross(a, b));
        }
        let normal = unit(normal);
        match ear_clip(&corners, normal) {
            Some(tris) => soup
                .triangles
                .extend(tris.into_iter().map(|t| t.map(|k| ring[k]))),
            None => {
                let middle = scale(
                    corners.iter().fold([0.0; 3], |s, &p| add(s, p)),
                    1.0 / corners.len() as f64,
                );
                let m = soup.points.len() as u32;
                soup.points.push(middle);
                for i in 0..ring.len() {
                    soup.triangles
                        .push([m, ring[i], ring[(i + 1) % ring.len()]]);
                }
            }
        }
        report.holes_filled += 1;
    }
}

/// Triangles of a polygon counter-clockwise about `normal`, as indices into
/// it; `None` when it is not simple seen along `normal`.
pub fn ear_clip(corners: &[V3], normal: V3) -> Option<Vec<[usize; 3]>> {
    if norm(normal) == 0.0 {
        return None;
    }
    let u = crate::linalg::perpendicular(normal);
    let v = cross(normal, u);
    let flat: Vec<[f64; 2]> = corners.iter().map(|&p| [dot(p, u), dot(p, v)]).collect();
    let area2 = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut idx: Vec<usize> = (0..flat.len()).collect();
    let mut out = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 {
        guard += 1;
        if guard > flat.len() * flat.len() + 10 {
            return None;
        }
        let n = idx.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            if area2(flat[a], flat[b], flat[c]) <= 0.0 {
                return false;
            }
            !idx.iter().any(|&p| {
                p != a
                    && p != b
                    && p != c
                    && area2(flat[a], flat[b], flat[p]) > 0.0
                    && area2(flat[b], flat[c], flat[p]) > 0.0
                    && area2(flat[c], flat[a], flat[p]) > 0.0
            })
        })?;
        out.push([idx[(ear + n - 1) % n], idx[ear], idx[(ear + 1) % n]]);
        idx.remove(ear);
    }
    out.push([idx[0], idx[1], idx[2]]);
    Some(out)
}

/// Whether `point` is inside the closed piece `piece` of `soup`: a ray
/// along +x crosses it an odd number of times.
fn inside(soup: &Soup, piece: &[usize], point: V3) -> bool {
    // A slightly tilted ray, so it does not run along edges of a box.
    let dir = unit([1.0, 1.234e-3, 2.345e-3]);
    let mut crossings = 0;
    for &t in piece {
        let [a, b, c] = soup.corners(soup.triangles[t]);
        let (e1, e2) = (sub(b, a), sub(c, a));
        let p = cross(dir, e2);
        let det = dot(e1, p);
        if det.abs() < 1e-18 {
            continue;
        }
        let s = sub(point, a);
        let u = dot(s, p) / det;
        let q = cross(s, e1);
        let v = dot(dir, q) / det;
        let t = dot(e2, q) / det;
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0 {
            crossings += 1;
        }
    }
    crossings % 2 == 1
}

/// Turns each closed piece to face out, or in when it is a void inside
/// another piece.
fn face_out(soup: &mut Soup, pieces: &[Vec<usize>], report: &mut Report) {
    let volume = |soup: &Soup, piece: &[usize]| -> f64 {
        piece
            .iter()
            .map(|&t| {
                let [a, b, c] = soup.corners(soup.triangles[t]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    };
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    let sizes: Vec<f64> = pieces.iter().map(|p| volume(soup, p).abs()).collect();
    order.sort_by(|&a, &b| sizes[b].total_cmp(&sizes[a]));
    for (k, &i) in order.iter().enumerate() {
        let piece = &pieces[i];
        let Some(&first) = piece.first() else {
            continue;
        };
        let probe = soup.points[soup.triangles[first][0] as usize];
        let depth = order[..k]
            .iter()
            .filter(|&&j| inside(soup, &pieces[j], probe))
            .count();
        let want_positive = depth % 2 == 0;
        if (volume(soup, piece) > 0.0) != want_positive {
            for &t in piece {
                soup.triangles[t].swap(1, 2);
            }
            report.flipped += piece.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::*;

    /// A cube written the way STL writes it: three points per triangle.
    fn unwelded(s: &Soup) -> Soup {
        let mut points = Vec::new();
        let mut triangles = Vec::new();
        for &t in &s.triangles {
            let base = points.len() as u32;
            points.extend(s.corners(t));
            triangles.push([base, base + 1, base + 2]);
        }
        Soup { points, triangles }
    }

    #[test]
    fn a_clean_mesh_is_left_as_it_is() {
        let (fixed, report) = repair(&cube([0.0; 3], [1.0; 3]));
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(fixed.triangles.len(), 12);
        assert_eq!(report.shells, 1);
    }

    #[test]
    fn stl_points_are_welded() {
        let (fixed, report) = repair(&unwelded(&cube([0.0; 3], [5.0; 3])));
        assert_eq!(fixed.points.len(), 8);
        assert_eq!(report.welded, 36 - 8);
        assert!(report.closed);
    }

    #[test]
    fn flipped_triangles_and_an_inside_out_mesh_are_turned() {
        let mut s = sphere(10.0, 12);
        for t in s.triangles.iter_mut().step_by(5) {
            t.swap(1, 2);
        }
        let (fixed, report) = repair(&s);
        assert!(report.closed && report.flipped > 0);
        assert!(fixed.volume() > 0.0);

        let mut inside_out = cube([0.0; 3], [2.0; 3]);
        for t in &mut inside_out.triangles {
            t.swap(1, 2);
        }
        let (fixed, report) = repair(&inside_out);
        assert!((fixed.volume() - 8.0).abs() < 1e-9 && report.flipped == 12);
    }

    #[test]
    fn holes_are_filled_and_repeats_dropped() {
        let mut s = cylinder(5.0, 10.0, 24);
        // Take away the whole top cap: a hole of 24 edges.
        let top = s.points.len() as u32 - 1;
        s.triangles.retain(|t| !t.contains(&top));
        // And one side triangle, twice repeated elsewhere.
        let extra = s.triangles[0];
        s.triangles.push(extra);
        s.triangles.push([extra[0], extra[0], extra[1]]);
        let (fixed, report) = repair(&s);
        assert_eq!(report.holes_filled, 1);
        assert_eq!(report.duplicates, 1);
        assert_eq!(report.degenerate, 1);
        assert!(report.closed, "{report:?}");
        let area = std::f64::consts::PI * 25.0 * 10.0;
        assert!((fixed.volume() - area).abs() / area < 0.02);
    }

    #[test]
    fn a_void_inside_faces_in() {
        let mut s = cube([0.0; 3], [10.0; 3]);
        let inner = cube([4.0; 3], [6.0; 3]);
        let base = s.points.len() as u32;
        s.points.extend(inner.points);
        s.triangles
            .extend(inner.triangles.iter().map(|t| t.map(|v| v + base)));
        let (fixed, report) = repair(&s);
        assert_eq!(report.shells, 2);
        assert!((fixed.volume() - (1000.0 - 8.0)).abs() < 1e-9);
    }

    #[test]
    fn rubbish_does_not_panic() {
        let s = Soup {
            points: vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]],
            triangles: vec![[0, 1, 7], [1, 1, 1]],
        };
        let (fixed, report) = repair(&s);
        assert!(fixed.triangles.is_empty() && !report.closed);
    }
}
