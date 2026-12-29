//! Classic (0.3.2) face division.
//!
//! Ported verbatim from the published 0.3.2 crate's `transversal::divide_face`:
//! projects each loop's edges into the face parameter domain, splits the face
//! into positively oriented pre-faces with their contained holes, and tags each
//! with its `and`/`or`/`unknown` status.

#![allow(clippy::many_single_char_names)]

use super::faces_classification::FacesClassification;
use super::loops_store::*;
use monstertruck_meshing::prelude::*;
use monstertruck_topology::*;
use rustc_hash::FxHashMap as HashMap;
use std::ops::Deref;

fn create_parameter_boundary<P, C, S>(
    face: &Face<P, C, S>,
    wire: &Wire<P, C>,
    polys: &mut HashMap<EdgeId<C>, PolylineCurve<P>>,
    tol: f64,
) -> Option<PolylineCurve<Point2>>
where
    P: Copy,
    C: BoundedCurve<Point = P> + ParameterDivision1D<Point = P> + ParametricCurve<Point = P>,
    S: Clone + SearchParameter<SurfaceParameter, Point = P> + ParametricSurface,
{
    let surface = face.surface();
    let pt = wire.front_vertex().unwrap().point();
    let mut p: Point2 = surface.search_parameter(pt, None, 100)?.into();
    // A start on the seam of a face that goes round may be found a whole
    // turn away from the rest of the loop; the middle of its first edge
    // says which turn is meant.
    let first = wire.front_edge()?.curve();
    let (t0, t1) = first.range_tuple();
    if seam_rules()
        && let Some(inside) = surface.search_parameter(first.subs((t0 + t1) / 2.0), None, 100)
    {
        p = same_turn(&surface, p, inside.into());
    }
    let vec = wire.edge_iter().try_fold(vec![p], |mut vec, edge| {
        let poly = polys.entry(edge.id()).or_insert_with(|| {
            let curve = edge.curve();
            let div = curve.parameter_division(curve.range_tuple(), tol).1;
            PolylineCurve(div)
        });
        let mut p = *vec.last().unwrap();
        let closure = |q: &P| -> Option<Point2> {
            // Past a pole of a turned face the point before is no guide:
            // the search from it fails, and one from nowhere does not.
            let found = surface
                .search_parameter(*q, Some(p.into()), 100)
                .or_else(|| {
                    seam_rules()
                        .then(|| surface.search_parameter(*q, None, 100))
                        .flatten()
                })?
                .into();
            p = if seam_rules() {
                same_turn(&surface, found, p)
            } else {
                found
            };
            Some(p)
        };
        let add: Option<Vec<Point2>> = match edge.orientation() {
            true => poly.iter().skip(1).map(closure).collect(),
            false => poly.iter().rev().skip(1).map(closure).collect(),
        };
        vec.append(&mut add?);
        Some(vec)
    })?;
    Some(PolylineCurve(vec))
}

thread_local! {
    static SEAM_RULES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the rules for seams, poles and nested holes are asked for.
pub(super) fn seam_rules() -> bool {
    SEAM_RULES.with(std::cell::Cell::get)
}

/// Runs `f` with the rules for faces that go round: a loop is kept to one
/// turn, a search lost at a pole is made again, and a hole goes to the
/// smallest face around it. They keep the walls of grooves and rings, and
/// spoil cuts made by a plain drill, so the caller says when.
pub fn with_seam_rules<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            SEAM_RULES.with(|k| k.set(self.0));
        }
    }
    let _back = Back(SEAM_RULES.with(|k| k.replace(true)));
    f()
}

/// `found` moved by whole periods of the surface to lie nearest `near`.
fn same_turn<S: ParametricSurface>(surface: &S, mut found: Point2, near: Point2) -> Point2 {
    if let Some(period) = surface.period_u() {
        found.x -= ((found.x - near.x) / period).round() * period;
    }
    if let Some(period) = surface.period_v() {
        found.y -= ((found.y - near.y) / period).round() * period;
    }
    found
}

#[derive(Clone, Debug)]
struct WireChunk<'a, C> {
    poly: PolylineCurve<Point2>,
    wire: &'a BoundaryWire<Point3, C>,
}

