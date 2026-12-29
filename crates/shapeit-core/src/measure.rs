//! Sizes of the faces, edges and vertices of a body, for the view: the
//! length of an edge, the radius of a round one, the area of a face, the
//! axis and radius of a cylinder, and between two of them a distance and
//! an angle.
//!
//! On an exact body the numbers come from its curves and surfaces: a
//! length is an integral along the curve, the area of a flat face one round
//! its boundary, a radius is fitted to points that lie on the surface. On a
//! mesh body they come from the mesh and are marked approximate.

use std::collections::HashMap;

use monstertruck_meshing::prelude::*;
use monstertruck_modeling::*;
use serde::Serialize;

use crate::body::{Body, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::mesh::Mesh;

/// Points of a fitted circle, sphere or cylinder this far from it, relative
/// to its size, still lie on it.
const FIT: f64 = 1e-6;
/// The largest radius of a round face, in sizes of the face itself.
const FLATTEST: f64 = 1e3;
/// A face the kernel holds in more pieces than this is measured on its
/// mesh: a swept tube is thousands of strips, and fitting each of them
/// held up the window whenever the pointer came over it.
const MOST_PIECES: usize = 256;

/// Gauss–Legendre nodes and weights on [-1, 1], 8 points.
const GAUSS: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
];

/// Pieces a curve is cut into for the integrals.
const PIECES: usize = 64;
const CHORDS: u32 = 64;

/// What an edge is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EdgeShape {
    Line {
        start: [f64; 3],
        end: [f64; 3],
    },
    /// A circle or an arc of one; `degrees` is 360 for a full circle.
    Circle {
        centre: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        degrees: f64,
    },
    Curve,
}

/// What a face is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FaceShape {
    Plane {
        normal: [f64; 3],
        point: [f64; 3],
        /// The two sides of a rectangle.
        sides: Option<[f64; 2]>,
    },
    Cylinder {
        /// A point on the axis, at the bottom of the face.
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        height: f64,
    },
    Sphere {
        centre: [f64; 3],
        radius: f64,
    },
    Other,
}

/// The sizes of one face, edge or vertex.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Measure {
    Edge {
        length: f64,
        shape: EdgeShape,
        /// Where a label goes: the middle of the edge.
        at: [f64; 3],
    },
    Face {
        area: f64,
        perimeter: f64,
        shape: FaceShape,
        at: [f64; 3],
    },
    Vertex {
        at: [f64; 3],
    },
}

/// A measure and whether it is exact (from the surfaces) or from a mesh.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measured {
    pub measure: Measure,
    pub exact: bool,
}

/// A part of a body, numbered as in its display [`Mesh`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Face(usize),
    Edge(usize),
    Vertex(usize),
}

/// Between two measured parts.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Between {
    /// The shortest distance between them; for parallel planes and lines
    /// the distance across.
    pub distance: f64,
    /// The angle between planes, lines or axes, in degrees (0–90 for
    /// lines, 0–180 for planes by their normals).
    pub angle: Option<f64>,
    /// The two points the distance is between.
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub exact: bool,
}

fn arr(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn vec3(v: Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn pt(a: [f64; 3]) -> Point3 {
    Point3::new(a[0], a[1], a[2])
}

fn v(a: [f64; 3]) -> Vector3 {
    Vector3::new(a[0], a[1], a[2])
}

/// ∫ f(t) dt over the curve's range by Gauss–Legendre on [`PIECES`] pieces.
fn integrate(t0: f64, t1: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
    let h = (t1 - t0) / PIECES as f64;
    let mut sum = 0.0;
    for i in 0..PIECES {
        let mid = t0 + h * (i as f64 + 0.5);
        for (x, w) in GAUSS {
            sum += w * f(mid + 0.5 * h * x);
        }
    }
    sum * 0.5 * h
}

/// The length of a curve through [`CHORDS`] chords and twice as many, the
/// two put together so that their errors cancel. For a curve a cut left
/// behind, whose points are each found by search and whose derivative is
/// too rough to integrate.
fn length_by_chords(curve: &Curve) -> f64 {
    let (t0, t1) = curve.range_tuple();
    let fine = 2 * CHORDS;
    let points: Vec<Point3> = (0..=fine)
        .map(|i| curve.subs(t0 + (t1 - t0) * f64::from(i) / f64::from(fine)))
        .collect();
    let along = |step: usize| {
        points
            .iter()
            .step_by(step)
            .zip(points.iter().step_by(step).skip(1))
            .map(|(a, b)| a.distance(*b))
            .sum::<f64>()
    };
    let (rough, close) = (along(2), along(1));
    close + (close - rough) / 3.0
}

/// An arc of a circle: its centre, axis, radius and the angle it goes
/// through about that axis.
///
/// The length and area of an arc come from these, not from the quadrature:
/// an edge a cut left behind is a curve found point by point, and hundreds
/// of its derivatives held up the window over one face with a few holes.
fn arc(curve: &Curve) -> Option<(Point3, Vector3, f64, f64)> {
    let (centre, axis, radius) = circle(curve)?;
    let (t0, t1) = curve.range_tuple();
    let at = |i: u32| curve.subs(t0 + (t1 - t0) * f64::from(i) / 16.0) - centre;
    let mut last = at(0);
    let mut sweep = 0.0;
    for i in 1..=16 {
        let next = at(i);
        sweep += last.cross(next).dot(axis).atan2(last.dot(next));
        last = next;
    }
    Some((centre, axis, radius, sweep))
}

fn curve_length(curve: &Curve) -> f64 {
    let (t0, t1) = curve.range_tuple();
    if let Curve::Line(_) = curve {
        return (curve.subs(t1) - curve.subs(t0)).magnitude();
    }
    if let Some((_, _, radius, sweep)) = arc(curve) {
        return radius * sweep.abs();
    }
    if let Curve::IntersectionCurve(_) = curve {
        return length_by_chords(curve);
    }
    integrate(t0, t1, |t| curve.der(t).magnitude())
}

/// The circle through the curve, if every sample lies on it.
pub(crate) fn circle(curve: &Curve) -> Option<(Point3, Vector3, f64)> {
    let (t0, t1) = curve.range_tuple();
    let at = |f: f64| curve.subs(t0 + (t1 - t0) * f);
    let (a, b, c) = (at(0.0), at(0.37), at(0.71));
    let (ab, ac) = (b - a, c - a);
    let normal = ab.cross(ac);
    let n2 = normal.magnitude2();
    if n2 < 1e-18 {
        return None;
    }
    let centre =
        a + (normal.cross(ab) * ac.magnitude2() + ac.cross(normal) * ab.magnitude2()) / (2.0 * n2);
    let radius = centre.distance(a);
    let axis = normal.normalize();
    let on = (0..=32).all(|i| {
        let p = at(f64::from(i) / 32.0);
        (centre.distance(p) - radius).abs() <= radius * FIT * 100.0
            && (p - centre).dot(axis).abs() <= radius * FIT * 100.0
    });
    on.then_some((centre, axis, radius))
}

fn is_straight(curve: &Curve) -> bool {
    let (t0, t1) = curve.range_tuple();
    let (a, b) = (curve.subs(t0), curve.subs(t1));
    let d = b - a;
    let l = d.magnitude();
    l > 0.0
        && (1..32).all(|i| {
            let p = curve.subs(t0 + (t1 - t0) * f64::from(i) / 32.0);
            (p - a).cross(d).magnitude() / l <= l * 1e-9
        })
}

fn edge_measure(edge: &Edge) -> Measure {
    let curve = edge.curve();
    let (t0, t1) = curve.range_tuple();
    let length = curve_length(&curve);
    let at = arr(curve.subs(0.5 * (t0 + t1)));
    let shape = if is_straight(&curve) {
        EdgeShape::Line {
            start: arr(curve.subs(t0)),
            end: arr(curve.subs(t1)),
        }
    } else if let Some((centre, axis, radius)) = circle(&curve) {
        let degrees = (length / radius).to_degrees();
        EdgeShape::Circle {
            centre: arr(centre),
            axis: vec3(axis),
            radius,
            // A closed circle loses a hair to the integral.
            degrees: if (degrees - 360.0).abs() < 1e-6 {
                360.0
            } else {
                degrees
            },
        }
    } else {
        EdgeShape::Curve
    };
    Measure::Edge { length, shape, at }
}

/// Signed ½ ∮ (p × dp) · n round a wire.
fn wire_area(wire: &Wire, n: Vector3) -> f64 {
    wire.edge_iter()
        .map(|e| {
            let curve = e.curve();
            let (t0, t1) = curve.range_tuple();
            let (from, to) = (curve.subs(t0).to_vec(), curve.subs(t1).to_vec());
            let a = if let Curve::Line(_) = curve {
                from.cross(to).dot(n) * 0.5
            } else if let Some((centre, axis, radius, sweep)) = arc(&curve) {
                // The chord from the centre's side and the sector.
                (centre.to_vec().cross(to - from).dot(n) + radius * radius * sweep * axis.dot(n))
                    * 0.5
            } else {
                integrate(t0, t1, |t| {
                    curve.subs(t).to_vec().cross(curve.der(t)).dot(n) * 0.5
                })
            };
            if e.orientation() { a } else { -a }
        })
        .sum()
}

/// The least-squares solution of `m x = r` for a symmetric 3 × 3 `m`.
fn solve3(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(m);
    if d.abs() < 1e-300 {
        return None;
    }
    let mut out = [0.0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        let mut k = m;
        for row in 0..3 {
            k[row][i] = r[row];
        }
        *o = det(k) / d;
    }
    Some(out)
}

/// The direction least along any of `normals`: the axis of a cylinder.
pub(crate) fn least_direction(normals: &[Vector3]) -> Vector3 {
    // Power iteration on (tr·I − Σ n nᵀ), whose largest eigenvector is the
    // smallest of Σ n nᵀ.
    let mut m = [[0.0; 3]; 3];
    for n in normals {
        let n = [n.x, n.y, n.z];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += n[i] * n[j];
            }
        }
    }
    let trace = m[0][0] + m[1][1] + m[2][2];
    let mut x = Vector3::new(0.577, 0.578, 0.579);
    for _ in 0..200 {
        let a = [x.x, x.y, x.z];
        let y: [f64; 3] =
            [0, 1, 2].map(|i| trace * a[i] - (0..3).map(|j| m[i][j] * a[j]).sum::<f64>());
        let next = v(y);
        let l = next.magnitude();
        if l <= 0.0 {
            break;
        }
        x = next / l;
    }
    x
}

