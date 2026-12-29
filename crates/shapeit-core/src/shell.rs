//! Hollowing a body into a shell, and mirroring a body.
//!
//! The kernel has no offset of a whole body, so a shell is made on the
//! body's mesh: every vertex moves to where the planes of its faces meet
//! once each plane is moved inward by the thickness (exact for corners of
//! flat faces, the usual normal offset on curved ones). Faces left open
//! move outward instead, so the cavity cuts through them. The cavity is
//! then subtracted from the body.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use monstertruck_modeling::*;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::body::{Body, Boolean, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::{Facets, MIN_TOLERANCE, RELATIVE_TOLERANCE};
use crate::measure::{fit_triangles, least_direction};
use crate::mesh::Mesh;

/// Normals closer than this (cosine) are one plane at a vertex.
const SAME_PLANE: f64 = 0.9999;

/// A turned over triangle of a round wall with less than this (twice its
/// area, mm²) is a needle, not a fold.
const NEEDLE: f64 = 1e-3;

/// A plane, as a point on it and the normal outwards.
pub(crate) type Plane = ([f64; 3], [f64; 3]);

/// Keeps a vertex near its normal offset where its planes are close to
/// parallel (on curved faces), relative to the squared normals.
const DAMPING: f64 = 1e-4;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Twice the area times the unit normal of triangle `t`.
fn area_normal(points: &[[f64; 3]], t: [u32; 3]) -> [f64; 3] {
    let [a, b, c] = t.map(|i| points[i as usize]);
    cross(sub(b, a), sub(c, a))
}

