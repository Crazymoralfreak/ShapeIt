//! Uniting bodies that only touch, a flat face of one lying wholly inside a
//! flat face of the other: a journal on a web, a boss on a plate. The
//! kernel needs surfaces that cross and falls back to a mesh; none is
//! needed here. The wider face gets the outline of the other as a hole, and
//! the other face goes.

use monstertruck_modeling::*;
use monstertruck_topology::compress::{CompressedEdge, CompressedEdgeIndex, CompressedShell};

use crate::body::{Body, Shape};
use crate::facets::Facets;

/// A flat face: where it is and which way is out.
pub(crate) struct Flat {
    pub(crate) origin: Point3,
    pub(crate) normal: Vector3,
    /// Two directions of the plane.
    pub(crate) u: Vector3,
    pub(crate) v: Vector3,
    /// Its outlines as points of the plane, the outer one first.
    pub(crate) wires: Vec<Vec<[f64; 2]>>,
}

pub(crate) fn samples(wire: &Wire) -> Vec<Point3> {
    let mut points = Vec::new();
    for edge in wire.edge_iter() {
        let curve = edge.oriented_curve();
        let (a, b) = curve.range_tuple();
        points.extend((0..32).map(|k| curve.subs(a + (b - a) * f64::from(k) / 32.0)));
    }
    points
}

fn area(polygon: &[[f64; 2]]) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (p, q) = (polygon[i], polygon[(i + 1) % n]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum::<f64>()
        / 2.0
}

pub(crate) fn flat(face: &Face) -> Option<Flat> {
    let Surface::Plane(plane) = face.surface() else {
        return None;
    };
    let normal = if face.orientation() {
        plane.normal()
    } else {
        -plane.normal()
    };
    let wires: Vec<Vec<Point3>> = face.boundaries().iter().map(samples).collect();
    let origin = *wires.first()?.first()?;
    let other = if normal.x.abs() < 0.9 {
        Vector3::unit_x()
    } else {
        Vector3::unit_y()
    };
    let u = (other - normal * other.dot(normal)).normalize();
    let v = normal.cross(u);
    let mut wires: Vec<Vec<[f64; 2]>> = wires
        .into_iter()
        .map(|w| {
            w.into_iter()
                .map(|p| [(p - origin).dot(u), (p - origin).dot(v)])
                .collect()
        })
        .collect();
    wires.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
    Some(Flat {
        origin,
        normal,
        u,
        v,
        wires,
    })
}

pub(crate) fn inside(polygon: &[[f64; 2]], p: [f64; 2]) -> bool {
    let n = polygon.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            inside = !inside;
        }
    }
    inside
}

/// The distance from `p` to the outline.
pub(crate) fn clear(polygon: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            let ab = [b[0] - a[0], b[1] - a[1]];
            let length = ab[0] * ab[0] + ab[1] * ab[1];
            let t = if length > 0.0 {
                (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (p[0] - a[0] - ab[0] * t).hypot(p[1] - a[1] - ab[1] * t)
        })
        .fold(f64::INFINITY, f64::min)
}

impl Flat {
    /// Points all over the face, `by` above it.
    fn over(&self, by: f64) -> Vec<[f64; 3]> {
        const GRID: u32 = 12;
        let Some(outline) = self.wires.first() else {
            return Vec::new();
        };
        let span = |k: usize| {
            let of = outline.iter().map(|p| p[k]);
            of.fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| {
                (a.0.min(x), a.1.max(x))
            })
        };
        let (x, y) = (span(0), span(1));
        let at = |k: u32, (low, high): (f64, f64)| {
            low + (high - low) * (f64::from(k) + 0.5) / f64::from(GRID)
        };
        (0..GRID * GRID)
            .map(|k| [at(k % GRID, x), at(k / GRID, y)])
            .filter(|p| inside(outline, *p))
            .map(|p| (self.origin + self.u * p[0] + self.v * p[1] + self.normal * by).into())
            .collect()
    }

    /// Whether the whole of `small`, a face of one outline lying in the same
    /// plane, is within this face, clear of its outlines and holes.
    pub(crate) fn holds(&self, small: &Flat, margin: f64) -> bool {
        let [outline] = small.wires.as_slice() else {
            return false;
        };
        let here: Vec<[f64; 2]> = outline
            .iter()
            .map(|p| {
                let at = small.origin + small.u * p[0] + small.v * p[1] - self.origin;
                [at.dot(self.u), at.dot(self.v)]
            })
            .collect();
        let within = |p: [f64; 2]| {
            self.wires
                .iter()
                .enumerate()
                .all(|(k, w)| inside(w, p) == (k == 0) && clear(w, p) > margin)
        };
        here.iter().all(|&p| within(p))
            // No hole of this face sits within the small one.
            && self.wires.iter().skip(1).all(|hole| {
                hole.iter().all(|&p| !inside(&here, p))
            })
    }
}