/// Points on a face with the outward normals there.
fn samples(face: &Face, polygon: &PolygonMesh) -> Vec<(Point3, Vector3)> {
    let surface = face.oriented_surface();
    let step = (polygon.positions().len() / 400).max(1);
    polygon
        .positions()
        .iter()
        .step_by(step)
        .filter_map(|p| {
            let (u, v) = surface.search_parameter(*p, None, 100)?;
            let n = surface.normal(u, v);
            let l = n.magnitude();
            (l > 1e-12).then(|| (surface.subs(u, v), n / l))
        })
        .collect()
}

fn face_shape(face: &Face, polygon: &PolygonMesh, size: f64) -> (FaceShape, f64) {
    let points = samples(face, polygon);
    let tolerance = size * FIT;
    let mesh_area = || {
        polygon
            .faces()
            .triangle_iter()
            .map(|t| {
                let [a, b, c] = t.map(|v| polygon.positions()[v.pos]);
                (b - a).cross(c - a).magnitude() / 2.0
            })
            .sum::<f64>()
    };
    let Some(&(p0, n0)) = points.first() else {
        return (FaceShape::Other, mesh_area());
    };
    // A plane: one normal, every point on it.
    if points
        .iter()
        .all(|(p, n)| n.dot(n0) > 1.0 - 1e-9 && (p - p0).dot(n0).abs() <= tolerance)
    {
        let wires = face.boundaries();
        let areas: Vec<f64> = wires.iter().map(|w| wire_area(w, n0).abs()).collect();
        let outer = areas.iter().copied().fold(0.0, f64::max);
        let area = 2.0 * outer - areas.iter().sum::<f64>();
        let sides = rectangle(&wires);
        return (
            FaceShape::Plane {
                normal: vec3(n0),
                point: arr(p0),
                sides,
            },
            area,
        );
    }
    // A sphere: every normal is along the line to one centre. That the points
    // are one distance from it is not enough: the two rims of a short
    // cylinder lie on a sphere too.
    let mut m = [[0.0; 3]; 3];
    let mut r = [0.0; 3];
    for (p, n) in &points {
        let n = [n.x, n.y, n.z];
        let p = [p.x, p.y, p.z];
        for i in 0..3 {
            for j in 0..3 {
                let a = if i == j { 1.0 } else { 0.0 } - n[i] * n[j];
                m[i][j] += a;
                r[i] += a * p[j];
            }
        }
    }
    if let Some(c) = solve3(m, r).map(pt) {
        let radius = c.distance(p0);
        if radius > tolerance
            && radius < size * 1e6
            && points.iter().all(|(p, n)| {
                (c.distance(*p) - radius).abs() <= tolerance.max(radius * FIT)
                    && (*p - c).normalize().dot(*n).abs() > 1.0 - 1e-4
            })
        {
            return (
                FaceShape::Sphere {
                    centre: arr(c),
                    radius,
                },
                mesh_area(),
            );
        }
    }
    // A cylinder: every normal across one axis, every point one distance
    // from it.
    let normals: Vec<Vector3> = points.iter().map(|(_, n)| *n).collect();
    let axis = least_direction(&normals);
    if normals.iter().all(|n| n.dot(axis).abs() < 1e-7) {
        // The axis line: p − r n is on it for every point; r from two.
        let (p1, n1) = points
            .iter()
            .copied()
            .max_by(|a, b| (1.0 - a.1.dot(n0)).total_cmp(&(1.0 - b.1.dot(n0))))
            .unwrap_or((p0, n0));
        // Solve p0 − r n0 ≡ p1 − r n1 across the axis.
        let d = p1 - p0;
        let dn = n1 - n0;
        let flat = |x: Vector3| x - axis * x.dot(axis);
        let (d, dn) = (flat(d), flat(dn));
        if dn.magnitude2() > 1e-18 {
            let radius = d.dot(dn) / dn.magnitude2();
            let centre = p0 - n0 * radius;
            let radius = radius.abs();
            let on = points.iter().all(|(p, _)| {
                (flat(p - centre).magnitude() - radius).abs() <= tolerance.max(radius * FIT)
            });
            if on && radius > tolerance && radius < size * FLATTEST {
                let along: Vec<f64> = points.iter().map(|(p, _)| (p - centre).dot(axis)).collect();
                let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                return (
                    FaceShape::Cylinder {
                        base: arr(centre + axis * lo),
                        axis: vec3(axis),
                        radius,
                        height: hi - lo,
                    },
                    mesh_area(),
                );
            }
        }
    }
    (FaceShape::Other, mesh_area())
}

