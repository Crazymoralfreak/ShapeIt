//! Pockets with a flat floor sunk straight into a flat face: blind holes,
//! counterbores round a hole that is there, milled recesses. A tool that
//! starts flush with the face, or goes round the centre of a hole in it, is
//! one the kernel gives up on. Only what is about the pocket changes here:
//! the face gets the pocket's outline, the holes in its floor get shorter.
//! One that comes out of a flat face across, as through a flange, ends there.

use std::collections::HashMap;

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Shape};
use crate::plates::faces_of;
use crate::seated::{Flat, clear, flat, inside, samples};

/// How far apart two points may be and still be one, mm.
const NEAR: f64 = 1e-6;

/// How far a pocket must be from every other face and edge, mm.
const CLEAR: f64 = 0.05;

type Plan = Vec<[f64; 2]>;

/// The pocket: its outline on the face and the levels along the face's
/// normal, measured from the face.
struct Pocket {
    plan: Plan,
    floor: f64,
    top: f64,
}

impl Pocket {
    /// The outlines of a face square to the pocket that stay in it, and the
    /// holes that are within the pocket; `None` when the pocket is not
    /// wholly on the face or touches an edge.
    fn sorted(&self, face: &Face, plan: &dyn Fn(&Wire) -> Plan) -> Option<(Vec<Wire>, Vec<Wire>)> {
        let mut wires: Vec<(Wire, Plan)> = (face.boundaries().into_iter())
            .map(|w| {
                let points = plan(&w);
                (w, points)
            })
            .collect();
        let size = |points: &Plan| {
            let x = span(points.iter().map(|p| p[0]));
            let y = span(points.iter().map(|p| p[1]));
            (x.1 - x.0) * (y.1 - y.0)
        };
        // The outer one first.
        wires.sort_by(|a, b| size(&b.1).total_cmp(&size(&a.1)));
        let (mut kept, mut holes) = (Vec::new(), Vec::new());
        for (k, (wire, points)) in wires.into_iter().enumerate() {
            let apart = points.iter().all(|p| clear(&self.plan, *p) > CLEAR)
                && self.plan.iter().all(|p| clear(&points, *p) > CLEAR);
            let around = inside(&points, *self.plan.first()?);
            if !apart || around != (k == 0) {
                return None;
            }
            if k > 0 && inside(&self.plan, *points.first()?) {
                holes.push(wire);
            } else {
                kept.push(wire);
            }
        }
        Some((kept, holes))
    }

    /// Whether `face` surely has nothing in the pocket or in the way to it.
    fn misses(&self, face: &Face, on: &Flat) -> bool {
        let at = |p: Point3| {
            let d = p - on.origin;
            [d.dot(on.u), d.dot(on.v), d.dot(on.normal)]
        };
        let mut points: Vec<Point3> = face.boundaries().iter().flat_map(samples).collect();
        let mut slack = CLEAR;
        if let Surface::Plane(plane) = face.surface() {
            let (origin, normal) = (plane.origin(), plane.normal());
            let sides = self.plan.iter().flat_map(|p| {
                [self.floor, self.top].map(|h| {
                    let q = on.origin + on.u * p[0] + on.v * p[1] + on.normal * h;
                    (q - origin).dot(normal)
                })
            });
            let (low, high) = span(sides);
            if low > CLEAR || high < -CLEAR {
                return true;
            }
        } else {
            const GRID: u32 = 16;
            let surface = face.surface();
            let (Some((u0, u1)), Some((v0, v1))) = surface.try_range_tuple() else {
                return false;
            };
            for k in 0..(GRID + 1) * (GRID + 1) {
                let part = |i: u32| f64::from(i) / f64::from(GRID);
                let (i, j) = (part(k % (GRID + 1)), part(k / (GRID + 1)));
                points.push(surface.subs(u0 + (u1 - u0) * i, v0 + (v1 - v0) * j));
            }
            let far = points.iter().map(|p| p.distance(points[0]));
            // A curved face may bulge past the points taken on it.
            slack += far.fold(0.0, f64::max) * 0.01;
        }
        let ours = [
            span(self.plan.iter().map(|p| p[0])),
            span(self.plan.iter().map(|p| p[1])),
            (self.floor, self.top),
        ];
        (0..3).any(|k| {
            let (low, high) = span(points.iter().map(|p| at(*p)[k]));
            low > ours[k].1 + slack || high < ours[k].0 - slack
        })
    }
}

fn span(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| {
        (low.min(v), high.max(v))
    })
}

/// `face` with these outlines, given as its own way round.
fn with_outlines(face: &Face, wires: Vec<Wire>) -> Option<Face> {
    if face.orientation() {
        return Face::try_new(wires, face.surface()).ok();
    }
    let wires = wires.iter().map(Wire::inverse).collect();
    Some(Face::try_new(wires, face.surface()).ok()?.inverse())
}