/// The boxes of the separate shells of a solid, from their meshes.
fn boxes(solid: &Solid) -> Option<Vec<([f64; 3], [f64; 3])>> {
    solid
        .boundaries()
        .iter()
        .map(|shell| {
            let one = Body::checked(Solid::new(vec![shell.clone()])).ok()?;
            let m = one.mass_properties(0.1);
            Some((m.min, m.max))
        })
        .collect()
}

/// `solid` with every flat face that is kept as some other surface kept as
/// a plane. A line turned about an axis square to it sweeps a flat ring,
/// and the kernel cuts and joins that far better when it knows.
pub(crate) fn with_planes(solid: &Solid) -> Option<Solid> {
    let mut packed = solid.compress();
    let faces = packed.boundaries.iter_mut().flat_map(|s| &mut s.faces);
    for face in faces {
        if let Some(plane) = plane_of(&face.surface) {
            face.surface = Surface::Plane(plane);
        }
    }
    Solid::extract(packed).ok()
}

/// The plane `surface` lies in all over, looking the way it does.
fn plane_of(surface: &Surface) -> Option<Plane> {
    const GRID: u32 = 6;
    if matches!(surface, Surface::Plane(_)) {
        return None;
    }
    let (Some((u0, u1)), Some((v0, v1))) = surface.try_range_tuple() else {
        return None;
    };
    let at = |i: u32, j: u32| {
        let t = |k: u32, a: f64, b: f64| a + (b - a) * f64::from(k) / f64::from(GRID);
        (t(i, u0, u1), t(j, v0, v1))
    };
    let (u, v) = at(GRID / 2, GRID / 2);
    let (origin, normal) = (surface.subs(u, v), surface.normal(u, v));
    if normal.magnitude2().is_nan() || normal.magnitude2() < 0.5 {
        return None;
    }
    let mut size: f64 = 0.0;
    let mut off: f64 = 0.0;
    for k in 0..(GRID + 1).pow(2) {
        let (u, v) = at(k % (GRID + 1), k / (GRID + 1));
        let d = surface.subs(u, v) - origin;
        size = size.max(d.magnitude());
        off = off.max(d.dot(normal).abs());
    }
    if off > size * 1e-10 {
        return None;
    }
    let other = if normal.x.abs() < 0.9 {
        Vector3::unit_x()
    } else {
        Vector3::unit_y()
    };
    let x = (other - normal * other.dot(normal)).normalize() * size;
    let plane = Plane::new(origin, origin + x, origin + normal.cross(x));
    Some(plane)
}

type Packed = CompressedShell<Point3, Curve, Surface>;