/// The sides of a face bounded by four straight edges at right angles.
fn rectangle(wires: &[Wire]) -> Option<[f64; 2]> {
    let [wire] = wires else {
        return None;
    };
    let edges: Vec<Edge> = wire.edge_iter().cloned().collect();
    if edges.len() != 4 || !edges.iter().all(|e| is_straight(&e.curve())) {
        return None;
    }
    let dir = |e: &Edge| {
        let c = e.curve();
        let (t0, t1) = c.range_tuple();
        c.subs(t1) - c.subs(t0)
    };
    let d: Vec<Vector3> = edges.iter().map(dir).collect();
    let square = (0..4).all(|i| {
        let (a, b) = (d[i], d[(i + 1) % 4]);
        a.dot(b).abs() <= 1e-9 * a.magnitude() * b.magnitude()
    });
    square.then(|| [d[0].magnitude(), d[1].magnitude()])
}

impl Body {
    /// The sizes of `element`, numbered as in [`Body::mesh`].
    pub fn measure(&self, element: Element) -> Result<Measured> {
        self.measure_on(element, &self.mesh(crate::mesh::DISPLAY_TOLERANCE))
    }

    /// The same with the body's mesh at hand, which spares making it: the
    /// numbers of faces, edges and corners are those of `mesh`.
    pub fn measure_on(&self, element: Element, mesh: &Mesh) -> Result<Measured> {
        let missing = || CoreError::new(ErrorKind::InvalidInput, "the body has no such part");
        let solid = match &self.shape {
            Shape::Exact(solid) => solid,
            Shape::Faceted(_) => {
                return Ok(Measured {
                    measure: measure_mesh(mesh, element).ok_or_else(missing)?,
                    exact: false,
                });
            }
        };
        let measure = match element {
            Element::Edge(k) => {
                let mut seen = std::collections::HashSet::new();
                let edges: Vec<Edge> = solid.edge_iter().filter(|e| seen.insert(e.id())).collect();
                let pieces: Vec<Measure> = mesh
                    .edge_members(k)
                    .into_iter()
                    .filter_map(|i| edges.get(i).map(edge_measure))
                    .collect();
                // A seam asked for by number is still an edge of the solid.
                match pieces.len() {
                    0 => edge_measure(edges.get(k).ok_or_else(missing)?),
                    1 => pieces[0].clone(),
                    _ => whole_edge(&pieces, mesh, k).ok_or_else(missing)?,
                }
            }
            Element::Face(k) => {
                let size = self.size();
                let members = mesh.face_members(k);
                if members.len() > MOST_PIECES {
                    return Ok(Measured {
                        measure: measure_mesh(mesh, element).ok_or_else(missing)?,
                        exact: false,
                    });
                }
                let faces: Vec<&Face> = solid.face_iter().collect();
                // Only the faces asked about are meshed: meshing the whole
                // solid for one of them held up the window on a big body.
                let asked: Option<Vec<Face>> = members
                    .iter()
                    .map(|&i| faces.get(i).map(|f| (*f).clone()))
                    .collect();
                let asked: Shell = asked.ok_or_else(missing)?.into_iter().collect();
                let meshed = asked.robust_triangulation((size * 2e-3).max(1e-3));
                let polygons: Vec<Option<PolygonMesh>> =
                    meshed.face_iter().map(|f| f.surface()).collect();
                let mut pieces = Vec::new();
                // A line between two pieces of one face is not its border.
                let mut border: HashMap<_, (usize, f64)> = HashMap::new();
                for (n, i) in members.into_iter().enumerate() {
                    let face = faces.get(i).ok_or_else(missing)?;
                    // The kernel now and then fails to mesh one face of
                    // a cut body a second time: the sizes then come from
                    // the mesh already shown.
                    let Some(polygon) = polygons.get(n).and_then(Option::as_ref) else {
                        return Ok(Measured {
                            measure: measure_mesh(mesh, element).ok_or_else(missing)?,
                            exact: false,
                        });
                    };
                    let (shape, area) = face_shape(face, polygon, size);
                    // This polygon is as coarse as the whole body is large,
                    // so that a small round wall is four flats in it: the
                    // area of a curved face is read off the shown mesh.
                    let area = match shape {
                        FaceShape::Plane { .. } => area,
                        _ => mesh.face_info(i).area,
                    };
                    pieces.push((shape, area, polygon_centre(polygon)));
                    for edge in face.boundaries().iter().flat_map(|w| w.edge_iter()) {
                        let entry = border
                            .entry(edge.id())
                            .or_insert_with(|| (0, curve_length(&edge.curve())));
                        entry.0 += 1;
                    }
                }
                let perimeter = border.values().filter(|e| e.0 == 1).map(|e| e.1).sum();
                whole_face(&pieces, perimeter).ok_or_else(missing)?
            }
            Element::Vertex(k) => {
                let p = mesh.corners().get(k).ok_or_else(missing)?;
                // The exact vertex nearest the displayed corner.
                let p = pt(p.map(f64::from));
                let exact = solid
                    .vertex_iter()
                    .map(|v| v.point())
                    .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
                    .unwrap_or(p);
                Measure::Vertex { at: arr(exact) }
            }
        };
        Ok(Measured {
            measure,
            exact: true,
        })
    }
}