/// The distance from `p` to triangle `abc`.
fn triangle_distance(p: [f64; 3], [a, b, c]: [[f64; 3]; 3]) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    let nn = dot(n, n);
    if nn > 0.0 {
        let along = dot(sub(p, a), n) / nn;
        let q = [
            p[0] - n[0] * along,
            p[1] - n[1] * along,
            p[2] - n[2] * along,
        ];
        let inside = [(a, b), (b, c), (c, a)]
            .iter()
            .all(|&(u, v)| dot(cross(sub(v, u), sub(q, u)), n) >= 0.0);
        if inside {
            return (along * along * nn).sqrt();
        }
    }
    [(a, b), (b, c), (c, a)]
        .iter()
        .map(|&(u, v)| {
            let d = sub(v, u);
            let s = (dot(sub(p, u), d) / dot(d, d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            let q = [u[0] + d[0] * s, u[1] + d[1] * s, u[2] + d[2] * s];
            dot(sub(p, q), sub(p, q)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// Solves the symmetric 3 × 3 system `m x = r`.
fn solve(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(m);
    if d.abs() < 1e-18 {
        return None;
    }
    let mut out = [0.0; 3];
    for (i, value) in out.iter_mut().enumerate() {
        let mut k = m;
        for row in 0..3 {
            k[row][i] = r[row];
        }
        *value = det(k) / d;
    }
    Some(out)
}

/// A face that lies on a cylinder: a point on the axis and its direction,
/// and whether the body is inside (a pin) or outside (a hole).
struct Round {
    base: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    pin: bool,
}

/// The step of the grid a rolled out wall is laid on, millimetres.
const GRID: f64 = 1e-4;

/// Two directions square to `n` and to each other, `n` towards the eye.
fn across(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let aside = if n[0].abs() < 0.6 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = cross(aside, n);
    let l = dot(u, u).sqrt();
    let u = u.map(|c| c / l);
    (u, cross(n, u))
}

impl Round {
    /// The way out of the body at a point of the face.
    fn facing(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let d = sub(p, self.base);
        let along = dot(d, self.axis);
        let r = [0, 1, 2].map(|i| d[i] - self.axis[i] * along);
        let l = dot(r, r).sqrt();
        let l = if self.pin { l } else { -l };
        (l.abs() > 1e-9).then(|| r.map(|v| v / l))
    }

    /// Where the points stand on the wall rolled out flat and seen from
    /// outside the body. `None` when they go all the way round: there is
    /// nowhere to cut the wall open.
    fn rolled_out(&self, points: &[[f64; 3]]) -> Option<Vec<[f64; 2]>> {
        let (u, v) = across(self.axis);
        let mut out: Vec<[f64; 2]> = (points.iter())
            .map(|p| {
                let d = sub(*p, self.base);
                [dot(d, v).atan2(dot(d, u)), dot(d, self.axis)]
            })
            .collect();
        let mut turns: Vec<f64> = out.iter().map(|p| p[0]).collect();
        turns.sort_by(f64::total_cmp);
        turns.push(turns.first()? + TAU);
        let (gap, from) = (turns.windows(2))
            .map(|w| (w[1] - w[0], w[1]))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        if gap < 0.2 {
            return None;
        }
        // On a grid: the points of a rim are in one line and must not make
        // slivers of their last digits.
        let on_grid = |x: f64| (x / GRID).round() * GRID;
        for p in &mut out {
            let turn = (p[0] - from + GRID).rem_euclid(TAU) * self.radius;
            *p = [on_grid(if self.pin { turn } else { -turn }), on_grid(p[1])];
        }
        Some(out)
    }
}

/// The faces of the mesh that lie on cylinders.
fn round_faces(facets: &Facets) -> BTreeMap<u32, Round> {
    let mut mine: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, face) in facets.faces.iter().enumerate() {
        mine.entry(*face).or_default().push(k);
    }
    let mesh = Mesh {
        positions: (facets.positions.iter())
            .map(|p| p.map(|v| v as f32))
            .collect(),
        indices: facets.triangles.iter().flatten().copied().collect(),
        ..Mesh::default()
    };
    let mut out = BTreeMap::new();
    for (face, mine) in mine {
        // The axis is weighed by area: needles lean every way.
        let normals: Vec<Vector3> = (mine.iter())
            .map(|&k| Vector3::from(area_normal(&facets.positions, facets.triangles[k])))
            .filter(|n| n.magnitude() > 1e-9)
            .map(|n| n / n.magnitude().sqrt())
            .collect();
        let Some(first) = normals.first().map(|n| n.normalize()) else {
            continue;
        };
        if normals
            .iter()
            .all(|n| n.normalize().dot(first) > SAME_PLANE)
        {
            continue;
        }
        let along = least_direction(&normals);
        let Some(c) = fit_triangles(&mesh, mine.iter().copied(), Some(along)) else {
            continue;
        };
        let mut round = Round {
            base: [c.base.x, c.base.y, c.base.z],
            axis: [c.axis.x, c.axis.y, c.axis.z],
            radius: c.radius,
            pin: true,
        };
        let outwards: f64 = (mine.iter())
            .filter_map(|&k| {
                let t = facets.triangles[k];
                let n = area_normal(&facets.positions, t);
                Some(dot(n, round.facing(facets.positions[t[0] as usize])?))
            })
            .sum();
        round.pin = outwards > 0.0;
        out.insert(face, round);
    }
    out
}

/// The triangles of `facets` once its points stand at `moved`. A flat face
/// whose outline still holds may have triangles turned over inside it (the
/// long ones between a hole and a corner): it is laid out anew. `None`
/// when a face is really folded.
fn relaid(
    facets: &Facets,
    normals: &[[f64; 3]],
    round: &BTreeMap<u32, Round>,
    moved: &[[f64; 3]],
) -> Option<(Vec<[u32; 3]>, Vec<u32>)> {
    let mut folded: BTreeMap<u32, Vec<usize>> = (facets.triangles.iter())
        .zip(&facets.faces)
        .zip(normals)
        .filter(|((t, face), n)| {
            let after = area_normal(moved, **t);
            let Some(round) = round.get(face) else {
                return dot(after, **n) <= 0.0;
            };
            // Seen along the way the wall faces; a needle may lean any way.
            let middle = [0, 1, 2].map(|i| {
                t.iter()
                    .map(|&v| facets.positions[v as usize][i])
                    .sum::<f64>()
                    / 3.0
            });
            let facing = round.facing(middle).unwrap_or(**n);
            dot(after, facing) < -NEEDLE
        })
        .map(|((_, face), _)| (*face, Vec::new()))
        .collect();
    let (mut triangles, mut faces) = (Vec::new(), Vec::new());
    for (k, (t, face)) in facets.triangles.iter().zip(&facets.faces).enumerate() {
        match folded.get_mut(face) {
            Some(mine) => mine.push(k),
            None => {
                triangles.push(*t);
                faces.push(*face);
            }
        }
    }
    for (face, mine) in &folded {
        let old: Vec<[u32; 3]> = mine.iter().map(|&k| facets.triangles[k]).collect();
        let new = if let Some(round) = round.get(face) {
            laid_flat(&old, moved, |points| round.rolled_out(points))?
        } else {
            let n = normals[*mine.first()?];
            if mine.iter().any(|&k| dot(normals[k], n) < SAME_PLANE) {
                return None;
            }
            let (u, v) = across(n);
            let flat = |p: &[f64; 3]| [dot(*p, u), dot(*p, v)];
            laid_flat(&old, moved, |points| {
                Some(points.iter().map(flat).collect())
            })?
        };
        faces.resize(faces.len() + new.len(), *face);
        triangles.extend(new);
    }
    Some((triangles, faces))
}

/// Triangles that fill the outline of `old`, with its points where `points`
/// has them; `flat` puts them on a plane, seen from outside the body.
/// Points inside the outline are left out. `None` when it crosses itself.
fn laid_flat(
    old: &[[u32; 3]],
    points: &[[f64; 3]],
    flat: impl Fn(&[[f64; 3]]) -> Option<Vec<[f64; 2]>>,
) -> Option<Vec<[u32; 3]>> {
    let edges: BTreeSet<(u32, u32)> = old
        .iter()
        .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
        .collect();
    // The patch lies to the left of each of these.
    let outline: Vec<(u32, u32)> = (edges.iter().copied())
        .filter(|&(a, b)| !edges.contains(&(b, a)))
        .collect();
    let rim: BTreeSet<u32> = outline.iter().flat_map(|&(a, b)| [a, b]).collect();
    let stand: Vec<[f64; 3]> = rim.iter().map(|&i| points[i as usize]).collect();
    let mut net = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    let (mut place, mut name) = (BTreeMap::new(), BTreeMap::new());
    for (i, [x, y]) in rim.into_iter().zip(flat(&stand)?) {
        let at = net.insert(Point2::new(x, y)).ok()?;
        // Two points in one place: the outline touches itself.
        if name.insert(at, i).is_some() {
            return None;
        }
        place.insert(i, at);
    }
    for (a, b) in &outline {
        let (a, b) = (*place.get(a)?, *place.get(b)?);
        if !net.can_add_constraint(a, b) {
            return None;
        }
        net.add_constraint(a, b);
        // One laid through a third point is no edge of its own.
        net.get_edge_from_neighbors(a, b)?;
    }
    // Inside is what lies to the left of the outline, and all that is
    // reached from there without crossing it.
    let left: BTreeSet<(u32, u32)> = outline.iter().copied().collect();
    let mut state = BTreeMap::new();
    let mut open = Vec::new();
    for face in net.inner_faces() {
        for e in face.adjacent_edges() {
            let ends = (*name.get(&e.from().fix())?, *name.get(&e.to().fix())?);
            let inside = left.contains(&ends);
            if !inside && !left.contains(&(ends.1, ends.0)) {
                continue;
            }
            match state.insert(face.fix(), inside) {
                Some(other) if other != inside => return None,
                Some(_) => {}
                None => open.push(face.fix()),
            }
        }
    }
    while let Some(at) = open.pop() {
        let inside = *state.get(&at)?;
        for e in net.face(at).adjacent_edges() {
            let ends = (*name.get(&e.from().fix())?, *name.get(&e.to().fix())?);
            if left.contains(&ends) || left.contains(&(ends.1, ends.0)) {
                continue;
            }
            let Some(next) = e.rev().face().as_inner() else {
                continue;
            };
            match state.insert(next.fix(), inside) {
                Some(other) if other != inside => return None,
                Some(_) => {}
                None => open.push(next.fix()),
            }
        }
    }
    let mut out = Vec::new();
    for face in net.inner_faces() {
        if state.get(&face.fix()) == Some(&true) {
            let [a, b, c] = face.vertices().map(|p| name.get(&p.fix()).copied());
            out.push([a?, b?, c?]);
        }
    }
    Some(out)
}

impl Body {
    /// The body hollowed to walls `thickness` millimetres thick, measured
    /// inward. The faces nearest `open` (each point within `reach` of a
    /// face) are removed, so the shell is open there. The result is a mesh.
    pub fn shell(&self, open: &[[f64; 3]], thickness: f64, reach: f64) -> Result<Body> {
        if !thickness.is_finite() || thickness <= 0.0 {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the wall thickness must be more than 0",
            ));
        }
        let size = self.size();
        let tolerance = (size * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        // Walls from two sides meet in the middle of the thinnest extent.
        let (min, max) = self.bounding_box();
        let thinnest = (0..3)
            .map(|i| max[i] - min[i])
            .fold(f64::INFINITY, f64::min);
        if 2.0 * thickness >= thinnest {
            return Err(CoreError::new(
                ErrorKind::WallTooThick,
                format!("a wall of {thickness} mm does not fit inside the body"),
            ));
        }
        let before = self.mass_properties(tolerance).volume;
        let facets = self.facets(tolerance)?;
        let points = &facets.positions;
        // The faces to open.
        let mut opened = vec![false; facets.face_count as usize];
        for p in open {
            let nearest = facets
                .triangles
                .iter()
                .zip(&facets.faces)
                .map(|(t, f)| (triangle_distance(*p, t.map(|i| points[i as usize])), *f))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((d, face)) if d <= reach => opened[face as usize] = true,
                _ => {
                    return Err(CoreError::new(
                        ErrorKind::InvalidInput,
                        format!(
                            "no face near ({:.3}; {:.3}; {:.3}) to open",
                            p[0], p[1], p[2]
                        ),
                    ));
                }
            }
        }
        if opened.iter().all(|o| *o) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "every face would be open: nothing is left of the body",
            ));
        }
        // The planes at each vertex: unit normal and how far it moves.
        let mut planes: Vec<Vec<([f64; 3], f64)>> = vec![Vec::new(); points.len()];
        let normals: Vec<[f64; 3]> = facets
            .triangles
            .iter()
            .map(|t| {
                let n = area_normal(points, *t);
                let l = dot(n, n).sqrt().max(f64::MIN_POSITIVE);
                n.map(|v| v / l)
            })
            .collect();
        let through = thickness * 1.5;
        let round = round_faces(&facets);
        for ((t, face), n) in facets.triangles.iter().zip(&facets.faces).zip(&normals) {
            let shift = if opened[*face as usize] {
                through
            } else {
                -thickness
            };
            for &v in t {
                // On a cylinder the facets only come near the way it faces,
                // and the needles at its rim not even that.
                let n = (round.get(face))
                    .and_then(|c| c.facing(points[v as usize]))
                    .unwrap_or(*n);
                let list = &mut planes[v as usize];
                match list.iter_mut().find(|(m, _)| dot(*m, n) > SAME_PLANE) {
                    // An open plane wins over a closed one at its corners.
                    Some(found) => found.1 = found.1.max(shift),
                    None => list.push((n, shift)),
                }
            }
        }
        // On flat faces the corners are exactly where the planes cross; the
        // damping is only for curved ones.
        let flat = self.is_exact() && crate::exchange::all_flat(&facets);
        let damping = if flat { 1e-10 } else { DAMPING };
        let mut moved = points.clone();
        for (v, list) in planes.iter().enumerate() {
            // Least squares of n·(x − p) = shift over the planes, damped.
            let mut m = [[0.0; 3]; 3];
            let mut r = [0.0; 3];
            for (n, shift) in list {
                for i in 0..3 {
                    for j in 0..3 {
                        m[i][j] += n[i] * n[j];
                    }
                    r[i] += n[i] * shift;
                }
            }
            let damping = damping * list.len() as f64;
            for (i, row) in m.iter_mut().enumerate() {
                row[i] += damping;
            }
            let d = solve(m, r).ok_or_else(|| {
                CoreError::new(
                    ErrorKind::InvalidResult,
                    "a corner of the shell has no place",
                )
            })?;
            moved[v] = [
                points[v][0] + d[0],
                points[v][1] + d[1],
                points[v][2] + d[2],
            ];
        }
        // A wall thicker than the body folds the cavity inside out.
        let (triangles, faces) = relaid(&facets, &normals, &round, &moved).ok_or_else(|| {
            CoreError::new(
                ErrorKind::WallTooThick,
                format!("a wall of {thickness} mm does not fit inside the body"),
            )
        })?;
        let cavity = Body {
            shown: Default::default(),
            shape: Shape::Faceted(Facets {
                positions: moved,
                triangles,
                faces,
                face_count: facets.face_count,
            }),
        };
        let shelled = Body {
            shown: Default::default(),
            shape: Shape::Faceted(facets),
        }
        .boolean(Boolean::Difference, &cavity)?;
        let left = shelled.mass_properties(tolerance).volume;
        if left <= 0.0 {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the shell came out empty",
            ));
        }
        if left >= before {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the shell came out larger than the body",
            ));
        }
        Ok(if flat { shelled.sharpened() } else { shelled })
    }

    /// The body reflected in the plane through `origin` with `normal`.
    pub fn mirrored(&self, origin: [f64; 3], normal: [f64; 3]) -> Result<Body> {
        let l = dot(normal, normal).sqrt();
        if !l.is_finite() || l <= 1e-12 || origin.iter().any(|v| !v.is_finite()) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "a mirror needs a point and a direction across it",
            ));
        }
        let n = normal.map(|v| v / l);
        let k = dot(n, origin);
        // p' = p − 2 n (n·p − k)
        let mut m = [[0.0; 4]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().take(3).enumerate() {
                *value = if i == j { 1.0 } else { 0.0 } - 2.0 * n[i] * n[j];
            }
            row[3] = 2.0 * n[i] * k;
        }
        let shape = match &self.shape {
            Shape::Exact(solid) => {
                let matrix = Matrix4::new(
                    m[0][0], m[1][0], m[2][0], 0.0, m[0][1], m[1][1], m[2][1], 0.0, m[0][2],
                    m[1][2], m[2][2], 0.0, m[0][3], m[1][3], m[2][3], 1.0,
                );
                let mut out = builder::transformed(solid, matrix);
                // A reflection turns the faces inside out.
                out.not();
                return Body::checked(out);
            }
            Shape::Faceted(f) => {
                let mut out = f.transformed(m);
                for t in &mut out.triangles {
                    t.swap(1, 2);
                }
                Shape::Faceted(out)
            }
        };
        Ok(Body {
            shape,
            shown: Default::default(),
        })
    }
}