/// Every edge of `shell` a vertex of `at` lies within is cut there.
fn cut_at(shell: &mut Packed, wire: &[usize], at: &[Point3], near: f64) {
    let mut open: Vec<usize> = wire.to_vec();
    while let Some(k) = open.pop() {
        let edge = &shell.edges[k];
        let ends = [edge.vertices.0, edge.vertices.1].map(|v| shell.vertices[v]);
        let Some((t, p)) = at
            .iter()
            .filter(|p| ends.iter().all(|e| e.distance(**p) > near))
            .find_map(|p| {
                let (t, d) = nearest(&edge.curve, *p);
                (d <= near).then_some((t, *p))
            })
        else {
            continue;
        };
        let last = edge.vertices.1;
        shell.vertices.push(p);
        let middle = shell.vertices.len() - 1;
        let later = shell.edges[k].curve.cut(t);
        shell.edges[k].vertices.1 = middle;
        shell.edges.push(CompressedEdge {
            vertices: (middle, last),
            curve: later,
        });
        let new = shell.edges.len() - 1;
        for wire in shell.faces.iter_mut().flat_map(|f| &mut f.boundaries) {
            if let Some(i) = wire.iter().position(|e| e.index == k) {
                let part = CompressedEdgeIndex {
                    index: new,
                    orientation: wire[i].orientation,
                };
                let after = usize::from(part.orientation);
                wire.insert(i + after, part);
            }
        }
        open.extend([k, new]);
    }
}

/// The parameter of the point of `curve` nearest to `p`, and how far it is.
fn nearest(curve: &Curve, p: Point3) -> (f64, f64) {
    const PIECES: u32 = 64;
    let (a, b) = curve.range_tuple();
    let step = (b - a) / f64::from(PIECES);
    let far = |t: f64| curve.subs(t).distance(p);
    let best = (0..=PIECES)
        .map(|k| a + step * f64::from(k))
        .min_by(|x, y| far(*x).total_cmp(&far(*y)))
        .unwrap_or(a);
    let (mut low, mut high) = ((best - step).max(a), (best + step).min(b));
    for _ in 0..80 {
        let third = (high - low) / 3.0;
        if far(low + third) < far(high - third) {
            high -= third;
        } else {
            low += third;
        }
    }
    let t = f64::midpoint(low, high);
    (t, far(t))
}

/// `small` stood on a face of `big` around holes that go on through both: a
/// longer end on a hollow shaft. The holes' rims are one and the same line,
/// though each body cuts it into edges in its own places.
fn seated_round_a_hole(big: &Solid, small: &Solid, near: f64) -> Option<Body> {
    let near = near.max(1e-6);
    for (m, wide) in big.boundaries().iter().enumerate() {
        for (n, narrow) in small.boundaries().iter().enumerate() {
            // The hollow flat faces of one body are few.
            let hollow = |shell: &Shell| -> Vec<(usize, Flat)> {
                shell
                    .face_iter()
                    .enumerate()
                    .filter(|(_, f)| f.boundaries().len() > 1)
                    .filter_map(|(k, f)| Some((k, flat(f)?)))
                    .collect()
            };
            let ends = hollow(narrow);
            for (i, mine) in hollow(wide) {
                for (j, theirs) in &ends {
                    if mine.normal.dot(theirs.normal) > -1.0 + 1e-9
                        || (theirs.origin - mine.origin).dot(mine.normal).abs() > near
                    {
                        continue;
                    }
                    let Some(shell) = joined(wide, i, narrow, *j, near) else {
                        continue;
                    };
                    let mut shells = vec![shell];
                    let rest = |s: &Solid, but: usize| {
                        let shells = s.boundaries().iter().enumerate();
                        let kept: Vec<Shell> = shells
                            .filter(|(k, _)| *k != but)
                            .map(|(_, s)| s.clone())
                            .collect();
                        kept
                    };
                    shells.extend(rest(big, m));
                    shells.extend(rest(small, n));
                    if let Ok(body) = Body::checked(Solid::new(shells)) {
                        return Some(body);
                    }
                }
            }
        }
    }
    None
}