/// The area-weighted centre of a face's triangles, moved onto the nearest
/// triangle corner if it falls off the face.
fn polygon_centre(polygon: &PolygonMesh) -> [f64; 3] {
    let mut total = 0.0;
    let mut c = Vector3::new(0.0, 0.0, 0.0);
    let mut best: Option<(f64, Point3)> = None;
    for t in polygon.faces().triangle_iter() {
        let [a, b, cc] = t.map(|v| polygon.positions()[v.pos]);
        let area = (b - a).cross(cc - a).magnitude() / 2.0;
        total += area;
        c += (a.to_vec() + b.to_vec() + cc.to_vec()) / 3.0 * area;
        let mid = Point3::from_vec((a.to_vec() + b.to_vec() + cc.to_vec()) / 3.0);
        if best.is_none_or(|(s, _)| area > s) {
            best = Some((area, mid));
        }
    }
    if total <= 0.0 {
        return best.map_or([0.0; 3], |(_, p)| arr(p));
    }
    let centre = Point3::from_vec(c / total);
    // On a curved or concave face the mean can sit off the face: use the
    // middle of the largest triangle then.
    let near = polygon
        .positions()
        .iter()
        .map(|p| p.distance(centre))
        .fold(f64::INFINITY, f64::min);
    let spread = best.map_or(0.0, |(s, _)| s.sqrt());
    if near > spread * 2.0 {
        best.map_or(arr(centre), |(_, p)| arr(p))
    } else {
        arr(centre)
    }
}

/// The centre and radius of the circle nearest the points.
fn circle_through(points: &[[f64; 2]]) -> Option<(f64, f64, f64)> {
    let mut m = [[0.0; 3]; 3];
    let mut r = [0.0; 3];
    for [x, y] in points {
        let row = [2.0 * x, 2.0 * y, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            r[i] += row[i] * (x * x + y * y);
        }
    }
    let [a, b, c] = solve3(m, r)?;
    Some((a, b, (c + a * a + b * b).max(0.0).sqrt()))
}

/// The cylinder a face of a mesh lies on, if it does: facets across one
/// axis and corners one distance from it.
/// A cylinder found through the triangles of a face.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cylinder {
    pub base: Point3,
    pub axis: Vector3,
    pub radius: f64,
    pub height: f64,
}

impl Cylinder {
    fn slack(&self) -> f64 {
        self.radius * 3e-3 + 1e-3
    }

    fn off_axis(&self, p: Point3) -> f64 {
        let d = p - self.base;
        (d - self.axis * d.dot(self.axis)).magnitude()
    }

    /// Whether both are pieces of one endless cylinder.
    pub(crate) fn same(&self, other: &Cylinder) -> bool {
        self.axis.dot(other.axis).abs() > 1.0 - 1e-5
            && (self.radius - other.radius).abs() < self.slack()
            && self.off_axis(other.base) < self.slack()
    }

    /// Whether every corner of face piece `face` lies on this cylinder.
    pub(crate) fn holds(&self, mesh: &Mesh, face: usize) -> bool {
        let Some(&(start, end)) = <[_]>::get(&mesh.faces, face) else {
            return false;
        };
        start < end
            && mesh.indices[start as usize * 3..end as usize * 3]
                .as_chunks::<3>()
                .0
                .iter()
                .all(|t| {
                    let p =
                        [t[0], t[1], t[2]].map(|i| pt(mesh.positions[i as usize].map(f64::from)));
                    let off = p.map(|p| self.off_axis(p) - self.radius);
                    if off.iter().all(|o| o.abs() < self.slack()) {
                        return true;
                    }
                    // A boolean leaves corners on the chords of a wall too,
                    // a little inside the circle. Such a piece still faces
                    // straight away from the axis; a rounding or a cone
                    // that only touches the cylinder does not.
                    let chord = off
                        .iter()
                        .all(|&o| o < self.slack() && o > -self.radius * 2e-2);
                    let n = (p[1] - p[0]).cross(p[2] - p[0]);
                    let d = (p[0] - self.base) + (p[1] - p[0] + (p[2] - p[0])) / 3.0;
                    let radial = d - self.axis * d.dot(self.axis);
                    chord
                        && n.magnitude() > 0.0
                        && radial.magnitude() > 0.0
                        && n.normalize().dot(radial.normalize()).abs() > 0.99
                })
    }

    /// The same cylinder as long as all the face pieces `faces` on it.
    fn along(&self, mesh: &Mesh, faces: &[usize]) -> Cylinder {
        let (mut lo, mut hi) = (0.0_f64, self.height);
        for &(start, end) in faces.iter().filter_map(|&f| <[_]>::get(&mesh.faces, f)) {
            let corners = <[_]>::get(&mesh.indices, start as usize * 3..end as usize * 3);
            for p in corners.into_iter().flatten() {
                if let Some(p) = <[_]>::get(&mesh.positions, *p as usize) {
                    let at = (pt(p.map(f64::from)) - self.base).dot(self.axis);
                    lo = lo.min(at);
                    hi = hi.max(at);
                }
            }
        }
        Cylinder {
            base: self.base + self.axis * lo,
            height: hi - lo,
            ..*self
        }
    }

    pub(crate) fn shape(&self) -> FaceShape {
        FaceShape::Cylinder {
            base: arr(self.base),
            axis: vec3(self.axis),
            radius: self.radius,
            height: self.height,
        }
    }
}

pub(crate) fn fit_cylinder(mesh: &Mesh, faces: &[usize]) -> Option<Cylinder> {
    let runs = faces.iter().filter_map(|&f| <[_]>::get(&mesh.faces, f));
    fit_triangles(
        mesh,
        runs.flat_map(|&(start, end)| start as usize..end as usize),
        None,
    )
}

/// The one cylinder two neighbouring pieces of a wall lie on. The needles a
/// cut leaves lean every way and tilt the axis found for a short piece, so
/// that two quarters of a hole pass for two cylinders: here the axis is
/// weighed by area.
pub(crate) fn one_wall(mesh: &Mesh, a: &Cylinder, b: &Cylinder, faces: [usize; 2]) -> bool {
    let slack = a.slack().max(b.slack());
    if (a.radius - b.radius).abs() > slack || a.axis.dot(b.axis).abs() < 1.0 - 1e-4 {
        return false;
    }
    let runs = faces.iter().filter_map(|&f| <[_]>::get(&mesh.faces, f));
    let triangles = runs.flat_map(|&(start, end)| start as usize..end as usize);
    let mut weighed = Vec::new();
    for t in triangles.clone() {
        let Some(corners) = <[u32]>::get(&mesh.indices, t * 3..t * 3 + 3) else {
            return false;
        };
        let p = [0, 1, 2].map(|k| {
            let at = corners[k] as usize;
            let p = <[[f32; 3]]>::get(&mesh.positions, at);
            pt(p.map_or([0.0; 3], |p| p.map(f64::from)))
        });
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        let l = n.magnitude();
        if l > 1e-6 {
            weighed.push(n / l.sqrt());
        }
    }
    if weighed.len() < 2 {
        return false;
    }
    fit_triangles(mesh, triangles, Some(least_direction(&weighed)))
        .is_some_and(|whole| (whole.radius - a.radius).abs() < slack)
}