impl Body {
    /// Moves flat faces of the body to other planes, or takes them away,
    /// with the faces round them stretched or shortened to meet: every
    /// corner goes where the planes now meeting there cross. `changes`
    /// gives a point on each face and its new plane (a point and the normal
    /// outwards), or `None` to take the face away. The result is a mesh.
    pub(crate) fn replanned(
        &self,
        changes: &[([f64; 3], Option<Plane>)],
        reach: f64,
    ) -> Result<Body> {
        let failed = |why: &str| CoreError::new(ErrorKind::InvalidResult, why);
        let size = self.size();
        let tolerance = (size * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        let facets = self.facets(tolerance)?;
        let points = &facets.positions;
        let mut changed = std::collections::BTreeMap::new();
        for (at, plane) in changes {
            let nearest = facets
                .triangles
                .iter()
                .zip(&facets.faces)
                .map(|(t, f)| (triangle_distance(*at, t.map(|i| points[i as usize])), *f))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((d, face)) if d <= reach => changed.insert(face, *plane),
                _ => return Err(failed("there is no face at that point")),
            };
        }
        // The planes at each corner, as normal and distance from the origin.
        let mut planes: Vec<Vec<([f64; 3], f64)>> = vec![Vec::new(); points.len()];
        let mut moves = vec![false; points.len()];
        for (t, face) in facets.triangles.iter().zip(&facets.faces) {
            let n = area_normal(points, *t);
            let l = dot(n, n).sqrt();
            if l <= f64::MIN_POSITIVE {
                continue;
            }
            let plane = match changed.get(face) {
                None => Some((n.map(|v| v / l), dot(n, points[t[0] as usize]) / l)),
                Some(Some((q, m))) => Some((*m, dot(*m, *q))),
                Some(None) => None,
            };
            for &v in t {
                if changed.contains_key(face) {
                    moves[v as usize] = true;
                }
                if let Some((n, d)) = plane {
                    let list = &mut planes[v as usize];
                    if !list.iter().any(|(m, _)| dot(*m, n) > SAME_PLANE) {
                        list.push((n, d));
                    }
                }
            }
        }
        // A corner of a face that goes away has lost a plane: it takes the
        // nearest ones of the faces round that face until three cross.
        for (face, _) in changed.iter().filter(|(_, plane)| plane.is_none()) {
            let mine: Vec<usize> = facets
                .triangles
                .iter()
                .zip(&facets.faces)
                .filter(|(_, f)| *f == face)
                .flat_map(|(t, _)| t.map(|v| v as usize))
                .collect();
            let around: Vec<([f64; 3], f64)> =
                mine.iter().flat_map(|&v| planes[v].clone()).collect();
            for &v in &mine {
                let off = |(n, d): &([f64; 3], f64)| (d - dot(*n, points[v])).abs();
                let mut near = around.clone();
                near.sort_by(|a, b| off(a).total_cmp(&off(b)));
                for plane in near {
                    if spans(&planes[v], plane.0) {
                        planes[v].push(plane);
                    }
                }
            }
        }
        let mut moved = points.clone();
        for (v, list) in planes.iter().enumerate() {
            if !moves[v] {
                continue;
            }
            let mut m = [[0.0; 3]; 3];
            let mut r = [0.0; 3];
            for (n, d) in list {
                let off = d - dot(*n, points[v]);
                for i in 0..3 {
                    for j in 0..3 {
                        m[i][j] += n[i] * n[j];
                    }
                    r[i] += n[i] * off;
                }
            }
            for (i, row) in m.iter_mut().enumerate() {
                row[i] += 1e-9;
            }
            let delta = solve(m, r).ok_or_else(|| failed("a corner has no place"))?;
            moved[v] = [0, 1, 2].map(|i| points[v][i] + delta[i]);
        }
        let flat = size * size * 1e-7;
        for (t, face) in facets.triangles.iter().zip(&facets.faces) {
            let (before, after) = (area_normal(points, *t), area_normal(&moved, *t));
            let area = dot(after, after).sqrt();
            match changed.get(face) {
                Some(None) if area > flat => {
                    return Err(failed(
                        "the faces round it do not meet: this face cannot be taken away",
                    ));
                }
                Some(None) => {}
                _ if area > flat && dot(before, after) <= 0.0 => {
                    return Err(failed("the faces would cross each other"));
                }
                _ => {}
            }
        }
        let triangles: Vec<([usize; 3], u32)> = facets
            .triangles
            .iter()
            .zip(&facets.faces)
            .filter(|(_, face)| !matches!(changed.get(face), Some(None)))
            .map(|(t, face)| (t.map(|v| v as usize), *face))
            .collect();
        let flat = self.is_exact() && crate::exchange::all_flat(&facets);
        let body = Body::from_triangles(&moved, &triangles)
            .map_err(|_| failed("the faces round it do not close up"))?;
        Ok(if flat { body.sharpened() } else { body })
    }
}

/// Whether `n` points where no mix of the normals of `planes` does.
fn spans(planes: &[([f64; 3], f64)], n: [f64; 3]) -> bool {
    let mut basis: Vec<[f64; 3]> = Vec::with_capacity(3);
    let rest = |basis: &[[f64; 3]], mut v: [f64; 3]| {
        for b in basis {
            let along = dot(v, *b);
            v = [0, 1, 2].map(|i| v[i] - along * b[i]);
        }
        let l = dot(v, v).sqrt();
        (l > 0.05).then(|| v.map(|x| x / l))
    };
    for (m, _) in planes {
        if let Some(b) = rest(&basis, *m) {
            basis.push(b);
        }
    }
    rest(&basis, n).is_some()
}