/// The shells `wide` and `narrow` as one, face `j` of the second standing on
/// face `i` of the first with every hole of it over a hole there.
fn joined(wide: &Shell, i: usize, narrow: &Shell, j: usize, near: f64) -> Option<Shell> {
    let (mut a, mut b): (Packed, Packed) = (wide.compress(), narrow.compress());
    let corners = |shell: &Packed, wire: &[CompressedEdgeIndex]| -> Vec<Point3> {
        wire.iter()
            .flat_map(|e| <[usize; 2]>::from(shell.edges[e.index].vertices))
            .map(|v| shell.vertices[v])
            .collect()
    };
    let edges = |wire: &[CompressedEdgeIndex]| wire.iter().map(|e| e.index).collect::<Vec<_>>();
    // The wires that lie on one another, cut in the same places.
    let on = |shell: &Packed, wire: &[CompressedEdgeIndex], p: Point3| {
        wire.iter()
            .any(|e| nearest(&shell.edges[e.index].curve, p).1 <= near)
    };
    let mut pairs = Vec::new();
    for (y, theirs) in b.faces[j].boundaries.iter().enumerate() {
        let points = corners(&b, theirs);
        let x = a.faces[i]
            .boundaries
            .iter()
            .position(|w| points.iter().all(|p| on(&a, w, *p)));
        if let Some(x) = x {
            pairs.push((x, y));
        }
    }
    // All but the outer one of theirs, over holes of ours.
    let outer = |shell: &Shell, k: usize| {
        let polygons: Vec<f64> = shell
            .face_iter()
            .nth(k)?
            .boundaries()
            .iter()
            .map(|w| {
                let p = samples(w);
                let (mut low, mut high) = (*p.first()?, *p.first()?);
                for q in &p {
                    for c in 0..3 {
                        low[c] = low[c].min(q[c]);
                        high[c] = high[c].max(q[c]);
                    }
                }
                Some(low.distance(high))
            })
            .collect::<Option<_>>()?;
        (0..polygons.len()).max_by(|x, y| polygons[*x].total_cmp(&polygons[*y]))
    };
    let (rim, edge_of_ours) = (outer(narrow, j)?, outer(wide, i)?);
    if pairs.len() + 1 != b.faces[j].boundaries.len()
        || pairs.iter().any(|(x, y)| *y == rim || *x == edge_of_ours)
    {
        return None;
    }
    // Their rim within our face, clear of its outline and of other holes.
    let mine = flat(wide.face_iter().nth(i)?)?;
    let here = |shell: &Packed, wire: &[CompressedEdgeIndex]| -> Vec<[f64; 2]> {
        wire.iter()
            .flat_map(|e| {
                let curve = &shell.edges[e.index].curve;
                let (from, to) = curve.range_tuple();
                let line: Vec<Point3> = (0..32)
                    .map(|k| {
                        let t = f64::from(k) / 32.0;
                        let t = if e.orientation { t } else { 1.0 - t };
                        curve.subs(from + (to - from) * t)
                    })
                    .collect();
                line
            })
            .map(|p| {
                let at = p - mine.origin;
                [at.dot(mine.u), at.dot(mine.v)]
            })
            .collect()
    };
    let outline = here(&b, &b.faces[j].boundaries[rim]);
    for (x, wire) in a.faces[i].boundaries.iter().enumerate() {
        let wire = here(&a, wire);
        let paired = pairs.iter().any(|p| p.0 == x);
        let apart = outline
            .iter()
            .all(|p| clear(&wire, *p) > near && inside(&wire, *p) == (x == edge_of_ours));
        let covers = x != edge_of_ours && wire.iter().any(|p| inside(&outline, *p));
        if !apart || covers != paired {
            return None;
        }
    }

    for &(x, y) in &pairs {
        let (ours, others) = (
            a.faces[i].boundaries[x].clone(),
            b.faces[j].boundaries[y].clone(),
        );
        let (p, q) = (corners(&a, &ours), corners(&b, &others));
        cut_at(&mut a, &edges(&ours), &q, near);
        cut_at(&mut b, &edges(&others), &p, near);
    }
    // Their points and edges on ours, the rest after ours.
    let mut point: Vec<Option<usize>> = vec![None; b.vertices.len()];
    let mut line: Vec<Option<(usize, bool)>> = vec![None; b.edges.len()];
    for &(x, y) in &pairs {
        for e in &b.faces[j].boundaries[y] {
            let edge = &b.edges[e.index];
            let ends = [edge.vertices.0, edge.vertices.1].map(|v| b.vertices[v]);
            let (from, to) = edge.curve.range_tuple();
            let middle = edge.curve.subs(f64::midpoint(from, to));
            let (k, same) = a.faces[i].boundaries[x].iter().find_map(|o| {
                let our = &a.edges[o.index];
                let at = [our.vertices.0, our.vertices.1].map(|v| a.vertices[v]);
                let meets = |p: usize, q: usize| {
                    at[0].distance(ends[p]) <= 2.0 * near && at[1].distance(ends[q]) <= 2.0 * near
                };
                let same = meets(0, 1);
                ((same || meets(1, 0)) && nearest(&our.curve, middle).1 <= near)
                    .then_some((o.index, same))
            })?;
            line[e.index] = Some((k, same));
            let (first, last) = a.edges[k].vertices;
            let (first, last) = if same { (first, last) } else { (last, first) };
            point[edge.vertices.0] = Some(first);
            point[edge.vertices.1] = Some(last);
        }
        if a.faces[i].boundaries[x].len() != b.faces[j].boundaries[y].len() {
            return None;
        }
    }
    for (slot, p) in point.iter_mut().zip(&b.vertices) {
        slot.get_or_insert_with(|| {
            a.vertices.push(*p);
            a.vertices.len() - 1
        });
    }
    for (slot, edge) in line.iter_mut().zip(b.edges) {
        if slot.is_none() {
            a.edges.push(CompressedEdge {
                vertices: (point[edge.vertices.0]?, point[edge.vertices.1]?),
                curve: edge.curve,
            });
            *slot = Some((a.edges.len() - 1, true));
        }
    }
    for face in &mut b.faces {
        for e in face.boundaries.iter_mut().flatten() {
            let (index, same) = line[e.index]?;
            *e = CompressedEdgeIndex {
                index,
                orientation: e.orientation == same,
            };
        }
    }
    // Their face goes, its rim is a hole of ours where the shared ones were.
    let gone = b.faces.remove(j);
    let mut rim = gone.boundaries.into_iter().nth(rim)?;
    let face = &mut a.faces[i];
    if gone.orientation != face.orientation {
        rim.reverse();
        for e in &mut rim {
            e.orientation = !e.orientation;
        }
    }
    let mut x = 0;
    face.boundaries.retain(|_| {
        x += 1;
        pairs.iter().all(|p| p.0 != x - 1)
    });
    face.boundaries.push(rim);
    a.faces.extend(b.faces);
    a.vertex_stable_ids = None;
    a.edge_stable_ids = None;
    a.face_stable_ids = None;
    Shell::extract(a).ok()
}