/// The cylinder the triangles numbered `triangles` lie on, if they do.
/// `along`, when the axis is already known, is not estimated again.
pub(crate) fn fit_triangles(
    mesh: &Mesh,
    triangles: impl Iterator<Item = usize>,
    along: Option<Vector3>,
) -> Option<Cylinder> {
    let mut corners: Vec<Point3> = Vec::new();
    let mut normals: Vec<Vector3> = Vec::new();
    let mut areas: Vec<f64> = Vec::new();
    for t in triangles {
        let mut tri = [Point3::new(0.0, 0.0, 0.0); 3];
        for (k, corner) in tri.iter_mut().enumerate() {
            let i = *<[_]>::get(&mesh.indices, t * 3 + k)? as usize;
            *corner = pt(<[_]>::get(&mesh.positions, i)?.map(f64::from));
        }
        let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
        let l = n.magnitude();
        // Slivers carry no direction.
        if l > 1e-6 {
            normals.push(n / l);
            areas.push(l);
        }
        corners.extend(tri);
    }
    if normals.len() < 2 || corners.len() < 6 {
        return None;
    }
    let Some(axis) = along else {
        let axis = least_direction(&normals);
        let found = around(&corners, &normals, &areas, axis)?;
        return Some(straightened(found, &corners, &normals, &areas));
    };
    around(&corners, &normals, &areas, axis)
}

/// The same cylinder with its axis as true as the corners tell. Needles on
/// the wall tilt an axis found by the normals alone, and what is then built
/// along it stands askew to the faces next to it.
fn straightened(
    found: Cylinder,
    corners: &[Point3],
    normals: &[Vector3],
    areas: &[f64],
) -> Cylinder {
    let main = [
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 1.0, 0.0),
        Vector3::new(0.0, 0.0, 1.0),
    ]
    .into_iter()
    .find(|m| m.dot(found.axis).abs() > 0.9999)
    .map(|m| m * m.dot(found.axis).signum());
    if main.is_some_and(|m| (m - found.axis).magnitude() < 1e-7) {
        return found;
    }
    let spread = |c: &Cylinder| {
        let off = corners.iter().map(|p| (c.off_axis(*p) - c.radius).abs());
        off.sum::<f64>() / corners.len() as f64
    };
    let weighed: Vec<Vector3> = normals
        .iter()
        .zip(areas)
        .map(|(n, a)| *n * a.sqrt())
        .collect();
    let by_area = least_direction(&weighed);
    let by_area = by_area * by_area.dot(found.axis).signum();
    let mut best = (spread(&found), found);
    for (axis, slack) in [(Some(by_area), 0.0), (main, found.radius * 1e-5 + 1e-5)] {
        let Some(c) = axis.and_then(|axis| around(corners, normals, areas, axis)) else {
            continue;
        };
        let off = spread(&c);
        if off <= best.0 + slack {
            best = (off, c);
        }
    }
    best.1
}

/// The cylinder about `axis` that the corners lie on, if they do.
fn around(
    corners: &[Point3],
    normals: &[Vector3],
    areas: &[f64],
    axis: Vector3,
) -> Option<Cylinder> {
    // A cut leaves needles whose corners are on the wall but which lean
    // across it; only a real share of the area speaks against the fit.
    let leaning: f64 = normals
        .iter()
        .zip(areas)
        .filter(|(n, _)| n.dot(axis).abs() > 2e-2)
        .map(|(_, a)| a)
        .sum();
    if leaning > areas.iter().sum::<f64>() * 0.15 {
        return None;
    }
    // Fit a circle in the plane across the axis.
    let other = if axis.x.abs() < 0.9 {
        Vector3::new(1.0, 0.0, 0.0)
    } else {
        Vector3::new(0.0, 1.0, 0.0)
    };
    let u = (other - axis * other.dot(axis)).normalize();
    let v = axis.cross(u);
    let origin = corners[0];
    let flat: Vec<[f64; 2]> = corners
        .iter()
        .map(|p| [(p - origin).dot(u), (p - origin).dot(v)])
        .collect();
    // A boolean leaves points on the chords of a wall too, a little inside
    // the circle: the fit is made again without them.
    let mut kept = flat.clone();
    let (mut a, mut b, mut radius) = circle_through(&kept)?;
    for _ in 0..4 {
        let slack = radius * 2e-3 + 1e-4;
        let next: Vec<[f64; 2]> = flat
            .iter()
            .copied()
            .filter(|p| (p[0] - a).hypot(p[1] - b) >= radius - slack)
            .collect();
        if next.len() < 6 || next.len() == kept.len() {
            break;
        }
        kept = next;
        (a, b, radius) = circle_through(&kept)?;
    }
    let slack = radius * 2e-3 + 1e-4;
    let strays = |p: &[f64; 2]| {
        let d = (p[0] - a).hypot(p[1] - b) - radius;
        d > slack || d < -slack.max(radius * 4e-2)
    };
    if radius < 1e-3 || flat.iter().any(strays) {
        return None;
    }
    // A wall a thousand times wider round than it is large is flat for all
    // purposes: a face a hair off its plane is not a cylinder kilometres
    // across, for all that every corner is on one.
    let mut extent = 0.0_f64;
    for axis_of in 0..3 {
        let values = corners.iter().map(|p| [p.x, p.y, p.z][axis_of]);
        let lo = values.clone().fold(f64::INFINITY, f64::min);
        let hi = values.fold(f64::NEG_INFINITY, f64::max);
        extent = extent.max(hi - lo);
    }
    if radius > extent * FLATTEST {
        return None;
    }
    let along: Vec<f64> = corners.iter().map(|p| (p - origin).dot(axis)).collect();
    let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some(Cylinder {
        base: origin + u * a + v * b + axis * lo,
        axis,
        radius,
        height: hi - lo,
    })
}

/// Pieces of one line or circle as one edge.
fn whole_edge(pieces: &[Measure], mesh: &Mesh, k: usize) -> Option<Measure> {
    let length = pieces
        .iter()
        .map(|p| match p {
            Measure::Edge { length, .. } => *length,
            _ => 0.0,
        })
        .sum();
    let drawn = measure_mesh(mesh, Element::Edge(k))?;
    let Measure::Edge { shape, at, .. } = drawn else {
        return None;
    };
    let circle = pieces.iter().find_map(|p| match p {
        Measure::Edge {
            shape: shape @ EdgeShape::Circle { .. },
            ..
        } => Some(shape.clone()),
        _ => None,
    });
    let mut shape = circle.unwrap_or(shape);
    if let EdgeShape::Circle { degrees, .. } = &mut shape {
        // Every arc's share of the turn.
        let sum: f64 = pieces
            .iter()
            .map(|p| match p {
                Measure::Edge {
                    shape: EdgeShape::Circle { degrees, .. },
                    ..
                } => *degrees,
                _ => 0.0,
            })
            .sum();
        if sum > 0.0 {
            *degrees = if (sum - 360.0).abs() < 1e-3 {
                360.0
            } else {
                sum
            };
        }
    }
    Some(Measure::Edge { length, shape, at })
}