/// The rims of holes moved down to the floor of the pocket, each piece once
/// however many faces share it.
struct Lowered {
    by: Vector3,
    corners: HashMap<VertexId, Vertex>,
    rims: HashMap<EdgeId, Edge>,
    /// Straight down a hole's wall, from the floor on.
    sides: HashMap<EdgeId, Edge>,
}

impl Lowered {
    fn corner(&mut self, v: &Vertex) -> Vertex {
        let moved = || builder::vertex(v.point() + self.by);
        self.corners.entry(v.id()).or_insert_with(moved).clone()
    }

    fn rim(&mut self, edge: &Edge) -> Option<Edge> {
        if !self.rims.contains_key(&edge.id()) {
            let (a, b) = (
                self.corner(edge.absolute_front()),
                self.corner(edge.absolute_back()),
            );
            let curve = (edge.curve()).transformed(Matrix4::from_translation(self.by));
            self.rims
                .insert(edge.id(), Edge::try_new(&a, &b, curve).ok()?);
        }
        let rim = self.rims.get(&edge.id())?;
        Some(if edge.orientation() {
            rim.clone()
        } else {
            rim.inverse()
        })
    }

    /// What is left of `edge`, which goes down from the rim.
    fn side(&mut self, edge: &Edge) -> Option<Edge> {
        let (top, foot) = (edge.front(), edge.back());
        let (way, down) = (foot.point() - top.point(), self.by.normalize());
        let curve = edge.oriented_curve();
        let (from, to) = curve.range_tuple();
        let straight = [0.0, 0.25, 0.5, 0.75, 1.0].iter().all(|k| {
            let p = curve.subs(from + (to - from) * k) - top.point();
            (p - down * p.dot(down)).magnitude() < NEAR
        });
        if !straight || way.dot(down) < self.by.magnitude() + CLEAR {
            return None;
        }
        let from = self.corner(top);
        Some(
            (self.sides.entry(edge.id()))
                .or_insert_with(|| builder::line(&from, foot))
                .clone(),
        )
    }

    /// A piece of a hole's wall under `rim`, shorter by the pocket.
    fn wall(&mut self, face: &Face, rim: EdgeId) -> Option<Face> {
        let [wire] = <[Wire; 1]>::try_from(face.boundaries()).ok()?;
        let mut edges: Vec<Edge> = wire.edge_iter().cloned().collect();
        let first = edges.iter().position(|e| e.id() == rim)?;
        edges.rotate_left(first);
        let [top, down, foot, up] = <[Edge; 4]>::try_from(edges).ok()?;
        let wire = [
            self.rim(&top)?,
            self.side(&down)?,
            foot,
            self.side(&up.inverse())?.inverse(),
        ];
        with_outlines(face, vec![wire.into_iter().collect()])
    }
}

/// The faces of `solid` with the pocket `tool` makes in one of them.
fn sunk(solid: &Solid, tool: &Shell) -> Option<Solid> {
    let shells = solid.boundaries();
    let mut normals: Vec<Vector3> = Vec::new();
    for face in tool.face_iter() {
        if let Surface::Plane(plane) = face.oriented_surface() {
            normals.push(plane.normal());
        }
    }
    for axis in normals {
        let Some((above, below)) = faces_of(tool, axis) else {
            continue;
        };
        for (k, shell) in shells.iter().enumerate() {
            for (i, face) in shell.face_iter().enumerate() {
                let square = matches!(face.oriented_surface(), Surface::Plane(p)
                    if p.normal().dot(axis) > 1.0 - 1e-9);
                if square && let Some(made) = sunk_in(shells, (k, i), (&above, &below)) {
                    return Some(made);
                }
            }
        }
    }
    None
}

