//! Direct changes to faces (plan phase 4): offsetting flat and round
//! faces, deleting a round hole, and drafting flat faces. Each face is
//! named by a point on it, so the change survives a rebuild that
//! renumbers faces.

use std::collections::HashSet;

use monstertruck_modeling::*;

use crate::body::{Body, Boolean, Primitive, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::End;
use crate::measure::{Element, FaceShape, Measure};
use crate::mesh::DISPLAY_TOLERANCE;

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

/// Where a face is, as far as these tools need.
pub(crate) enum Kind {
    Flat,
    /// A round face; `convex` when it bulges out (a boss), not in (a hole).
    Round {
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        height: f64,
        convex: bool,
    },
}

/// A point on the wall of a round face: halfway up, to one side.
fn at_of(base: [f64; 3], axis: [f64; 3], radius: f64, height: f64) -> [f64; 3] {
    let a = Vector3::new(axis[0], axis[1], axis[2]);
    let other = if a.x.abs() < 0.9 {
        Vector3::unit_x()
    } else {
        Vector3::unit_y()
    };
    let out = a.cross(other).normalize();
    add(add(base, axis, height / 2.0), [out.x, out.y, out.z], radius)
}

fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A round hole taken out of a body without a boolean: its wall (and the
/// bottom of a blind one) removed and the openings closed over.
struct Unholed {
    body: Body,
    /// Whether the hole was open at its lower end and at its upper one.
    open: [bool; 2],
    /// How far the point of the drill goes beyond the wall at each end, in
    /// radii of the hole.
    point: [f64; 2],
    /// How much deeper than its bottom at each end the hole is to be cut
    /// again, to go through all that filled it.
    deeper: [f64; 2],
}

impl Unholed {
    /// The tool that cuts a hole of `radius` here again, longer than the
    /// old one at its open ends so that no cap lies on a face.
    fn tool(&self, base: [f64; 3], axis: [f64; 3], height: f64, radius: f64) -> Result<Body> {
        let spare = 0.05 + radius * 0.05;
        let more = [0, 1].map(|end| {
            if self.open[end] {
                spare
            } else {
                self.deeper[end]
            }
        });
        pin(base, axis, height, radius, more, self.point)
    }
}

/// A round pin from `base`, `height` long and `more` at each end, with
/// points that go `point` radii further.
fn pin(
    base: [f64; 3],
    axis: [f64; 3],
    height: f64,
    radius: f64,
    [low, high]: [f64; 2],
    point: [f64; 2],
) -> Result<Body> {
    if point.iter().all(|p| *p <= 1e-3) {
        return Body::tube(
            add(base, axis, -low),
            axis,
            height + low + high,
            0.0,
            radius,
        );
    }
    // An end without a point is flat.
    let [down, up] = point.map(|p| if p > 1e-3 { p * radius } else { 0.0 });
    let section = [
        [0.0, height + high + up],
        [radius, height + high],
        [radius, -low],
        [0.0, -low - down],
    ];
    Ok(crate::hole::turned(&section)?
        .z_onto(Vector3::new(axis[0], axis[1], axis[2]))?
        .translated(base))
}

/// The corners of the triangles of face `k`.
fn mesh_points(mesh: &crate::Mesh, k: usize) -> impl Iterator<Item = [f64; 3]> + '_ {
    let (start, end) = mesh.faces.get(k).copied().unwrap_or((0, 0));
    (mesh.indices)
        .get(3 * start as usize..3 * end as usize)
        .unwrap_or(&[])
        .iter()
        .filter_map(|&i| Some(mesh.positions.get(i as usize)?.map(f64::from)))
}

/// Whether the outward normal of face `k` points away from its axis.
pub(crate) fn bulges(mesh: &crate::Mesh, k: usize, base: [f64; 3], axis: [f64; 3]) -> Result<bool> {
    let &(start, end) = mesh
        .faces
        .get(k)
        .ok_or_else(|| CoreError::new(ErrorKind::InvalidResult, "the face is gone"))?;
    let mut sum = 0.0;
    for t in start..end {
        let Some(c) = mesh.indices.get(3 * t as usize..3 * t as usize + 3) else {
            continue;
        };
        let p = [0, 1, 2].map(|i| mesh.positions[c[i] as usize].map(f64::from));
        let u = [0, 1, 2].map(|i| p[1][i] - p[0][i]);
        let v = [0, 1, 2].map(|i| p[2][i] - p[0][i]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let mid = [0, 1, 2].map(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
        let off = [0, 1, 2].map(|i| mid[i] - base[i]);
        let radial = add(off, axis, -dot(off, axis));
        sum += dot(n, radial);
    }
    Ok(sum > 0.0)
}

impl Body {
    /// `None` when the hole is not a plain one: the wall does not meet
    /// whole openings across its axis, as when another hole crosses it.
    fn unholed(&self, k: usize, base: [f64; 3], axis: [f64; 3], height: f64) -> Option<Unholed> {
        let mesh = self.mesh(DISPLAY_TOLERANCE);
        self.unholed_wall(&mesh, k, base, axis, height)
    }

    /// The same with the mesh whose face `k` is the hole's wall at hand.
    fn unholed_wall(
        &self,
        mesh: &crate::Mesh,
        k: usize,
        base: [f64; 3],
        axis: [f64; 3],
        height: f64,
    ) -> Option<Unholed> {
        let solid = match &self.shape {
            Shape::Exact(solid) => solid,
            Shape::Faceted(facets) => {
                let wall: Vec<u32> = mesh.face_members(k).into_iter().map(|i| i as u32).collect();
                let (facets, open, point) = facets.unholed(&wall, base, axis, height)?;
                return Some(Unholed {
                    deeper: [0.0; 2],
                    body: Body {
                        shown: Default::default(),
                        shape: Shape::Faceted(facets),
                    },
                    open,
                    point,
                });
            }
        };
        let [shell] = solid.boundaries().as_slice() else {
            return None;
        };
        let mut wall = mesh.face_members(k);
        let faces: Vec<&Face> = shell.face_iter().collect();
        let edges_of = |i: usize| {
            faces[i]
                .absolute_boundaries()
                .iter()
                .flat_map(|w| w.edge_iter())
                .map(|e| e.id())
                .collect::<Vec<_>>()
        };
        let mut gone: HashSet<_> = wall.iter().flat_map(|&i| edges_of(i)).collect();
        // The bottom of a blind hole: faces with nothing but the wall round
        // them, no wider than it.
        let mut reach = crate::facets::Reach::default();
        for &i in &wall {
            reach.wall(mesh_points(mesh, i), base, axis);
        }
        // Such a bottom may be of several faces, as the point of a drill is.
        let edges: Vec<Vec<_>> = (0..faces.len()).map(edges_of).collect();
        let sides: HashSet<_> = gone.clone();
        let mut met: HashSet<usize> = wall.iter().copied().collect();
        for start in 0..faces.len() {
            if met.contains(&start) || !edges[start].iter().any(|e| sides.contains(e)) {
                continue;
            }
            met.insert(start);
            let mut piece = vec![start];
            let mut at = 0;
            while at < piece.len() {
                let own = &edges[piece[at]];
                at += 1;
                for (i, theirs) in edges.iter().enumerate() {
                    if !met.contains(&i)
                        && theirs.iter().any(|e| !sides.contains(e) && own.contains(e))
                    {
                        met.insert(i);
                        piece.push(i);
                    }
                }
            }
            let inside =
                (piece.iter()).all(|&i| mesh_points(mesh, i).all(|p| reach.holds(p, base, axis)));
            if inside {
                for i in piece {
                    gone.extend(edges[i].iter().copied());
                    reach.bottom(mesh_points(mesh, i), base, axis);
                    wall.push(i);
                }
            }
        }
        let mut kept = Vec::new();
        let mut open = [false; 2];
        for (i, face) in faces.iter().enumerate() {
            if wall.contains(&i) {
                continue;
            }
            let mut wires = Vec::new();
            for wire in face.absolute_boundaries() {
                let touched = wire.edge_iter().filter(|e| gone.contains(&e.id())).count();
                if touched == 0 {
                    wires.push(wire.clone());
                    continue;
                }
                if touched != wire.len() {
                    return None;
                }
                // An opening of the hole, at one end or the other.
                let p = wire.front_vertex()?.point();
                let along: f64 = [p.x, p.y, p.z]
                    .iter()
                    .zip(base)
                    .zip(axis)
                    .map(|((p, b), a)| (p - b) * a)
                    .sum();
                open[usize::from(along > height / 2.0)] = true;
            }
            if wires.is_empty() {
                return None;
            }
            let mut whole = Face::try_new(wires, face.surface()).ok()?;
            if !face.orientation() {
                whole.invert();
            }
            kept.push(whole);
        }
        if open == [false; 2] {
            return None;
        }
        let solid = Solid::try_new(vec![kept.into_iter().collect::<Shell>()]).ok()?;
        Some(Unholed {
            body: Body::checked(solid).ok()?,
            open,
            point: reach.point(height),
            deeper: [0.0; 2],
        })
    }

    pub(crate) fn face_kind(&self, at: [f64; 3], reach: f64) -> Result<(usize, Kind)> {
        self.face_kind_on(&self.mesh(DISPLAY_TOLERANCE), at, reach)
    }

    /// The same with the mesh at [`DISPLAY_TOLERANCE`] at hand: making it
    /// is by far the longest part.
    pub(crate) fn face_kind_on(
        &self,
        mesh: &crate::Mesh,
        at: [f64; 3],
        reach: f64,
    ) -> Result<(usize, Kind)> {
        let (k, gap) = self
            .face_near_on(mesh, at)
            .ok_or_else(|| bad("the body has no faces"))?;
        if gap > reach {
            return Err(lost());
        }
        match self.measure_on(Element::Face(k), mesh)?.measure {
            Measure::Face {
                shape: FaceShape::Plane { .. },
                ..
            } => Ok((k, Kind::Flat)),
            Measure::Face {
                shape:
                    FaceShape::Cylinder {
                        base,
                        axis,
                        radius,
                        height,
                    },
                ..
            } => {
                let convex = bulges(mesh, k, base, axis)?;
                Ok((
                    k,
                    Kind::Round {
                        base,
                        axis,
                        radius,
                        height,
                        convex,
                    },
                ))
            }
            _ => Err(bad("the face at the point given is neither flat nor round")),
        }
    }

    /// A round body along `axis` from `base`, `height` long, between radii
    /// `inner` (0: solid) and `outer`.
    pub(crate) fn tube(
        base: [f64; 3],
        axis: [f64; 3],
        height: f64,
        inner: f64,
        outer: f64,
    ) -> Result<Body> {
        let place = |b: Body| -> Result<Body> {
            Ok(b.z_onto(Vector3::new(axis[0], axis[1], axis[2]))?
                .translated(base))
        };
        let outer = place(
            Primitive::Cylinder {
                radius: outer,
                height,
            }
            .build([0.0; 3])?,
        )?;
        if inner <= 1e-9 {
            return Ok(outer);
        }
        let inner = place(
            Primitive::Cylinder {
                radius: inner,
                height,
            }
            .build([0.0; 3])?,
        )?;
        outer.boolean(Boolean::Difference, &inner)
    }

    /// Moves each face at `points` along its outward normal by `distance`
    /// (negative: into the body). A flat face is pushed or pulled; a round
    /// face keeps its axis and changes its radius.
    pub fn offset_faces(&self, points: &[[f64; 3]], distance: f64, reach: f64) -> Result<Body> {
        if points.is_empty() {
            return Err(bad("name at least one face"));
        }
        if !distance.is_finite() || distance.abs() < 1e-6 {
            return Err(bad("the distance must be a number other than zero"));
        }
        // Each face is found on the body as given: a body made by a
        // boolean may be a mesh, whose faces cannot be pushed.
        // The flat faces' slabs are joined first and change the body in
        // one boolean.
        let mut slabs: Option<(Body, Boolean)> = None;
        let mut round = Vec::new();
        // One mesh for all the faces: making it is the long part.
        let mesh = self.mesh(DISPLAY_TOLERANCE);
        for &at in points {
            let (k, kind) = self.face_kind_on(&mesh, at, reach)?;
            match kind {
                Kind::Flat => {
                    let (slab, operation) = self.slab(at, distance, reach)?;
                    slabs = Some(match slabs {
                        None => (slab, operation),
                        Some((all, _)) => (all.boolean(Boolean::Union, &slab)?, operation),
                    });
                }
                kind => round.push((k, kind)),
            }
        }
        // Filling a hole of a mesh leaves the numbers of the other faces,
        // until a boolean gives them out anew.
        let mut numbered = !self.is_exact() && slabs.is_none();
        let mut body = match slabs {
            Some((slab, operation)) => self.boolean(operation, &slab)?,
            None => self.clone(),
        };
        // Holes of a mesh are filled one by one, which is cheap, and cut
        // again together: each boolean goes over the whole body.
        let mut tools: Vec<Body> = Vec::new();
        for (k, kind) in round {
            if let Kind::Round {
                base,
                axis,
                radius,
                height,
                convex,
            } = &kind
            {
                let wide = Self::tube(*base, *axis, *height, 0.0, radius + distance.abs())?;
                let near = |t: &Body| crate::body::overlap(t.bounding_box(), wide.bounding_box());
                if *convex || tools.iter().any(near) {
                    numbered &= tools.is_empty() && !*convex;
                    body = body.cut_all(&mut tools)?;
                }
            }
            body = match kind {
                Kind::Flat => body,
                Kind::Round {
                    base,
                    axis,
                    radius,
                    height,
                    convex,
                } => {
                    let new = if convex {
                        radius + distance
                    } else {
                        radius - distance
                    };
                    if new < 1e-3 {
                        return Err(bad("the round face would have no radius left"));
                    }
                    if convex {
                        // A boss: a cylinder of the new radius joined, or a
                        // ring round it cut away.
                        if distance > 0.0 {
                            body.boolean(
                                Boolean::Union,
                                &Self::tube(base, axis, height, 0.0, new)?,
                            )?
                        } else {
                            let ring = Self::tube(base, axis, height, new, radius * 1.02 + 0.01)?;
                            body.boolean(Boolean::Difference, &ring)?
                        }
                    } else if let Some(solid) = if numbered {
                        body.unholed_wall(&mesh, k, base, axis, height)
                    } else {
                        body.face_near(at_of(base, axis, radius, height))
                            .and_then(|(k, _)| body.unholed(k, base, axis, height))
                    } {
                        let tool = solid.tool(base, axis, height, new)?;
                        if solid.body.is_exact() {
                            numbered = false;
                            solid.body.boolean(Boolean::Difference, &tool)?
                        } else {
                            tools.push(tool);
                            solid.body
                        }
                    } else {
                        // A hole: filled, then cut again at the new radius.
                        numbered = false;
                        body = body.cut_all(&mut tools)?;
                        let k = body.face_kind(at_of(base, axis, radius, height), reach)?.0;
                        let filled = body.plugged(k, base, axis, radius, height)?;
                        let cut = filled.tool(base, axis, height, new)?;
                        filled.body.boolean(Boolean::Difference, &cut)?
                    }
                }
            };
        }
        body.cut_all(&mut tools)
    }

    /// Cuts all the `tools`, clear of each other, and empties the list.
    fn cut_all(&self, tools: &mut Vec<Body>) -> Result<Body> {
        let done = match tools.as_slice() {
            [] => self.clone(),
            [one] => self.boolean(Boolean::Difference, one)?,
            many => {
                let all = Body::together(&many.iter().collect::<Vec<_>>(), self)?;
                self.boolean(Boolean::Difference, &all)?
            }
        };
        tools.clear();
        Ok(done)
    }

    /// Moves the round hole whose face is at `at`, keeping its size: the
    /// old one is filled and a new one cut `by` millimetres away. Only the
    /// part of `by` across the hole's axis counts.
    pub fn move_hole(&self, at: [f64; 3], by: [f64; 3], reach: f64) -> Result<Body> {
        let (
            k,
            Kind::Round {
                base,
                axis,
                radius,
                height,
                convex: false,
            },
        ) = self.face_kind(at, reach)?
        else {
            return Err(CoreError::new(
                ErrorKind::Unsupported,
                "only a hole can be moved this way",
            ));
        };
        let along = dot(by, axis);
        let across = add(by, axis, -along);
        if !across.iter().all(|v| v.is_finite()) || dot(across, across) < 1e-12 {
            return Err(bad("the hole would not move"));
        }
        let to = add(base, across, 1.0);
        if let Some(solid) = self.unholed(k, base, axis, height) {
            return solid
                .body
                .boolean(Boolean::Difference, &solid.tool(to, axis, height, radius)?);
        }
        let filled = self.plugged(k, base, axis, radius, height)?;
        let cut = filled.tool(to, axis, height, radius)?;
        filled.body.boolean(Boolean::Difference, &cut)
    }

    /// The hole whose wall is face `k` filled along its wall, when another
    /// hole crosses it or it cannot be taken out otherwise.
    fn plugged(
        &self,
        k: usize,
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        height: f64,
    ) -> Result<Unholed> {
        let (ends, base, height) = match &self.shape {
            Shape::Faceted(facets) => {
                let mesh = self.mesh(DISPLAY_TOLERANCE);
                let wall: Vec<u32> = mesh.face_members(k).into_iter().map(|i| i as u32).collect();
                // The mesh shown is in single precision: a plug that ends
                // where it does would leave a step too small to see but
                // drawn as a line.
                let [low, high] = facets.reach_along(&wall, base, axis);
                let (base, height) = if low.abs() < 1e-3 && (high - height).abs() < 1e-3 {
                    (add(base, axis, low), high - low)
                } else {
                    (base, height)
                };
                let ends = facets.ends(&wall, base, axis, radius, height);
                (ends, base, height)
            }
            Shape::Exact(_) => ([End::Other; 2], base, height),
        };
        // An end that opens in a flat face is closed with that very face: a
        // plug level with it would leave its outline there. When another
        // hole is too near for it, the end is drawn up to the face.
        let near = ends.map(|end| match end {
            End::Open { .. } => End::Open { whole: false },
            other => other,
        });
        match self.plugged_to(ends, base, axis, radius, height) {
            Ok(Some(done)) => Ok(done),
            Err(e) if near == ends => Err(e),
            _ => self
                .plugged_to(near, base, axis, radius, height)?
                .ok_or_else(lost),
        }
    }

    /// One way to fill a hole with a plug: at a whole rim it stops short
    /// and the shallow pocket left is closed. At another opening it stops a
    /// hair short, as two faces in one plane are what a boolean is worst
    /// at, and is then drawn up to the face; into a bottom it goes a hair
    /// deep. `None` when a pocket cannot be closed.
    fn plugged_to(
        &self,
        ends: [End; 2],
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        height: f64,
    ) -> Result<Option<Unholed>> {
        // A little wider than the hole, so it reaches into the material
        // round it.
        let wide = radius * 1.02 + 0.01;
        let short = (height * 0.1).min(0.5);
        let hair = (height * 1e-5).min(1e-4);
        let more = ends.map(|end| match end {
            End::Open { whole: true } => -short,
            End::Open { whole: false } => -hair,
            End::Bottom { .. } => hair,
            End::Other => 0.0,
        });
        let point = ends.map(|end| match end {
            End::Bottom { point } => point,
            _ => 0.0,
        });
        let mut body =
            self.boolean(Boolean::Union, &pin(base, axis, height, wide, more, point)?)?;
        let starts = [base, add(base, axis, height - short)];
        let levels = [base, add(base, axis, height)];
        for ((end, start), level) in ends.into_iter().zip(starts).zip(levels) {
            match end {
                End::Open { whole: true } => {
                    let closed = body
                        .face_near(at_of(start, axis, radius, short))
                        .and_then(|(k, _)| body.unholed(k, start, axis, short));
                    match closed {
                        Some(closed) => body = closed.body,
                        None => return Ok(None),
                    }
                }
                End::Open { whole: false } => {
                    if let Shape::Faceted(facets) = &body.shape
                        && let Some(flat) = facets.levelled(level, axis, wide, hair)
                    {
                        body = Body {
                            shown: Default::default(),
                            shape: Shape::Faceted(flat),
                        };
                    }
                }
                End::Bottom { .. } | End::Other => {}
            }
        }
        if let Shape::Faceted(facets) = &mut body.shape {
            facets.renumber();
        }
        Ok(Some(Unholed {
            body,
            open: ends.map(|end| matches!(end, End::Open { .. })),
            point,
            deeper: ends.map(|end| match end {
                End::Bottom { .. } => hair * 2.0,
                _ => 0.0,
            }),
        }))
    }

    /// Fills each round hole whose face is at `points`, as long as its
    /// round face, with the drill point at the end of a blind one.
    pub fn delete_faces(&self, points: &[[f64; 3]], reach: f64) -> Result<Body> {
        if points.is_empty() {
            return Err(bad("name at least one face"));
        }
        let mut body = self.clone();
        for &at in points {
            // Found on the body as it is by now.
            let (k, kind) = body.face_kind(at, reach)?;
            // A flat face, such as a chamfer: the faces round it are run
            // on until they meet.
            if matches!(kind, Kind::Flat) {
                body = body.replanned(&[(at, None)], reach)?;
                continue;
            }
            let Kind::Round {
                base,
                axis,
                radius,
                height,
                convex: false,
            } = kind
            else {
                return Err(CoreError::new(
                    ErrorKind::Unsupported,
                    "a flat face or the round face of a hole can be deleted",
                ));
            };
            if let Some(solid) = body.unholed(k, base, axis, height) {
                body = solid.body;
                if let Shape::Faceted(facets) = &mut body.shape {
                    facets.renumber();
                }
                continue;
            }
            body = body.plugged(k, base, axis, radius, height)?.body;
        }
        Ok(body)
    }

    /// Tilts each flat face at `points` by `degrees` (up to 45) towards the
    /// inside, or outwards when negative, about the line where it meets the lowest (or, with `top`,
    /// the highest) point along `pull`. The faces must stand along `pull`.
    pub fn draft(
        &self,
        points: &[[f64; 3]],
        degrees: f64,
        pull: [f64; 3],
        top: bool,
        reach: f64,
    ) -> Result<Body> {
        if points.is_empty() {
            return Err(bad("name at least one face"));
        }
        if !degrees.is_finite() || degrees == 0.0 || degrees.abs() > 45.0 {
            return Err(bad("the draft angle must be from −45° to 45° and not 0"));
        }
        let length = dot(pull, pull).sqrt();
        if !length.is_finite() || length < 1e-9 {
            return Err(bad("the pull direction must not be zero"));
        }
        let p = pull.map(|v| v / length);
        let (s, c) = degrees.to_radians().sin_cos();
        let mut body = self.clone();
        for &at in points {
            let (k, kind) = body.face_kind(at, reach)?;
            if !matches!(kind, Kind::Flat) {
                return Err(bad("only a flat face can be drafted"));
            }
            let Measure::Face {
                shape: FaceShape::Plane { normal: n, .. },
                ..
            } = body.measure(Element::Face(k))?.measure
            else {
                return Err(bad("only a flat face can be drafted"));
            };
            if dot(n, p).abs() > 1e-6 {
                return Err(bad("a drafted face must stand along the pull direction"));
            }
            // The face's points along the pull: the hinge is at the lowest
            // (or highest).
            let mesh = body.mesh(DISPLAY_TOLERANCE);
            let (start, end) = mesh.faces.get(k).copied().unwrap_or((0, 0));
            let corners: Vec<[f64; 3]> = (3 * start as usize..3 * end as usize)
                .filter_map(|i| mesh.indices.get(i))
                .map(|&v| mesh.positions[v as usize].map(f64::from))
                .collect();
            let heights = corners.iter().map(|q| dot(*q, p));
            let hinge = if top {
                heights.fold(f64::NEG_INFINITY, f64::max)
            } else {
                heights.fold(f64::INFINITY, f64::min)
            };
            let Some(&any) = corners.first() else {
                return Err(bad("the face is empty"));
            };
            let q = add(any, p, hinge - dot(any, p));
            let sign = if top { -1.0 } else { 1.0 };
            let tilted = [0, 1, 2].map(|i| n[i] * c + p[i] * s * sign);
            // Outwards adds material: the corners are moved instead.
            if degrees < 0.0 {
                body = body.replanned(&[(at, Some((q, tilted)))], reach)?;
                continue;
            }
            // Everything beyond the tilted plane goes.
            body = body
                .split(q, tilted)
                .map_err(|_| {
                    bad("the draft takes nothing off; is the face on the outside of the body?")
                })?
                .1;
        }
        Ok(body)
    }
}

/// What is said when the point a step was made at has no face any more.
pub(crate) fn lost() -> CoreError {
    CoreError::new(
        ErrorKind::MissingFace,
        "no face of the body is at the point given",
    )
}