/// The circle or arc through the points of a drawn line, if they all lie
/// on one; a line of few points is taken for a polygon, not a circle.
///
/// A cut may leave points in the middle of the chords: they say nothing of
/// the circle, so only the corners are asked.
fn drawn_circle(line: &[Point3]) -> Option<EdgeShape> {
    let mut corners: Vec<Point3> = Vec::with_capacity(line.len());
    for (i, p) in line.iter().enumerate() {
        let straight = corners.last().zip(line.get(i + 1)).is_some_and(|(a, b)| {
            let (u, v) = (*p - *a, *b - *p);
            u.dot(v) > 0.0 && u.cross(v).magnitude() <= 1e-3 * u.magnitude() * v.magnitude()
        });
        if !straight {
            corners.push(*p);
        }
    }
    circle_of(&corners).or_else(|| {
        // Cut through the facets of a wall, the line has points a little
        // inside the circle between those on it: the outer ones are the
        // circle, when none of the others is far from it.
        let closed = corners.first()?.distance(*corners.last()?) < 1e-3;
        if !closed || corners.len() < 13 {
            return None;
        }
        let count = (corners.len() - 1) as f64;
        let middle = Point3::origin()
            + corners[1..]
                .iter()
                .fold(Vector3::zero(), |sum, p| sum + p.to_vec())
                / count;
        let far = corners.iter().map(|p| middle.distance(*p));
        let radius = far.fold(0.0, f64::max);
        if corners.iter().any(|p| middle.distance(*p) < radius * 0.985) {
            return None;
        }
        let mut outer: Vec<Point3> = (corners.iter())
            .filter(|p| middle.distance(**p) >= radius * 0.999)
            .copied()
            .collect();
        let first = *outer.first()?;
        if first.distance(*outer.last()?) >= 1e-3 {
            outer.push(first);
        }
        circle_of(&outer)
    })
}

fn circle_of(line: &[Point3]) -> Option<EdgeShape> {
    let n = line.len();
    if n < 7 {
        return None;
    }
    let closed = line[0].distance(line[n - 1]) < 1e-3;
    // An open arc may end where another face cuts one of its chords, a
    // little inside the circle: the circle is found by the points between.
    let (a, b, c) = if closed {
        (line[0], line[n / 3], line[2 * (n / 3)])
    } else {
        (line[1], line[n / 2], line[n - 2])
    };
    let (ab, ac) = (b - a, c - a);
    let normal = ab.cross(ac);
    let n2 = normal.magnitude2();
    if n2 < 1e-12 {
        return None;
    }
    let centre =
        a + (normal.cross(ab) * ac.magnitude2() + ac.cross(normal) * ab.magnitude2()) / (2.0 * n2);
    let radius = centre.distance(a);
    let axis = normal.normalize();
    let slack = radius * 3e-3 + 1e-3;
    // How far a chord between two of the points dips inside the circle.
    let sag = line
        .windows(2)
        .map(|w| radius - centre.distance(w[0] + (w[1] - w[0]) / 2.0))
        .fold(0.0, f64::max);
    let on = line.iter().enumerate().all(|(i, p)| {
        let inside = radius - centre.distance(*p);
        let end = !closed && (i == 0 || i == n - 1);
        let most = if end { sag + slack } else { slack };
        (-slack..=most).contains(&inside) && (p - centre).dot(axis).abs() <= slack
    });
    if !on {
        return None;
    }
    let degrees: f64 = line
        .windows(2)
        .map(|w| {
            let (u, v) = (w[0] - centre, w[1] - centre);
            u.cross(v).magnitude().atan2(u.dot(v)).to_degrees()
        })
        .sum();
    // Long straight runs between far points are a polygon.
    if degrees / (n as f64 - 1.0) > 40.0 {
        return None;
    }
    Some(EdgeShape::Circle {
        centre: arr(centre),
        axis: vec3(axis),
        radius,
        degrees: if closed { 360.0 } else { degrees },
    })
}

/// Pieces of one surface as one face: `pieces` are (shape, area, centre).
fn whole_face(pieces: &[(FaceShape, f64, [f64; 3])], perimeter: f64) -> Option<Measure> {
    let (shape, _, first) = pieces.first()?;
    let (mut shape, first) = (shape.clone(), *first);
    let area: f64 = pieces.iter().map(|p| p.1).sum();
    let mut at = first;
    if pieces.len() > 1 {
        if let FaceShape::Cylinder {
            base, axis, height, ..
        } = &mut shape
        {
            // From the lowest end of any piece to the highest.
            let along = |p: [f64; 3]| (0..3).map(|i| (p[i] - base[i]) * axis[i]).sum::<f64>();
            let (mut lo, mut hi) = (0.0_f64, *height);
            for piece in pieces {
                if let FaceShape::Cylinder {
                    base: b,
                    axis: a,
                    height: h,
                    ..
                } = &piece.0
                {
                    let end = [0, 1, 2].map(|i| b[i] + a[i] * h);
                    lo = lo.min(along(*b)).min(along(end));
                    hi = hi.max(along(*b)).max(along(end));
                }
            }
            *base = [0, 1, 2].map(|i| base[i] + axis[i] * lo);
            *height = hi - lo;
        }
        // The strips of a curved wall are not one plane.
        if let FaceShape::Plane { normal, .. } = &shape {
            let turned = pieces.iter().any(|piece| {
                matches!(&piece.0, FaceShape::Plane { normal: other, .. }
                    if normal.iter().zip(other).map(|(a, b)| a * b).sum::<f64>() < 1.0 - 1e-6)
            });
            if turned {
                shape = FaceShape::Other;
            }
        }
        if let FaceShape::Plane { sides, point, .. } = &mut shape {
            *sides = None;
            at = [0, 1, 2].map(|i| {
                pieces.iter().map(|p| p.2[i] * p.1).sum::<f64>() / area.max(f64::MIN_POSITIVE)
            });
            *point = at;
        }
    }
    Some(Measure::Face {
        area,
        perimeter,
        shape,
        at,
    })
}