impl Body {
    /// `tool` longer by `reach` at each flat end that lies in the plane of a
    /// whole face of this body, as it was everywhere else; `None` when no
    /// end does. The faces are told by their outlines: a flat one that was
    /// turned about an axis is not kept as a plane. `mesh` keeps this body's
    /// own from one tool to the next.
    pub(crate) fn run_out(
        &self,
        tool: &Body,
        reach: f64,
        mesh: &mut Option<Facets>,
    ) -> Option<Body> {
        let (Shape::Exact(a), Shape::Exact(b)) = (&self.shape, &tool.shape) else {
            return None;
        };
        let faces = |s: &Solid| -> Vec<Face> {
            let shells = s.boundaries().iter();
            shells.flat_map(|x| x.face_iter().cloned()).collect()
        };
        let theirs = faces(b);
        let points: Vec<Point3> = theirs
            .iter()
            .flat_map(|f| f.boundaries().iter().flat_map(samples).collect::<Vec<_>>())
            .collect();
        let rims: Vec<Vec<Point3>> = faces(a)
            .iter()
            .map(|f| f.boundaries().iter().flat_map(samples).collect())
            .collect();
        let mut longer: Option<Solid> = None;
        for end in theirs.iter().filter_map(flat) {
            let height = |p: &Point3| (p - end.origin).dot(end.normal);
            if !rims
                .iter()
                .any(|r| r.iter().all(|p| height(p).abs() < 1e-6))
            {
                continue;
            }
            // Not where the body goes on behind that end: the slot would
            // be deeper there than drawn.
            let solid = match &*mesh {
                Some(s) => s,
                None => mesh.insert(self.facets(0.05).ok()?),
            };
            if end.over(reach / 2.0).iter().any(|p| solid.holds(*p)) {
                continue;
            }
            // Stretched along the end's normal from its other side.
            let deep = -points.iter().map(height).fold(0.0, f64::min);
            if deep < 1e-3 {
                continue;
            }
            let by = reach / deep;
            let n = end.normal;
            let fixed = (end.origin - n * deep).to_vec();
            let stretch = Matrix4::from_translation(fixed)
                * Matrix4::from_cols(
                    (Vector3::unit_x() + n * (n.x * by)).extend(0.0),
                    (Vector3::unit_y() + n * (n.y * by)).extend(0.0),
                    (Vector3::unit_z() + n * (n.z * by)).extend(0.0),
                    Vector4::unit_w(),
                )
                * Matrix4::from_translation(-fixed);
            longer = Some(builder::transformed(longer.as_ref().unwrap_or(b), stretch));
        }
        Body::checked(longer?).ok()
    }