fn sunk_in(
    shells: &[Shell],
    (shell, index): (usize, usize),
    (above, below): (&Face, &Face),
) -> Option<Solid> {
    let face = &shells[shell][index];
    let on = flat(face)?;
    let level = |cap: &Face| {
        let wires = cap.boundaries();
        let p = wires.first()?.front_vertex()?.point();
        Some((p - on.origin).dot(on.normal))
    };
    let [outline] = <[Wire; 1]>::try_from(above.boundaries()).ok()?;
    let plan = |wire: &Wire| -> Plan {
        let points = samples(wire).into_iter().map(|p| p - on.origin);
        points.map(|d| [d.dot(on.u), d.dot(on.v)]).collect()
    };
    let pocket = Pocket {
        plan: plan(&outline),
        floor: level(below)?,
        top: level(above)?,
    };
    if pocket.top < -NEAR || pocket.floor > -CLEAR {
        return None;
    }
    let (mut kept, holes) = pocket.sorted(face, &plan)?;
    // The flat face across that it comes out of, and how deep that is.
    let mut exit: Option<(usize, usize, f64, Vec<Wire>)> = None;
    if holes.is_empty() {
        for (k, other) in shells.iter().enumerate() {
            for (i, f) in other.face_iter().enumerate() {
                let across = matches!(f.oriented_surface(), Surface::Plane(p)
                    if p.normal().dot(on.normal) < -1.0 + 1e-9);
                let Some(deep) = across.then(|| level(f)).flatten() else {
                    continue;
                };
                if deep < pocket.floor - NEAR || deep > -CLEAR {
                    continue;
                }
                if let Some((rest, none)) = pocket.sorted(f, &plan)
                    && none.is_empty()
                    && exit.replace((k, i, deep, rest)).is_some()
                {
                    // Out of one wall and through another.
                    return None;
                }
            }
        }
    }
    let depth = exit.as_ref().map_or(pocket.floor, |e| e.2);

    let mut lowered = Lowered {
        by: on.normal * depth,
        corners: HashMap::new(),
        rims: HashMap::new(),
        sides: HashMap::new(),
    };
    let rims: Vec<EdgeId> = (holes.iter().flat_map(|w| w.edge_iter()))
        .map(Edge::id)
        .collect();
    let mut shortened = 0;
    let mut made: Vec<Vec<Face>> = Vec::new();
    for (k, other) in shells.iter().enumerate() {
        let mut faces = Vec::new();
        for (i, f) in other.face_iter().enumerate() {
            let out = exit.as_ref().is_some_and(|e| (e.0, e.1) == (k, i));
            if out || (k, i) == (shell, index) {
                continue;
            }
            let wires = f.boundaries();
            let mut edges = wires.iter().flat_map(|w| w.edge_iter());
            if let Some(rim) = edges.find(|e| rims.contains(&e.id())) {
                faces.push(lowered.wall(f, rim.id())?);
                shortened += 1;
            } else if pocket.misses(f, &on) {
                faces.push(f.clone());
            } else {
                return None;
            }
        }
        made.push(faces);
    }
    if shortened != rims.len() {
        return None;
    }

    // The wall of the pocket, from the face down.
    let rim = builder::translated(&outline, on.normal * -pocket.top);
    let side: Shell = builder::extrude(&rim, on.normal * depth);
    let ends = side.extract_boundaries();
    let [a, b] = ends.as_slice() else {
        return None;
    };
    let height = |w: &Wire| {
        let p = w.front_vertex()?.point();
        Some((p - on.origin).dot(on.normal))
    };
    let (mouth, foot) = if height(a)? > height(b)? {
        (a, b)
    } else {
        (b, a)
    };
    // The way round of a hole in the face, and the wall to go with it.
    let signed = |w: &Wire| {
        let p = plan(w);
        let next = |i: usize| p[(i + 1) % p.len()];
        (0..p.len())
            .map(|i| p[i][0] * next(i)[1] - next(i)[0] * p[i][1])
            .sum::<f64>()
    };
    // The rim of the wall runs against the edge of the face it meets.
    let turned = signed(mouth) < 0.0;
    let as_wall = |w: &Wire| if turned { w.inverse() } else { w.clone() };
    let (mouth, foot) = (as_wall(mouth), as_wall(foot));
    let faces = made.get_mut(shell)?;
    faces.extend(
        side.face_iter()
            .map(|f| if turned { f.inverse() } else { f.clone() }),
    );
    kept.push(mouth.inverse());
    faces.push(with_outlines(face, kept)?);
    if let Some((k, i, _, mut rest)) = exit {
        rest.push(foot.inverse());
        let across = with_outlines(&shells[k][i], rest)?;
        made.get_mut(k)?.push(across);
    } else {
        // The floor: the foot of the wall round it, the holes in it.
        let mut floor = vec![foot.inverse()];
        for hole in &holes {
            let lowered: Option<Vec<Edge>> = hole.edge_iter().map(|e| lowered.rim(e)).collect();
            floor.push(lowered?.into_iter().collect());
        }
        let floor: Face = builder::try_attach_plane(floor).ok()?;
        let up = floor.oriented_surface().normal(0.0, 0.0).dot(on.normal);
        (up > 0.0).then(|| faces.push(floor))?;
    }
    let made: Vec<Shell> = (made.into_iter())
        .map(|faces| faces.into_iter().collect())
        .collect();
    (made.iter())
        .all(|s| s.shell_condition() == ShellCondition::Closed)
        .then(|| Solid::new(made))
}

impl Body {
    /// This body with the flat-floored pockets the parts of `tool` sink in
    /// its flat faces, each clear of everything but the holes that end in
    /// its floor; `None` when that is not what the two are.
    pub(crate) fn pocketed(&self, tool: &Body) -> Option<Body> {
        let (Shape::Exact(solid), Shape::Exact(cutter)) = (&self.shape, &tool.shape) else {
            return None;
        };
        let mut parts = cutter.boundaries().iter();
        let made = parts.try_fold(solid.clone(), |solid, part| sunk(&solid, part))?;
        let made = Body::checked(made).ok()?;
        self.sound(tool, Boolean::Difference, &made).then_some(made)
    }
}