/// Sizes from a display mesh: lengths and areas by its pieces, circles by
/// fitting. Approximate.
pub fn measure_mesh(mesh: &Mesh, element: Element) -> Option<Measure> {
    match element {
        Element::Edge(k) => {
            let line: Vec<Point3> = mesh
                .edge_line(k)
                .iter()
                .map(|p| pt(p.map(f64::from)))
                .collect();
            let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
            let (first, last) = (*line.first()?, *line.last()?);
            let mut walked = 0.0;
            let mut at = first;
            for w in line.windows(2) {
                let s = w[0].distance(w[1]);
                if walked + s >= length / 2.0 && s > 0.0 {
                    at = w[0] + (w[1] - w[0]) * ((length / 2.0 - walked) / s);
                    break;
                }
                walked += s;
            }
            let chord = last - first;
            let straight = line.iter().all(|p| {
                chord.magnitude() > 0.0
                    && (p - first).cross(chord).magnitude() / chord.magnitude() <= length * 1e-4
            });
            let shape = if straight {
                EdgeShape::Line {
                    start: arr(first),
                    end: arr(last),
                }
            } else {
                drawn_circle(&line).unwrap_or(EdgeShape::Curve)
            };
            Some(Measure::Edge {
                length,
                shape,
                at: arr(at),
            })
        }
        Element::Face(k) => {
            let members = mesh.face_members(k);
            if members.is_empty() {
                return None;
            }
            let (mut area, mut at, mut normal) = (0.0, [0.0; 3], [0.0; 3]);
            let mut flat = true;
            let mut lies = None;
            for &m in &members {
                let info = mesh.face_info(m);
                // Flat only if every piece looks the same way.
                let way = *lies.get_or_insert(info.normal);
                let turn: f64 = way.iter().zip(info.normal).map(|(a, b)| a * b).sum();
                flat &= info.flat && turn > 1.0 - 1e-6;
                area += info.area;
                for (at, c) in at.iter_mut().zip(info.centre) {
                    *at += c * info.area;
                }
                normal = info.normal;
            }
            if area > 0.0 {
                at = at.map(|v| v / area);
            }
            Some(Measure::Face {
                area,
                perimeter: 0.0,
                shape: if flat {
                    FaceShape::Plane {
                        normal,
                        point: at,
                        sides: None,
                    }
                } else {
                    fit_cylinder(mesh, &members)
                        // One clean piece speaks for the wall when all the
                        // others lie on the same cylinder.
                        .or_else(|| {
                            members
                                .iter()
                                .filter_map(|&m| fit_cylinder(mesh, &[m]))
                                .find(|c| members.iter().all(|&m| c.holds(mesh, m)))
                                .map(|c| c.along(mesh, &members))
                        })
                        .map_or(FaceShape::Other, |c| c.shape())
                },
                at,
            })
        }
        Element::Vertex(k) => Some(Measure::Vertex {
            at: mesh.corners().get(k)?.map(f64::from),
        }),
    }
}

/// A line: a point and a unit direction.
fn line_of(m: &Measure) -> Option<(Point3, Vector3)> {
    match m {
        Measure::Edge {
            shape: EdgeShape::Line { start, end },
            ..
        } => {
            let d = v(*end) - v(*start);
            (d.magnitude() > 0.0).then(|| (pt(*start), d.normalize()))
        }
        Measure::Edge {
            shape: EdgeShape::Circle { centre, axis, .. },
            ..
        } => Some((pt(*centre), v(*axis))),
        Measure::Face {
            shape: FaceShape::Cylinder { base, axis, .. },
            ..
        } => Some((pt(*base), v(*axis))),
        _ => None,
    }
}

fn plane_of(m: &Measure) -> Option<(Point3, Vector3)> {
    match m {
        Measure::Face {
            shape: FaceShape::Plane { normal, point, .. },
            ..
        } => Some((pt(*point), v(*normal))),
        _ => None,
    }
}

fn point_of(m: &Measure) -> Option<Point3> {
    match m {
        Measure::Vertex { at } => Some(pt(*at)),
        Measure::Face {
            shape: FaceShape::Sphere { centre, .. },
            ..
        } => Some(pt(*centre)),
        Measure::Edge {
            shape: EdgeShape::Circle {
                centre, degrees, ..
            },
            ..
        } if *degrees >= 360.0 => Some(pt(*centre)),
        _ => None,
    }
}

/// The distance and angle between two measured parts: exact for points,
/// planes, lines and axes; otherwise between their label points.
pub fn between(a: &Measured, b: &Measured) -> Between {
    let exact = a.exact && b.exact;
    let (ma, mb) = (&a.measure, &b.measure);
    let label = |m: &Measure| match m {
        Measure::Edge { at, .. } | Measure::Face { at, .. } | Measure::Vertex { at } => pt(*at),
    };
    let angle_lines = |x: Vector3, y: Vector3| x.dot(y).abs().min(1.0).acos().to_degrees();
    let make = |from: Point3, to: Point3, angle: Option<f64>, exact: bool| Between {
        distance: from.distance(to),
        angle,
        from: arr(from),
        to: arr(to),
        exact,
    };
    // Plane and plane.
    if let (Some((pa, na)), Some((pb, nb))) = (plane_of(ma), plane_of(mb)) {
        let angle = na.dot(nb).clamp(-1.0, 1.0).acos().to_degrees();
        let parallel = na.cross(nb).magnitude() < 1e-9;
        let from = label(ma);
        if parallel {
            let to = from - nb * (from - pb).dot(nb);
            return make(from, to, Some(angle), exact);
        }
        let _ = pa;
        // Planes that cross: the angle, and the distance between labels.
        return make(label(ma), label(mb), Some(angle), false);
    }
    // Point and plane, either way round.
    for (x, y, flip) in [(ma, mb, false), (mb, ma, true)] {
        if let (Some(p), Some((q, n))) = (point_of(x), plane_of(y)) {
            let foot = p - n * (p - q).dot(n);
            let (from, to) = if flip { (foot, p) } else { (p, foot) };
            return make(from, to, None, exact);
        }
    }
    // Point and point.
    if let (Some(p), Some(q)) = (point_of(ma), point_of(mb)) {
        return make(p, q, None, exact);
    }
    // Line (or axis) and line.
    if let (Some((p, d)), Some((q, e))) = (line_of(ma), line_of(mb)) {
        let angle = angle_lines(d, e);
        let w = p - q;
        let cross = d.cross(e);
        let (from, to) = if cross.magnitude() < 1e-9 {
            // Parallel: across from p.
            (p, q + e * w.dot(e))
        } else {
            let (a, b, c) = (d.dot(d), d.dot(e), e.dot(e));
            let (dd, ee) = (d.dot(w), e.dot(w));
            let den = a * c - b * b;
            let s = (b * ee - c * dd) / den;
            let t = (a * ee - b * dd) / den;
            (p + d * s, q + e * t)
        };
        return make(from, to, Some(angle), exact);
    }
    // Line and plane.
    for (x, y, flip) in [(ma, mb, false), (mb, ma, true)] {
        if let (Some((p, d)), Some((q, n))) = (line_of(x), plane_of(y)) {
            let angle = 90.0 - angle_lines(d, n);
            let foot = p - n * (p - q).dot(n);
            let parallel = d.dot(n).abs() < 1e-9;
            let (from, to) = if flip { (foot, p) } else { (p, foot) };
            return make(from, to, Some(angle), exact && parallel);
        }
    }
    make(label(ma), label(mb), None, false)
}

#[cfg(test)]
mod axis_tests {
    #![allow(clippy::panic)]

    use super::*;