    /// `self` and `other` glued where they touch face to face. `None` when
    /// they meet in any other way.
    pub(crate) fn seated(&self, other: &Body) -> Option<Body> {
        let (Shape::Exact(a), Shape::Exact(b)) = (&self.shape, &other.shape) else {
            return None;
        };
        let ((lo, hi), (b_lo, b_hi)) = (self.bounding_box(), other.bounding_box());
        let size = (0..3)
            .map(|i| hi[i].max(b_hi[i]) - lo[i].min(b_lo[i]))
            .fold(0.0, f64::max);
        let near = size * 1e-7 + 1e-7;
        // Each shell of one only touches each shell of the other: their
        // boxes share no volume.
        let (mine, theirs) = (boxes(a)?, boxes(b)?);
        let apart = mine.iter().all(|x| {
            theirs
                .iter()
                .all(|y| (0..3).any(|i| x.1[i].min(y.1[i]) - x.0[i].max(y.0[i]) <= 1e-4))
        });
        if !apart {
            return None;
        }
        let faces = |s: &Solid| -> Vec<Face> {
            s.boundaries()
                .iter()
                .flat_map(|shell| shell.face_iter().cloned())
                .collect()
        };
        let mut ours: Vec<Option<Face>> = faces(a).into_iter().map(Some).collect();
        let mut others: Vec<Option<Face>> = faces(b).into_iter().map(Some).collect();
        let mut glued = false;
        for slot_of_theirs in &mut others {
            let Some(mut theirs) = slot_of_theirs.clone() else {
                continue;
            };
            let Some(mut their_flat) = flat(&theirs) else {
                continue;
            };
            for slot in &mut ours {
                let Some(face) = slot else {
                    continue;
                };
                let Some(mine) = flat(face) else {
                    continue;
                };
                let facing = mine.normal.dot(their_flat.normal) < -1.0 + 1e-9;
                if !facing || (their_flat.origin - mine.origin).dot(mine.normal).abs() > near {
                    continue;
                }
                if mine.holds(&their_flat, near) {
                    let hole = theirs.boundaries().first()?.clone();
                    face.add_boundary(hole).ok()?;
                    *slot_of_theirs = None;
                    glued = true;
                    break;
                }
                if their_flat.holds(&mine, near) {
                    let hole = face.boundaries().first()?.clone();
                    theirs.add_boundary(hole).ok()?;
                    their_flat = flat(&theirs)?;
                    *slot_of_theirs = Some(theirs.clone());
                    *slot = None;
                    glued = true;
                }
            }
        }
        if !glued {
            return seated_round_a_hole(a, b, near).or_else(|| seated_round_a_hole(b, a, near));
        }
        let all: Shell = ours.into_iter().chain(others).flatten().collect();
        Body::checked(Solid::new(all.connected_components())).ok()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::body::{Body, Boolean, Primitive};

    fn plate(at: f64) -> Body {
        Primitive::Box {
            size: [80.0, 80.0, 20.0],
        }
        .build([0.0, 0.0, at])
        .unwrap()
    }

    fn pin(at: f64, radius: f64, height: f64) -> Body {
        Primitive::Cylinder { radius, height }
            .build([40.0, 40.0, at])
            .unwrap()
    }

    #[test]
    fn journals_between_plates_are_glued_exactly() {
        // A plate, a pin on it, a plate on the pin, and a smaller pin on top
        // of a wider one.
        let base = plate(0.0);
        let top = base.mass_properties(0.01).max[2];
        let first = pin(top, 30.0, 24.0);
        let mut body = base.boolean(Boolean::Union, &first).unwrap();
        assert!(body.is_exact());
        let second = plate(top + 24.0);
        body = body.boolean(Boolean::Union, &second).unwrap();
        assert!(body.is_exact());
        let nose = pin(top + 44.0, 20.0, 10.0);
        body = body.boolean(Boolean::Union, &nose).unwrap();
        assert!(body.is_exact());
        let want = 2.0 * 80.0 * 80.0 * 20.0 + std::f64::consts::PI * (900.0 * 24.0 + 400.0 * 10.0);
        let volume = body.mass_properties(0.001).volume;
        assert!((volume - want).abs() < want * 1e-3, "{volume} {want}");
    }

    /// A tube along X from `x`, its vertices turned by `start` from Y.
    fn tube(x: f64, long: f64, radii: [f64; 2], start: f64) -> Body {
        use crate::profile::{Extent, Profile, Segment};
        let ring = |radius: f64, sweep: f64| {
            vec![Segment::Arc {
                center: [0.0; 2],
                radius,
                start,
                sweep,
            }]
        };
        let turn = std::f64::consts::TAU;
        Profile {
            origin: [x, 0.0, 0.0],
            x_axis: [0.0, 1.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
            outer: ring(radii[0], turn),
            holes: vec![ring(radii[1], -turn)],
        }
        .extrude(Extent::Distance { distance: long })
        .unwrap()
    }

    #[test]
    fn a_tube_is_seated_on_a_plate_round_the_hole_they_share() {
        // The hole's rim is cut into edges in other places by each.
        for start in [0.0, 0.7] {
            let block = Primitive::Box {
                size: [30.0, 60.0, 60.0],
            }
            .build([0.0, -30.0, -30.0])
            .unwrap();
            let hole = Primitive::Cylinder {
                radius: 7.25,
                height: 50.0,
            }
            .build([0.0, 0.0, 0.0])
            .unwrap()
            .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
            .unwrap()
            .translated([-10.0, 0.0, 0.0]);
            let plate = block.boolean(Boolean::Difference, &hole).unwrap();
            assert!(plate.is_exact());
            let ring = tube(-42.0, 42.0, [18.0, 7.25], start);
            let want = plate.mass_properties(1e-3).volume + ring.mass_properties(1e-3).volume;
            for (a, b) in [(&plate, &ring), (&ring, &plate)] {
                let body = a.boolean(Boolean::Union, b).unwrap();
                assert!(body.is_exact(), "{start}");
                let volume = body.mass_properties(1e-3).volume;
                assert!((volume - want).abs() < want * 1e-4, "{volume} {want}");
                // Two flat faces have become one.
                assert_eq!(
                    body.face_count(),
                    plate.face_count() + ring.face_count() - 1
                );
            }
        }
    }

    #[test]
    fn a_slot_flush_with_both_ends_of_a_hub_is_cut_exactly() {
        // A keyway along the bore, a through one and a blind one.
        let hub = tube(-84.0, 44.0, [25.0, 18.0], 0.0);
        for (from, long) in [(-84.0, 44.0), (-84.0, 30.0)] {
            let key = Primitive::Box {
                size: [long, 10.0, 6.3],
            }
            .build([from, -5.0, 15.0])
            .unwrap();
            let cut = hub.boolean(Boolean::Difference, &key).unwrap();
            assert!(cut.is_exact(), "{long}");
            let taken = hub.mass_properties(1e-3).volume - cut.mass_properties(1e-3).volume;
            // Above the arc of the bore, up to the flat bottom.
            let arc = 5.0 * (324.0f64 - 25.0).sqrt() + 324.0 * (5.0f64 / 18.0).asin();
            let want = (213.0 - arc) * long;
            assert!((taken - want).abs() < want * 0.01, "{taken} {want}");
        }
    }

    #[test]
    fn a_pocket_level_with_a_ledge_keeps_its_depth() {
        // The pocket's bottom lies in the plane of the ledge beside it.
        let block = |size: [f64; 3], at: [f64; 3]| Primitive::Box { size }.build(at).unwrap();
        let body = block([40.0, 30.0, 20.0], [0.0; 3])
            .boolean(
                Boolean::Difference,
                &block([10.0, 40.0, 10.0], [35.0, -5.0, 12.0]),
            )
            .unwrap();
        let pocket = block([10.0, 10.0, 10.0], [10.0, 10.0, 12.0]);
        assert!(body.run_out(&pocket, 0.01, &mut None).is_none());
        let cut = body.boolean(Boolean::Difference, &pocket).unwrap();
        let taken = body.mass_properties(1e-3).volume - cut.mass_properties(1e-3).volume;
        assert!((taken - 800.0).abs() < 1e-3, "{taken}");
    }

    #[test]
    fn a_turned_wheel_is_drilled_through_its_web_exactly() {
        use crate::profile::{Extent, Profile, Segment};
        // A hub, a web and a rim, turned about X.
        let outline = [
            [-40.0, 18.0],
            [-40.0, 25.0],
            [-66.0, 25.0],
            [-66.0, 65.0],
            [-60.0, 65.0],
            [-60.0, 75.0],
            [-86.0, 75.0],
            [-86.0, 65.0],
            [-76.0, 65.0],
            [-76.0, 25.0],
            [-84.0, 25.0],
            [-84.0, 18.0],
        ];
        let n = outline.len();
        let wheel = Profile {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
            outer: (0..n)
                .map(|i| Segment::Line {
                    a: outline[i],
                    b: outline[(i + 1) % n],
                })
                .collect(),
            holes: Vec::new(),
        }
        .revolve([0.0; 2], [1.0, 0.0], 360.0)
        .unwrap();
        // Two of the holes lie on the seams of the wheel.
        let holes = (0..6)
            .map(|k| {
                let a = f64::from(k) * std::f64::consts::FRAC_PI_3;
                Profile {
                    origin: [-76.0, 0.0, 0.0],
                    x_axis: [0.0, 1.0, 0.0],
                    y_axis: [0.0, 0.0, 1.0],
                    outer: vec![Segment::Arc {
                        center: [45.0 * a.cos(), 45.0 * a.sin()],
                        radius: 8.0,
                        start: 0.0,
                        sweep: std::f64::consts::TAU,
                    }],
                    holes: Vec::new(),
                }
                .extrude(Extent::Distance { distance: 10.0 })
                .unwrap()
            })
            .reduce(|a, b| a.boolean(Boolean::Union, &b).unwrap())
            .unwrap();
        let drilled = wheel.boolean(Boolean::Difference, &holes).unwrap();
        assert!(drilled.is_exact());
        let taken = wheel.mass_properties(1e-3).volume - drilled.mass_properties(1e-3).volume;
        let want = 6.0 * 640.0 * std::f64::consts::PI;
        assert!((taken - want).abs() < want * 2e-3, "{taken} {want}");
    }

    #[test]
    fn a_screw_hole_in_a_long_cover_is_cut_exactly() {
        let wall = Primitive::Box {
            size: [6.0, 218.0, 510.0],
        }
        .build([-56.0, -96.0, -55.0])
        .unwrap();
        for radius in [3.3, 5.0] {
            let pin = Primitive::Cylinder {
                radius,
                height: 8.0,
            }
            .build([0.0; 3])
            .unwrap()
            .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
            .unwrap()
            .translated([-57.0, 0.0, 0.0]);
            let cut = wall.boolean(Boolean::Difference, &pin).unwrap();
            assert!(cut.is_exact(), "{radius}");
            let taken = wall.mass_properties(1e-3).volume - cut.mass_properties(1e-3).volume;
            let want = std::f64::consts::PI * radius * radius * 6.0;
            assert!((taken / want - 1.0).abs() < 1e-3, "{taken} for {want}");
        }
    }
}