type FaceWithShapesOpStatus<C, S> = (Face<Point3, C, S>, ShapesOpStatus);
fn divide_one_face<C, S>(
    face: &Face<Point3, C, S>,
    loops: &Loops<Point3, C>,
    tol: f64,
) -> Option<Vec<FaceWithShapesOpStatus<C, S>>>
where
    C: BoundedCurve<Point = Point3>
        + ParameterDivision1D<Point = Point3>
        + ParametricCurve<Point = Point3>,
    S: Clone + SearchParameter<SurfaceParameter, Point = Point3> + ParametricSurface,
{
    let (mut pre_faces, mut negative_wires) = (Vec::new(), Vec::new());
    let mut map = HashMap::default();
    loops.iter().try_for_each(|wire| {
        let poly = create_parameter_boundary(face, wire, &mut map, tol)?;
        let area = poly.area();
        if area.abs() < tol {
            return Some(());
        }
        match area > 0.0 {
            true => pre_faces.push(vec![WireChunk { poly, wire }]),
            false => negative_wires.push(WireChunk { poly, wire }),
        }
        Some(())
    })?;
    negative_wires.into_iter().try_for_each(|chunk| {
        let pt = chunk.poly.front();
        // A hole belongs to the smallest face around it: with circles one
        // inside another the first face found may be the outermost. A face
        // as large as the hole is the hole's own other side, and is taken
        // only when nothing larger holds it. A face cancelled by an earlier
        // wire is empty and holds nothing.
        let hole = -chunk.poly.area();
        let around = || {
            pre_faces
                .iter()
                .enumerate()
                .filter_map(|(i, face)| Some((i, face.first()?)))
                .filter(|(_, c)| c.poly.include(pt))
                .map(|(i, c)| (i, c.poly.area()))
        };
        let idx = around()
            .filter(|&(_, area)| seam_rules() && area > hole + tol)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .or_else(|| around().next())
            .map(|(i, _)| i);
        if let Some(i) = idx {
            let outer_area = pre_faces[i][0].poly.area();
            let chunk_area = chunk.poly.area();
            // If the sum of areas is zero, the face is canceled.
            // This happens when an intersection loop exactly matches the face boundary.
            if (outer_area + chunk_area).abs() < tol {
                pre_faces[i].clear();
            } else {
                pre_faces[i].push(chunk);
            }
        }
        Some(())
    })?;
    let vec: Vec<_> = pre_faces
        .into_iter()
        .filter(|pre_face| !pre_face.is_empty())
        .map(|pre_face| {
            let surface = face.surface();
            let op = pre_face
                .iter()
                .find(|chunk| chunk.wire.status() != ShapesOpStatus::Unknown);
            let status = match op {
                Some(chunk) => chunk.wire.status(),
                None => ShapesOpStatus::Unknown,
            };
            let wires: Vec<Wire<Point3, C>> = pre_face
                .into_iter()
                .map(|chunk| chunk.wire.deref().clone())
                .collect();
            let mut new_face = Face::debug_new(wires, surface).ok()?;
            if !face.orientation() {
                new_face.invert();
            }
            Some((new_face, status))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(vec)
}

pub(super) fn divide_faces<C, S>(
    shell: &Shell<Point3, C, S>,
    loops_store: &LoopsStore<Point3, C>,
    tol: f64,
) -> Option<FacesClassification<Point3, C, S>>
where
    C: BoundedCurve<Point = Point3>
        + ParameterDivision1D<Point = Point3>
        + ParametricCurve<Point = Point3>,
    S: Clone + SearchParameter<SurfaceParameter, Point = Point3> + ParametricSurface,
{
    let mut res = FacesClassification::<Point3, C, S>::default();
    shell
        .iter()
        .zip(loops_store)
        .try_for_each(|(face, loops)| {
            if loops
                .iter()
                .all(|wire| wire.status() == ShapesOpStatus::Unknown)
            {
                res.push(face.clone(), ShapesOpStatus::Unknown);
            } else {
                let vec = divide_one_face(face, loops, tol)?;
                vec.into_iter()
                    .for_each(|(face, status)| res.push(face, status));
            }
            Some(())
        })?;
    Some(res)
}