    #[test]
    fn needles_do_not_part_a_wall() {
        // A quarter of a ⌀6.8 wall in six flats, and the needles a cut
        // leaves on it: corners on the wall, leaning across it.
        let at = |angle: f64, z: f64| {
            [
                (3.4 * angle.cos()) as f32,
                (3.4 * angle.sin()) as f32,
                z as f32,
            ]
        };
        let mut mesh = Mesh::default();
        let mut add = |corners: [[f32; 3]; 3]| {
            for p in corners {
                mesh.indices.push(mesh.positions.len() as u32);
                mesh.positions.push(p);
            }
        };
        let step = std::f64::consts::FRAC_PI_2 / 6.0;
        for i in 0..6 {
            let (a, b) = (step * f64::from(i), step * f64::from(i + 1));
            add([at(a, 0.0), at(b, 0.0), at(b, 20.0)]);
            add([at(a, 0.0), at(b, 20.0), at(a, 20.0)]);
        }
        for k in 0..48 {
            let a = step * 0.5 + 0.02 * f64::from(k);
            add([at(a, 0.0), at(a + 0.02, 10.0), at(a + 0.0403, 20.0)]);
        }
        // Two pieces: the six flats below the middle of the arc and above.
        let count = (mesh.indices.len() / 3) as u32;
        mesh.faces = vec![(0, 6), (6, count)];
        let piece = |axis: Vector3| Cylinder {
            base: Point3::new(0.0, 0.0, 0.0),
            axis,
            radius: 3.4,
            height: 20.0,
        };
        let up = piece(Vector3::new(0.0, 0.0, 1.0));
        let tilted = piece(Vector3::new(0.006, 0.0, 1.0).normalize());
        assert!(!up.same(&tilted));
        assert!(one_wall(&mesh, &up, &tilted, [0, 1]));
        let wider = Cylinder {
            radius: 4.0,
            ..piece(Vector3::new(0.0, 0.0, 1.0))
        };
        assert!(!one_wall(&mesh, &up, &wider, [0, 1]));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod flat_tests {
    use super::*;

    #[test]
    fn a_face_a_hair_off_its_plane_is_not_a_vast_cylinder() {
        // A strip 20 by 20 whose middle stands a ten thousandth up.
        let mut mesh = Mesh::default();
        for x in [0.0_f32, 10.0, 20.0] {
            let z = if x == 10.0 { 1e-4 } else { 0.0 };
            mesh.positions.push([x, 0.0, z]);
            mesh.positions.push([x, 20.0, z]);
        }
        mesh.indices = vec![0, 2, 3, 0, 3, 1, 2, 4, 5, 2, 5, 3];
        assert!(fit_triangles(&mesh, 0..4, None).is_none());
    }

    #[test]
    fn a_face_of_thousands_of_strips_is_measured_on_its_mesh() {
        // A round wire bent along a quarter of a big circle.
        let circle = |r: f64| {
            (0..32)
                .map(|i| {
                    let at = |k: f64| {
                        let a = k / 32.0 * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    };
                    crate::profile::Segment::Line {
                        a: at(f64::from(i)),
                        b: at(f64::from((i + 1) % 32)),
                    }
                })
                .collect::<Vec<_>>()
        };
        let section = crate::profile::Profile {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
            outer: circle(5.0),
            holes: Vec::new(),
        };
        let path: Vec<[f64; 3]> = (0..=40)
            .map(|i| {
                let a = f64::from(i) / 40.0 * std::f64::consts::FRAC_PI_2;
                [100.0 * (1.0 - a.cos()), 0.0, 100.0 * a.sin()]
            })
            .collect();
        let body = section.sweep(&path).unwrap();
        let mesh = body.mesh(crate::mesh::DISPLAY_TOLERANCE);
        let many = (0..mesh.faces.len())
            .find(|&k| mesh.face_members(k).len() > MOST_PIECES)
            .unwrap();
        let measured = body.measure_on(Element::Face(many), &mesh).unwrap();
        assert!(!measured.exact);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod arc_tests {
    use super::*;
    use crate::body::{Boolean, Primitive};

    #[test]
    fn a_face_with_a_hole_and_its_rim_are_measured_by_formula() {
        let plate = Primitive::Box {
            size: [80.0, 80.0, 20.0],
        }
        .build([0.0; 3])
        .unwrap();
        let top = plate.mass_properties(0.01).max[2];
        let drill = Primitive::Cylinder {
            radius: 10.0,
            height: 60.0,
        }
        .build([40.0, 40.0, top - 40.0])
        .unwrap();
        let holed = plate.boolean(Boolean::Difference, &drill).unwrap();
        assert!(holed.is_exact());
        let mesh = holed.mesh(crate::mesh::DISPLAY_TOLERANCE);
        let face = (0..holed.face_count())
            .find(|&k| {
                let info = mesh.face_info(k);
                info.flat && info.normal[2] > 0.9 && (info.centre[2] - top).abs() < 1e-6
            })
            .unwrap();
        let measured = holed.measure_on(Element::Face(face), &mesh).unwrap();
        let Measure::Face {
            area, perimeter, ..
        } = measured.measure
        else {
            panic!("{measured:?}");
        };
        let pi = std::f64::consts::PI;
        assert!((area - (6400.0 - 100.0 * pi)).abs() < 1e-6, "{area}");
        assert!(
            (perimeter - (320.0 + 20.0 * pi)).abs() < 1e-6,
            "{perimeter}"
        );
    }

    #[test]
    fn each_hole_of_a_drilled_flange_is_one_face() {
        let mut flange = Primitive::Cylinder {
            radius: 55.0,
            height: 14.0,
        }
        .build([0.0; 3])
        .unwrap();
        for i in 0..8 {
            let angle = std::f64::consts::FRAC_PI_4 * f64::from(i);
            let drill = Primitive::Cylinder {
                radius: 4.25,
                height: 44.0,
            }
            .build([42.0 * angle.cos(), 42.0 * angle.sin(), -20.0])
            .unwrap();
            flange = flange.boolean(Boolean::Difference, &drill).unwrap();
        }
        let mesh = flange.mesh(crate::mesh::DISPLAY_TOLERANCE);
        let holes = mesh
            .face_roots()
            .filter(|&k| {
                matches!(
                    flange.measure_on(Element::Face(k), &mesh).unwrap().measure,
                    Measure::Face {
                        shape: FaceShape::Cylinder { radius, .. },
                        ..
                    } if (radius - 4.25).abs() < 0.05
                )
            })
            .count();
        assert_eq!(holes, 8);
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod chord_end_tests {
    use super::*;

    #[test]
    fn an_arc_ending_on_a_chord_is_still_an_arc() {
        let at = |degrees: f64, r: f64| {
            let t = degrees.to_radians();
            Point3::new(r * t.cos(), r * t.sin(), 0.0)
        };
        // Corners of a 16-sided round, ending a little along the next chords.
        let mut line: Vec<Point3> = (0..9).map(|i| at(f64::from(i) * 22.5, 6.0)).collect();
        line.insert(0, at(-6.0, 5.95));
        line.push(at(186.0, 5.95));
        let Some(EdgeShape::Circle { radius, centre, .. }) = drawn_circle(&line) else {
            panic!("not taken for an arc");
        };
        assert!((radius - 6.0).abs() < 1e-6 && centre[0].abs() < 1e-6 && centre[1].abs() < 1e-6);
        // Further inside than a chord dips is another curve.
        line[0] = at(-6.0, 5.6);
        assert!(drawn_circle(&line).is_none());
    }
}
