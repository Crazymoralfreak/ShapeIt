//! Bodies: what the kernel builds, wrapped so the rest of ShapeIt never
//! sees kernel types. Every operation checks its result is a closed,
//! manifold solid (NFR 5.2.2) before handing it back.

use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

use monstertruck_modeling::topology::shell::ShellCondition;
use monstertruck_modeling::*;
use serde::{Deserialize, Serialize};

use crate::Mesh;
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::{CLEARANCE, Facets, MIN_TOLERANCE, RELATIVE_TOLERANCE};
use crate::plates::Pin;

/// Tolerances the boolean operations try, finest first, relative to the
/// size of the two bodies. The kernel's booleans work only in a window of
/// tolerance that moves with the model's size (see docs/kernel-probe.md),
/// so both bodies are scaled to unit size first and the result scaled
/// back. The tolerance is how far intersection curves may stray: 0.001 of
/// a 50 mm part is 0.05 mm, as fine as the display mesh.
const BOOLEAN_TOLERANCES: [f64; 7] = [0.001, 0.002, 0.003, 0.005, 0.01, 0.02, 0.05];

/// The tolerance tried before or next to the first of those when a body is cut by a tool narrower
/// than `NARROW` of the two together: a screw hole in a long cover is lost
/// at the others, and comes out rounder at this one.
const FINE_TOLERANCE: f64 = 2e-4;
const NARROW: f64 = 0.1;
/// The most faces of a body where it is tried first.
const PLAIN: usize = 40;

/// The smallest size a body may have, in millimetres. Smaller sizes are
/// below the kernel's tolerance and give broken geometry.
pub const MIN_SIZE: f64 = 0.001;
/// The largest size and the farthest position, in mm: one kilometre. Past
/// it a millimetre is lost to rounding and meshes grow without end.
pub const MAX_SIZE: f64 = 1.0e6;

/// A primitive body and its parameters, in millimetres. It sits at the
/// origin: a box from the origin along +x, +y and +z; a cylinder and a cone
/// on the xy plane around +z; a sphere and a torus centred on the origin,
/// the torus around z. `at` moves it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Primitive {
    Box { size: [f64; 3] },
    Cylinder { radius: f64, height: f64 },
    Sphere { radius: f64 },
    Cone { radius: f64, height: f64 },
    Torus { major: f64, minor: f64 },
}

/// The two corners of the box around something.
type Around = ([f64; 3], [f64; 3]);

/// A solid body.
#[derive(Clone, Debug)]
pub struct Body {
    pub(crate) shape: Shape,
    /// The mesh the body is shown with, made when first asked for. A body
    /// never changes in place, so its clones share it.
    pub(crate) shown: Arc<OnceLock<Mesh>>,
}

/// What a body is made of.
#[derive(Clone, Debug)]
pub(crate) enum Shape {
    /// Exact surfaces from the kernel.
    Exact(Solid),
    /// A closed mesh: the result of a boolean the kernel could not do
    /// exactly, and every operation on such a body after it.
    Faceted(Facets),
}

/// The boolean operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Boolean {
    Union,
    Difference,
    Intersection,
}

impl Primitive {
    /// Checks the sizes: positive, finite, and a torus that does not cut
    /// through its own axis.
    pub fn check(&self) -> Result<()> {
        let sizes: Vec<f64> = match self {
            Self::Box { size } => size.to_vec(),
            Self::Cylinder { radius, height } | Self::Cone { radius, height } => {
                vec![*radius, *height]
            }
            Self::Sphere { radius } => vec![*radius],
            Self::Torus { major, minor } => vec![*major, *minor],
        };
        if let Some(bad) = sizes.iter().find(|s| !s.is_finite() || **s < MIN_SIZE) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("size {bad} is not a positive number of at least {MIN_SIZE} mm"),
            ));
        }
        if let Some(bad) = sizes.iter().find(|s| **s > MAX_SIZE) {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("size {bad} mm is larger than {MAX_SIZE} mm (1 km)"),
            ));
        }
        if let Self::Torus { major, minor } = self
            && minor >= major
        {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("the tube radius {minor} must be smaller than the ring radius {major}"),
            ));
        }
        Ok(())
    }

    /// Builds the body at `at`.
    pub fn build(&self, at: [f64; 3]) -> Result<Body> {
        self.check()?;
        check_position(at)?;
        let solid = match self {
            Self::Box { size } => boxed(size[0], size[1], size[2]),
            Self::Cylinder { radius, height } => cylinder(*radius, *height)?,
            Self::Sphere { radius } => sphere(*radius),
            Self::Cone { radius, height } => cone(*radius, *height),
            Self::Torus { major, minor } => torus(*major, *minor),
        };
        let solid = builder::translated(&solid, Vector3::new(at[0], at[1], at[2]));
        Body::checked(solid)
    }

    /// The exact volume, for tests and the examples' reference masses.
    pub fn exact_volume(&self) -> f64 {
        match self {
            Self::Box { size } => size[0] * size[1] * size[2],
            Self::Cylinder { radius, height } => PI * radius * radius * height,
            Self::Sphere { radius } => 4.0 / 3.0 * PI * radius.powi(3),
            Self::Cone { radius, height } => PI * radius * radius * height / 3.0,
            Self::Torus { major, minor } => 2.0 * PI * PI * major * minor * minor,
        }
    }
}

impl Body {
    /// Wraps `solid` if it is closed and manifold.
    pub(crate) fn checked(solid: Solid) -> Result<Self> {
        for shell in solid.boundaries() {
            let condition = shell.shell_condition();
            if condition != ShellCondition::Closed {
                return Err(CoreError::new(
                    ErrorKind::InvalidResult,
                    format!("a boundary shell is {condition:?}, not closed"),
                ));
            }
            if !shell.singular_vertices().is_empty() {
                return Err(CoreError::new(
                    ErrorKind::InvalidResult,
                    "a boundary shell is not manifold at a vertex",
                ));
            }
        }
        if solid.boundaries().is_empty() {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the result is empty",
            ));
        }
        Ok(Self {
            shown: Default::default(),
            shape: Shape::Exact(solid),
        })
    }

    /// A faceted body from a closed triangle mesh: `points`, and triangles
    /// counter-clockwise seen from outside, each with the face it belongs
    /// to. For shapes the kernel has no surfaces for (a spring, a crossed
    /// knurl, a lattice); points closer than a ten-millionth of the size
    /// are welded.
    pub fn from_triangles(points: &[[f64; 3]], triangles: &[([usize; 3], u32)]) -> Result<Self> {
        if let Some(bad) = triangles
            .iter()
            .flat_map(|t| t.0)
            .find(|&i| i >= points.len())
        {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                format!("a triangle names point {bad}; there are {}", points.len()),
            ));
        }
        if !points
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= MAX_SIZE)
        {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "a point of the mesh is out of range",
            ));
        }
        let facets = Facets::from_triangles(points, triangles);
        facets.check()?;
        if facets.mass_properties().volume <= 0.0 {
            return Err(CoreError::new(
                ErrorKind::InvalidResult,
                "the mesh is inside out",
            ));
        }
        Ok(Self {
            shown: Default::default(),
            shape: Shape::Faceted(facets),
        })
    }

    /// Whether the body has exact surfaces. A body is faceted after a
    /// boolean the kernel could not do exactly; it is then a fine mesh, and
    /// exports as one.
    pub fn is_exact(&self) -> bool {
        matches!(self.shape, Shape::Exact(_))
    }

    /// This body as a mesh, as fine as a boolean with `beside` would make
    /// it. Tools for a body that is a mesh already are combined among
    /// themselves far faster this way than by the kernel.
    pub fn meshed_beside(&self, beside: &Body) -> Result<Body> {
        let (a_min, a_max) = beside.bounding_box();
        let (b_min, b_max) = self.bounding_box();
        let size = (0..3)
            .map(|i| (a_max[i].max(b_max[i]) - a_min[i].min(b_min[i])).powi(2))
            .sum::<f64>()
            .sqrt();
        let tolerance = (size * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        Ok(Body {
            shown: Default::default(),
            shape: Shape::Faceted(self.facets(tolerance)?),
        })
    }

    /// Bodies that do not touch each other as one mesh, to combine them
    /// with another in one go. Each is meshed as finely as beside `beside`.
    pub(crate) fn together(tools: &[&Body], beside: &Body) -> Result<Body> {
        let mut all: Option<Facets> = None;
        for tool in tools {
            let Shape::Faceted(mut next) = tool.meshed_beside(beside)?.shape else {
                continue;
            };
            match &mut all {
                None => all = Some(next),
                Some(all) => {
                    let (points, faces) = (all.positions.len() as u32, all.face_count);
                    all.positions.append(&mut next.positions);
                    all.triangles
                        .extend(next.triangles.iter().map(|t| t.map(|i| i + points)));
                    all.faces.extend(next.faces.iter().map(|f| f + faces));
                    all.face_count += next.face_count;
                }
            }
        }
        all.map(|facets| Body {
            shown: Default::default(),
            shape: Shape::Faceted(facets),
        })
        .ok_or_else(|| CoreError::new(ErrorKind::InvalidInput, "no tools to combine"))
    }

    /// `self` combined with `other`: exactly when the kernel can, otherwise
    /// on fine meshes.
    pub fn boolean(&self, operation: Boolean, other: &Body) -> Result<Body> {
        let seams = !other.is_drill() || !self.is_simple();
        self.combined(operation, other, seams)
    }

    /// [`Body::boolean`]; `seams`: with the kernel's rules for faces that go
    /// round, which a hole drilled in a simple body is made better without.
    pub(crate) fn combined(&self, operation: Boolean, other: &Body, seams: bool) -> Result<Body> {
        let mut exact_error = None;
        if let (Shape::Exact(a), Shape::Exact(b)) = (&self.shape, &other.shape) {
            // Bodies that are apart: the kernel cannot combine them (it
            // needs surfaces that cross), and the answer needs no kernel.
            if !overlap(self.bounding_box(), other.bounding_box()) {
                return match operation {
                    Boolean::Difference => Ok(self.clone()),
                    Boolean::Union => {
                        let mut shells = a.boundaries().clone();
                        shells.extend(b.boundaries().iter().cloned());
                        Body::checked(Solid::new(shells))
                    }
                    Boolean::Intersection => Err(CoreError::new(
                        ErrorKind::InvalidInput,
                        "the bodies do not touch, so they have nothing in common",
                    )),
                };
            }
            // Turned about one axis, they are combined exactly whatever
            // faces coincide.
            if let Some(Ok(body)) = crate::coaxial::boolean(self, other, operation) {
                return Ok(body);
            }
            // Touching face to face, they are glued.
            if operation == Boolean::Union
                && let Some(body) = self.seated(other)
            {
                return Ok(body);
            }
            if operation == Boolean::Union
                && let Some(body) = self.with_lugs(other).or_else(|| other.with_lugs(self))
            {
                return Ok(body);
            }
            // Holes through a plate and pockets need no kernel, which gives up on those
            // whose ends are flush or whose wall goes round another's centre.
            if operation == Boolean::Difference
                && let Some(body) = self.pierced(other).or_else(|| self.pocketed(other))
            {
                return Ok(body);
            }
            if operation == Boolean::Difference
                && let Some(body) = self.cut_running_out(other)
            {
                return Ok(body);
            }
            if operation == Boolean::Difference
                && let Some(body) = self.cut_apart(other)
            {
                return Ok(body);
            }
            match exact_boolean(a, b, operation, seams) {
                Ok(body) => return Ok(body),
                Err(e) => exact_error = Some(e),
            }
            if operation != Boolean::Intersection
                && let Some(body) = self.with_seam_elsewhere(other, operation)
            {
                return Ok(body);
            }
        }
        // Meshes that are apart are simply put together, or one is left as
        // it is: a boolean would go over every triangle of both.
        // Bodies that touch are not apart: a union must merge them.
        if (!self.is_exact() || !other.is_exact())
            && clear(self.bounding_box(), other.bounding_box())
        {
            match operation {
                Boolean::Union => return Body::together(&[self, other], self),
                Boolean::Difference => return Ok(self.clone()),
                Boolean::Intersection => {}
            }
        }
        let (a_min, a_max) = self.bounding_box();
        let (b_min, b_max) = other.bounding_box();
        let size = (0..3)
            .map(|i| (a_max[i].max(b_max[i]) - a_min[i].min(b_min[i])).powi(2))
            .sum::<f64>()
            .sqrt();
        let tolerance = (size * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        let mut flat = self.is_exact() && other.is_exact();
        // What is joined may go on a wall of the body: the two are drawn
        // alike, or slivers are left between them.
        let finer = match operation {
            Boolean::Difference => other.tool_tolerance(tolerance),
            _ => tolerance,
        };
        let result = self
            .facets(tolerance)
            .and_then(|a| Ok((a, other.facets(finer)?)))
            .and_then(|(a, b)| {
                flat = flat && crate::exchange::all_flat(&a) && crate::exchange::all_flat(&b);
                let b = if operation == Boolean::Difference {
                    b.clear_of(&a, CLEARANCE)
                } else {
                    b
                };
                a.boolean(operation, &b).or_else(|e| match operation {
                    // Bodies that only touch have nothing in common,
                    // and growing one must not invent it.
                    Boolean::Intersection => Err(e),
                    _ => nudged(&a, operation, &b).ok_or(e),
                })
            });
        let meshed = result.map(|facets| {
            let body = Body {
                shown: Default::default(),
                shape: Shape::Faceted(facets),
            };
            if flat { body.sharpened() } else { body }
        });
        // A tool whose face only touches a round wall, or lies flush with
        // both faces of a wall it goes through, is not taken by the kernel;
        // a micrometre larger, it crosses them. Tried only
        // where the answer would not be exact otherwise.
        if operation == Boolean::Difference
            && !meshed.as_ref().is_ok_and(Body::is_exact)
            && let Shape::Exact(a) = &self.shape
            && other.is_exact()
            && self.is_simple()
            && other.is_drill()
            && let Some(body) = taken_larger(a, other, operation).or_else(|| {
                // The pin as drawn, then a little longer: its ends past
                // the faces they were flush with, its width as it was.
                [0.0, LONGER].into_iter().find_map(|over| {
                    let pin = other.plain_pin(over)?;
                    let Shape::Exact(same) = &pin.shape else {
                        return None;
                    };
                    exact_boolean(a, same, operation, false)
                        .ok()
                        .or_else(|| taken_larger(a, &pin, operation))
                })
            })
        {
            return Ok(body);
        }
        // Several pins drawn in one sketch: one at a time, each gets the
        // retries of its own.
        if operation != Boolean::Intersection
            && !meshed.as_ref().is_ok_and(Body::is_exact)
            && self.is_exact()
            && self.is_simple()
            && let Shape::Exact(b) = &other.shape
            && (2..=MOST_APART).contains(&b.boundaries().len())
            // Only pins: a failed try on anything else costs seconds.
            && b.boundaries().iter().all(|shell| {
                Body::checked(Solid::new(vec![shell.clone()])).is_ok_and(|one| one.is_drill())
            })
            && let Some(body) = [None, Some(LONGER)].into_iter().find_map(|over| {
                // The pins as drawn; failing that, all of them built as
                // primitives, so no hole is left with seams the next
                // one trips over.
                b.boundaries().iter().try_fold(self.clone(), |body, shell| {
                    let drawn = Body::checked(Solid::new(vec![shell.clone()])).ok()?;
                    if let Some(next) = body.quickly(operation, &drawn, &[0.0, LONGER]) {
                        return Some(next);
                    }
                    let one = match over {
                        Some(over) => drawn.plain_pin(over)?,
                        None => drawn,
                    };
                    let next = body.combined(operation, &one, seams).ok()?;
                    next.is_exact().then_some(next)
                })
            })
        {
            return Ok(body);
        }
        if operation == Boolean::Difference && meshed.is_err() && self.lies_within(other) {
            return Err(CoreError::new(
                ErrorKind::NothingLeft,
                "the tool holds the whole body",
            ));
        }
        match (meshed, exact_error) {
            (Ok(body), _) => Ok(body),
            (Err(e), Some(exact))
                if !matches!(e.kind, ErrorKind::InvalidInput | ErrorKind::NothingLeft) =>
            {
                Err(CoreError::new(
                    exact.kind,
                    format!("{}; then {}", exact.detail, e.detail),
                ))
            }
            (Err(e), _) => Err(e),
        }
    }

    /// Slots and holes whose ends lie flush with the body's own: a little
    /// longer there and nowhere else, they run out of them. As drawn the
    /// kernel fails on them, or never comes back. One at a time.
    fn cut_running_out(&self, tools: &Body) -> Option<Body> {
        let Shape::Exact(b) = &tools.shape else {
            return None;
        };
        let shells = b.boundaries();
        if shells.len() > MOST_APART || shells.iter().any(|s| s.len() > SLOT) {
            return None;
        }
        let mut flush = false;
        let mut mesh = None;
        let pieces: Vec<Body> = shells
            .iter()
            .map(|shell| {
                let piece = Body {
                    shown: Default::default(),
                    shape: Shape::Exact(Solid::new(vec![shell.clone()])),
                };
                let longer = self.run_out(&piece, RUN_OUT, &mut mesh);
                flush |= longer.is_some();
                longer.unwrap_or(piece)
            })
            .collect();
        if !flush {
            return None;
        }
        pieces.iter().try_fold(self.clone(), |body, piece| {
            let (Shape::Exact(a), Shape::Exact(b)) = (&body.shape, &piece.shape) else {
                return None;
            };
            // Round holes come out nearer to the circle without the rules.
            let seams = !piece.is_drill();
            // A circle drawn round the same centre as the wall about it is
            // seldom taken; built as a primitive the pin is.
            if !seams && let Some(cut) = body.quickly(Boolean::Difference, piece, &[0.0]) {
                return Some(cut);
            }
            [seams, !seams]
                .into_iter()
                .find_map(|seams| exact_boolean(a, b, Boolean::Difference, seams).ok())
        })
    }

    /// Combined with a round pin at the first tolerances alone: as drawn,
    /// then built as a primitive and longer by each of `over`, then that one
    /// with its seams turned elsewhere. Quick to give up.
    fn quickly(&self, operation: Boolean, pin: &Body, over: &[f64]) -> Option<Body> {
        let Shape::Exact(a) = &self.shape else {
            return None;
        };
        let take = |tool: &Body| {
            let Shape::Exact(b) = &tool.shape else {
                return None;
            };
            exact_within(a, b, operation, false, 2).ok()
        };
        if let Some(body) = take(pin) {
            return Some(body);
        }
        let round = pin.round_pin()?;
        let plain: Vec<Body> = over.iter().filter_map(|o| pin_of(round, *o)).collect();
        plain.iter().find_map(&take).or_else(|| {
            plain.iter().find_map(|p| {
                [17.0, 73.0, 45.0].into_iter().find_map(|degrees| {
                    let turned = crate::coaxial::about_own_axis(p, degrees)?;
                    take(&turned).filter(|result| self.sound(&turned, operation, result))
                })
            })
        })
    }

    /// Whether every corner of this body is inside `other`. Asked only when
    /// a cut has failed, to say why.
    fn lies_within(&self, other: &Body) -> bool {
        let (a_min, a_max) = self.rough_bounds();
        let (b_min, b_max) = other.bounding_box();
        if (0..3).any(|i| a_min[i] < b_min[i] || a_max[i] > b_max[i]) {
            return false;
        }
        let tolerance = (other.size() * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        let (Ok(own), Ok(tool)) = (self.facets(tolerance), other.facets(tolerance)) else {
            return false;
        };
        own.positions.iter().all(|p| tool.holds(*p))
    }

    /// The separate pieces of an exact body; shells whose boxes meet (a
    /// cavity and the wall around it) stay together.
    fn lumps(&self) -> Vec<Body> {
        let Shape::Exact(solid) = &self.shape else {
            return vec![self.clone()];
        };
        if solid.boundaries().len() < 2 {
            return vec![self.clone()];
        }
        let of = |shells: Vec<_>| Body {
            shown: Default::default(),
            shape: Shape::Exact(Solid::new(shells)),
        };
        let mut groups: Vec<(Vec<_>, Around)> = Vec::new();
        for shell in solid.boundaries() {
            let mut shells = vec![shell.clone()];
            let mut around = of(shells.clone()).bounding_box();
            while let Some(k) = groups.iter().position(|g| overlap(g.1, around)) {
                let (others, b) = groups.swap_remove(k);
                shells.extend(others);
                around = (
                    [0, 1, 2].map(|i| around.0[i].min(b.0[i])),
                    [0, 1, 2].map(|i| around.1[i].max(b.1[i])),
                );
            }
            groups.push((shells, around));
        }
        groups.into_iter().map(|(shells, _)| of(shells)).collect()
    }

    /// A difference where the body or the tool is in several pieces, made
    /// one piece at a time: the kernel does not combine them whole. `None`
    /// when there is one of each, or a piece cannot be cut exactly.
    fn cut_apart(&self, tool: &Body) -> Option<Body> {
        let mut pieces = self.lumps();
        let tools = tool.lumps();
        // Only holes being drilled, into small pieces: elsewhere a cut that
        // fails part way, or a large exact body that a later step turns into
        // a mesh anyway, costs more than the whole cut. Pieces the holes miss
        // pass through, however many there are.
        let hit = |piece: &Body| {
            let around = piece.bounding_box();
            tools.iter().any(|t| overlap(around, t.bounding_box()))
        };
        if !tools.iter().all(Body::is_drill)
            || pieces.len() < 2 && tools.len() < 2
            || pieces.iter().any(|p| !p.is_simple() && hit(p))
        {
            return None;
        }
        for tool in &tools {
            let around = tool.bounding_box();
            let mut next = Vec::new();
            for piece in pieces {
                if !overlap(piece.bounding_box(), around) {
                    next.push(piece);
                    continue;
                }
                next.extend(piece.cut_exactly(tool)?.lumps());
            }
            pieces = next;
        }
        let shells = pieces
            .iter()
            .filter_map(|piece| match &piece.shape {
                Shape::Exact(solid) => Some(solid.boundaries().clone()),
                Shape::Faceted(_) => None,
            })
            .flatten()
            .collect();
        Body::checked(Solid::new(shells)).ok()
    }

    /// One exact piece cut from another by the kernel; `None` sends the
    /// whole cut to the meshes, without working them out piece by piece.
    fn cut_exactly(&self, tool: &Body) -> Option<Body> {
        let (Shape::Exact(a), Shape::Exact(b)) = (&self.shape, &tool.shape) else {
            return None;
        };
        if let Some(Ok(body)) = crate::coaxial::boolean(self, tool, Boolean::Difference) {
            return Some(body);
        }
        exact_boolean(a, b, Boolean::Difference, false)
            .ok()
            .or_else(|| match &tool.grown(TOUCH).shape {
                Shape::Exact(larger) if self.is_simple() && tool.is_drill() => {
                    exact_boolean(a, larger, Boolean::Difference, false).ok()
                }
                _ => None,
            })
    }

    /// The kernel may give up on a round tool only because of where its
    /// seam falls on this body; the same tool turned about its own axis is
    /// then cut or joined exactly.
    fn with_seam_elsewhere(&self, tool: &Body, operation: Boolean) -> Option<Body> {
        let Shape::Exact(a) = &self.shape else {
            return None;
        };
        // Only worth it for a large body, which stays slow to work on as a
        // mesh; a small one is meshed cheaply and reliably.
        if !tool.is_drill() || self.is_simple() {
            return None;
        }
        [17.0, 197.0, 73.0, 253.0, 107.0, 300.0, 180.0]
            .into_iter()
            .find_map(|degrees| {
                let turned = crate::coaxial::about_own_axis(tool, degrees)?;
                let Shape::Exact(b) = &turned.shape else {
                    return None;
                };
                exact_boolean(a, b, operation, false)
                    .ok()
                    .filter(|result| self.sound(&turned, operation, result))
            })
    }

    /// Whether `result` can be what `tool` made of this body: closed all
    /// round, with no more gone or added than the tool holds. The kernel
    /// may answer with a shell that is neither.
    pub(crate) fn sound(&self, tool: &Body, operation: Boolean, result: &Body) -> bool {
        // The next boolean or thread meshes it at its own fineness, so it
        // must close at that one too.
        let (min, max) = result.bounding_box();
        let across = (0..3)
            .map(|i| (max[i] - min[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        let own = (across * RELATIVE_TOLERANCE).max(MIN_TOLERANCE);
        let closed = [SOUND_TOLERANCE, own]
            .into_iter()
            .all(|tolerance| result.facets(tolerance).is_ok());
        let volume = |body: &Body| body.mass_properties(SOUND_TOLERANCE).volume;
        let (before, size) = (volume(self), volume(tool));
        let change = match operation {
            Boolean::Union => volume(result) - before,
            _ => before - volume(result),
        };
        let slack = size * 0.01;
        closed && change >= -slack && change <= size + slack
    }

    /// Few enough faces for one more try at the kernel to cost little; a
    /// casting full of holes that it cannot cut is not asked twice.
    pub(crate) fn is_simple(&self) -> bool {
        self.face_count() <= SIMPLE
    }

    /// The same round pin built as a primitive, when this body is one: the
    /// kernel takes that where it gives up on a circle drawn and extruded.
    fn plain_pin(&self, over: f64) -> Option<Body> {
        pin_of(self.round_pin()?, over)
    }

    /// What round pin this body is.
    pub(crate) fn round_pin(&self) -> Option<Pin> {
        use crate::measure::{Element, FaceShape, Measure};
        let mesh = self.mesh(crate::mesh::DISPLAY_TOLERANCE);
        let (base, axis, radius, height) = mesh.face_roots().find_map(|k| {
            match self.measure_on(Element::Face(k), &mesh).ok()?.measure {
                Measure::Face {
                    shape:
                        FaceShape::Cylinder {
                            base,
                            axis,
                            radius,
                            height,
                        },
                    ..
                } => Some((base, axis, radius, height)),
                _ => None,
            }
        })?;
        let meant = std::f64::consts::PI * radius * radius * height;
        let volume = self.mass_properties(radius * 1e-3).volume;
        ((volume / meant - 1.0).abs() <= 0.01).then(|| Pin {
            base: base.into(),
            axis: axis.into(),
            radius,
            height,
        })
    }

    /// How finely this body is drawn to cut another one drawn to
    /// `tolerance`: a thin drill in a large block is to be round too.
    fn tool_tolerance(&self, tolerance: f64) -> f64 {
        // Of several tools at once, the thinnest says how finely.
        let thin = |body: &Body| {
            let (min, max) = body.bounding_box();
            (0..3)
                .map(|i| max[i] - min[i])
                .fold(f64::INFINITY, f64::min)
        };
        let thin = self.lumps().iter().map(thin).fold(f64::INFINITY, f64::min);
        (thin * 0.001)
            .clamp(tolerance / 12.0, tolerance)
            .max(MIN_TOLERANCE)
    }

    /// A round tool of a few faces, as a drilled hole is.
    fn is_drill(&self) -> bool {
        let Shape::Exact(solid) = &self.shape else {
            return false;
        };
        self.face_count() <= 8
            && solid
                .boundaries()
                .iter()
                .flat_map(|shell| shell.face_iter())
                .any(|face| !matches!(face.surface(), monstertruck_modeling::Surface::Plane(_)))
    }

    /// The exact body with each of its outermost faces `reach` further out,
    /// about its middle. Grown in proportion, the ends of a short wide pin
    /// moved too little for the kernel to see them apart from a flush wall.
    fn grown(&self, reach: f64) -> Body {
        let Shape::Exact(solid) = &self.shape else {
            return self.clone();
        };
        let (min, max) = self.bounding_box();
        let [x, y, z] = [0, 1, 2].map(|i| 1.0 + 2.0 * reach / (max[i] - min[i]).max(MIN_SIZE));
        let middle = Vector3::new(
            (min[0] + max[0]) / 2.0,
            (min[1] + max[1]) / 2.0,
            (min[2] + max[2]) / 2.0,
        );
        let moved = builder::translated(solid, -middle);
        let scaled = builder::scaled(&moved, Point3::origin(), Vector3::new(x, y, z));
        Body {
            shown: Default::default(),
            shape: Shape::Exact(builder::translated(&scaled, middle)),
        }
    }

    /// A mesh made from polyhedra, back as exact planes. It stays a mesh
    /// when the kernel does not take it.
    pub(crate) fn sharpened(self) -> Body {
        if let Shape::Faceted(facets) = &self.shape
            && let Some(exact) = crate::exchange::polyhedron(facets)
        {
            return exact;
        }
        self
    }

    /// The body as a closed mesh at `tolerance` millimetres with shared
    /// points: points, triangles and the face of each triangle.
    #[allow(clippy::type_complexity)]
    pub fn triangles(&self, tolerance: f64) -> Result<(Vec<[f64; 3]>, Vec<[u32; 3]>, Vec<u32>)> {
        let f = self.facets(tolerance)?;
        Ok((f.positions, f.triangles, f.faces))
    }

    /// The body as a closed mesh at `tolerance` millimetres.
    pub(crate) fn facets(&self, tolerance: f64) -> Result<Facets> {
        self.facets_sewn(tolerance, tolerance)
    }

    /// [`Body::facets`], with cracks up to `crack` wide sewn up.
    pub(crate) fn facets_sewn(&self, tolerance: f64, crack: f64) -> Result<Facets> {
        let solid = match &self.shape {
            Shape::Faceted(f) => return Ok(f.clone()),
            Shape::Exact(solid) => solid,
        };
        // Two faces seldom divide the line between them differently, and
        // then only at that very tolerance: one beside it does as well.
        meshed_closed(solid, tolerance, crack).or_else(|why| {
            [0.8, 1.2]
                .iter()
                .find_map(|k| meshed_closed(solid, tolerance * k, crack).ok())
                .ok_or(why)
        })
    }
}

/// `solid` as a closed mesh, with cracks up to `crack` wide sewn up.
fn meshed_closed(solid: &Solid, tolerance: f64, crack: f64) -> Result<Facets> {
    {
        use monstertruck_meshing::prelude::*;
        let meshed = solid.robust_triangulation(tolerance);
        let mut points = Vec::new();
        let mut triangles = Vec::new();
        for (face_index, face) in meshed.face_iter().enumerate() {
            let Some(polygon) = face.surface() else {
                continue;
            };
            let base = points.len();
            points.extend(polygon.positions().iter().map(|p| [p.x, p.y, p.z]));
            for triangle in polygon.faces().triangle_iter() {
                let mut corners = triangle.map(|v| base + v.pos);
                if !face.orientation() {
                    corners.swap(1, 2);
                }
                triangles.push((corners, face_index as u32));
            }
        }
        let mut facets = Facets::from_triangles(&points, &triangles);
        // Faces meshed one by one can meet with a vertex of one lying on
        // an edge of the other.
        facets.close_t_junctions();
        if let Err(why) = facets.check() {
            facets = facets.mended(crack).ok_or(why)?;
        }
        let whole = facets.clone();
        facets.thin();
        Ok(if facets.check().is_ok() {
            facets
        } else {
            whole
        })
    }
}

/// The box of the vertices of `solid` meshed to `tolerance`.
fn drawn_box(solid: &Solid, tolerance: f64) -> ([f64; 3], [f64; 3]) {
    use monstertruck_meshing::prelude::*;
    let polygon = solid.robust_triangulation(tolerance).to_polygon();
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in polygon.positions() {
        for (i, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            min[i] = min[i].min(v);
            max[i] = max[i].max(v);
        }
    }
    (min, max)
}

/// `a` combined with `b` by the kernel.
/// A cut keeps every outermost side the tool does not reach. The kernel may
/// lose the walls it does not cross: a cut wholly inside the body comes back
/// as the walls of the cavity alone, which the body's own walls are put
/// back around; any other loss is refused.
fn with_outside(cut: Body, a: &Solid, b: &Solid) -> Result<Body> {
    let (body, tool) = (Body::checked(a.clone())?, Body::checked(b.clone())?);
    // All three measured alike: the margin of `bounding_box` grows with a
    // body, so a half of one would seem to have lost more than it did.
    let tolerance = body.box_tolerance();
    let (min, max) = body.box_to(tolerance);
    let (tool_min, tool_max) = tool.box_to(tolerance);
    let (cut_min, cut_max) = cut.box_to(tolerance);
    let slack = tolerance * 2.0;
    let short_of = |i: usize| (tool_min[i] > min[i] + slack, tool_max[i] < max[i] - slack);
    let lost = (0..3).any(|i| {
        let (low, high) = short_of(i);
        (low && cut_min[i] > min[i] + slack) || (high && cut_max[i] < max[i] - slack)
    });
    if !lost {
        return Ok(cut);
    }
    let inside = (0..3).all(|i| short_of(i) == (true, true));
    if let Shape::Exact(walls) = &cut.shape
        && inside
        && cut.mass_properties(slack).volume < 0.0
    {
        let mut shells = a.boundaries().clone();
        shells.extend(walls.boundaries().iter().cloned());
        return Body::checked(Solid::new(shells));
    }
    Err(CoreError::new(
        ErrorKind::InvalidResult,
        "the cut lost the outside of the body",
    ))
}

/// The kernel follows an intersection by the chords of two meshes. Next to a
/// corner such a line can run past it and come back, and the mesh of a face
/// with that edge overlaps itself: every line is made to end in its corners
/// and to go one way.
fn straighten(solid: &Solid) {
    let mut seen = std::collections::HashSet::new();
    for edge in solid.edge_iter() {
        if !seen.insert(edge.id()) {
            continue;
        }
        let Curve::IntersectionCurve(mut curve) = edge.curve() else {
            continue;
        };
        let Curve::BsplineCurve(lead) = curve.leader().as_ref() else {
            continue;
        };
        if lead.degree() != 1 || !lead.is_clamped() {
            continue;
        }
        let mut points = lead.control_points().clone();
        let ends = [edge.absolute_front().point(), edge.absolute_back().point()];
        let count = points.len();
        if let [first, .., last] = points.as_mut_slice() {
            [*first, *last] = ends;
        }
        one_way(&mut points);
        if points.len() == count && points == *lead.control_points() {
            continue;
        }
        let knots = KnotVector::uniform_knot(1, points.len() - 1);
        **curve.leader_mut() = Curve::BsplineCurve(BsplineCurve::new(knots, points));
        edge.set_curve(Curve::IntersectionCurve(curve));
    }
}

/// Drops the points between the ends at which `line` turns back by a step
/// that is short beside the whole.
fn one_way(line: &mut Vec<Point3>) {
    let length: f64 = line.windows(2).map(|w| (w[1] - w[0]).magnitude()).sum();
    let mut k = 1;
    while k + 1 < line.len() {
        let (before, after) = (line[k] - line[k - 1], line[k + 1] - line[k]);
        let short = before.magnitude().min(after.magnitude()) < 0.1 * length;
        if short && before.dot(after) <= 0.0 {
            line.remove(k);
            k = k.saturating_sub(1).max(1);
        } else {
            k += 1;
        }
    }
}

/// `seams`: with the kernel's rules for faces that go round.
fn exact_boolean(a: &Solid, b: &Solid, operation: Boolean, seams: bool) -> Result<Body> {
    exact_within(a, b, operation, seams, usize::MAX)
}

/// [`exact_boolean`] with only the first `tries` tolerances: one that is to
/// succeed mostly does so there.
fn exact_within(
    a: &Solid,
    b: &Solid,
    operation: Boolean,
    seams: bool,
    tries: usize,
) -> Result<Body> {
    {
        // Unit size around the common centre.
        let (min, max) = bounds([a, b]);
        let centre = Point3::from_vec((min.to_vec() + max.to_vec()) / 2.0);
        let size = (max - min).magnitude().max(MIN_SIZE);
        let to_unit = |solid: &Solid| {
            let moved = builder::translated(solid, -centre.to_vec());
            builder::scaled(&moved, Point3::origin(), Vector3::new(1.0, 1.0, 1.0) / size)
        };
        let original = (a.clone(), b.clone());
        let (a, b) = (to_unit(a), to_unit(b));
        let mut last = String::new();
        let (low, high) = bounds([&b, &b]);
        let across = high - low;
        let narrow = across.x.min(across.y).min(across.z) < NARROW;
        let mut tolerances = BOOLEAN_TOLERANCES.to_vec();
        if operation == Boolean::Difference && narrow {
            // With many faces about, it takes long and seldom comes to
            // anything: there only when the usual one fails.
            let faces: usize = a.boundaries().iter().map(|s| s.len()).sum();
            tolerances.insert(usize::from(faces > PLAIN), FINE_TOLERANCE);
        }
        for tol in tolerances.into_iter().take(tries) {
            // A panic deep in the kernel is a failed try: the mesh path
            // after the loop still gets its turn.
            let run = || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match operation {
                    Boolean::Union => monstertruck_solid::or(&a, &b, tol),
                    Boolean::Difference => monstertruck_solid::difference(&a, &b, tol),
                    Boolean::Intersection => monstertruck_solid::and(&a, &b, tol),
                }))
            };
            let result = if seams {
                monstertruck_solid::with_seam_rules(run)
            } else {
                run()
            };
            let Ok(result) = result else {
                last = "the kernel failed".to_owned();
                continue;
            };
            match result
                .map_err(|e| e.to_string())
                .and_then(|solid| Body::checked(solid).map_err(|e| e.detail))
            {
                Ok(Body {
                    shape: Shape::Exact(solid),
                    ..
                }) => {
                    straighten(&solid);
                    let back =
                        builder::scaled(&solid, Point3::origin(), Vector3::new(size, size, size));
                    let body = Body::checked(builder::translated(&back, centre.to_vec()))?;
                    return match operation {
                        Boolean::Difference => with_outside(body, &original.0, &original.1),
                        _ => Ok(body),
                    };
                }
                Ok(_) => {}
                Err(e) => last = e,
            }
        }
        Err(CoreError::new(ErrorKind::Unsupported, last))
    }
}

impl Body {
    /// The corners of the box around the vertices: cheap, and on curved
    /// faces a little short of the true box.
    fn rough_bounds(&self) -> ([f64; 3], [f64; 3]) {
        match &self.shape {
            Shape::Faceted(f) => f.bounds(),
            Shape::Exact(solid) => {
                let (lo, hi) = bounds([solid]);
                ([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z])
            }
        }
    }

    /// The diagonal of [`Body::rough_bounds`], at least [`MIN_SIZE`].
    pub(crate) fn size(&self) -> f64 {
        let (lo, hi) = self.rough_bounds();
        let d: f64 = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt();
        if d.is_finite() {
            d.max(MIN_SIZE)
        } else {
            MIN_SIZE
        }
    }

    /// Checks that the body lies within [`MAX_SIZE`] of the origin.
    pub fn check_extent(&self) -> Result<()> {
        let (lo, hi) = self.rough_bounds();
        check_position(lo)?;
        check_position(hi)
    }

    /// The box around the body, from a coarse mesh: vertices alone miss
    /// curved faces (a sphere's are its poles).
    pub fn bounding_box(&self) -> ([f64; 3], [f64; 3]) {
        let solid = match &self.shape {
            Shape::Faceted(f) => return f.bounds(),
            Shape::Exact(solid) => solid,
        };
        let tolerance = self.box_tolerance();
        let (min, max) = drawn_box(solid, tolerance);
        // The chords of the mesh cut inside curved faces by up to the
        // tolerance.
        (min.map(|v| v - tolerance), max.map(|v| v + tolerance))
    }

    /// How finely the body is meshed to find its box: it grows with the body.
    fn box_tolerance(&self) -> f64 {
        match &self.shape {
            Shape::Faceted(_) => MIN_SIZE,
            Shape::Exact(solid) => {
                let (lo, hi) = bounds([solid]);
                ((hi - lo).magnitude() * 0.005).max(MIN_SIZE)
            }
        }
    }

    /// The box of the body meshed to `tolerance`, without the margin that
    /// [`Body::bounding_box`] adds: two bodies measured with one tolerance
    /// compare.
    fn box_to(&self, tolerance: f64) -> ([f64; 3], [f64; 3]) {
        match &self.shape {
            Shape::Faceted(f) => f.bounds(),
            Shape::Exact(solid) => drawn_box(solid, tolerance),
        }
    }

    /// How many faces the body has.
    pub fn face_count(&self) -> usize {
        match &self.shape {
            Shape::Exact(solid) => solid.boundaries().iter().map(|s| s.len()).sum(),
            Shape::Faceted(f) => f.face_count as usize,
        }
    }

    /// The body moved by `offset`.
    pub fn translated(&self, offset: [f64; 3]) -> Body {
        let shape = match &self.shape {
            Shape::Exact(solid) => Shape::Exact(builder::translated(
                solid,
                Vector3::new(offset[0], offset[1], offset[2]),
            )),
            Shape::Faceted(f) => Shape::Faceted(f.transformed([
                [1.0, 0.0, 0.0, offset[0]],
                [0.0, 1.0, 0.0, offset[1]],
                [0.0, 0.0, 1.0, offset[2]],
            ])),
        };
        Body {
            shape,
            shown: Default::default(),
        }
    }

    /// Several bodies held as one, each its own solid: nothing is fused, so
    /// links of a chain stay apart even where their boxes cross.
    pub fn gathered(parts: &[Body]) -> Result<Body> {
        if let [one] = parts {
            return Ok(one.clone());
        }
        if parts.iter().all(Body::is_exact) {
            let mut shells = Vec::new();
            for part in parts {
                if let Shape::Exact(solid) = &part.shape {
                    shells.extend(solid.boundaries().iter().cloned());
                }
            }
            return Body::checked(Solid::new(shells));
        }
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        let mut faces = 0;
        for part in parts {
            let (min, max) = part.bounding_box();
            let size = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
            let (p, t, f) = part.triangles((size * RELATIVE_TOLERANCE).max(MIN_TOLERANCE))?;
            let base = points.len();
            points.extend(p);
            triangles.extend(
                t.iter()
                    .zip(&f)
                    .map(|(t, f)| (t.map(|i| base + i as usize), faces + f)),
            );
            faces += f.iter().max().map_or(0, |m| m + 1);
        }
        Body::from_triangles(&points, &triangles)
    }

    /// The body turned by `degrees` about the line through `about` along
    /// `axis` (right-hand rule).
    pub fn rotated(&self, about: [f64; 3], axis: [f64; 3], degrees: f64) -> Result<Body> {
        let axis = Vector3::new(axis[0], axis[1], axis[2]);
        let length = axis.magnitude();
        if !length.is_finite() || length <= 1e-12 || !degrees.is_finite() {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "rotation needs an axis and a finite angle",
            ));
        }
        let axis = axis.normalize();
        let shape = match &self.shape {
            Shape::Exact(solid) => Shape::Exact(builder::rotated(
                solid,
                Point3::new(about[0], about[1], about[2]),
                axis,
                Rad(degrees.to_radians()),
            )),
            Shape::Faceted(f) => {
                // Rodrigues: R = cI + s[k]x + (1 - c)kk^T, then about the
                // point: p' = R(p - a) + a.
                let (sin, cos) = degrees.to_radians().sin_cos();
                let k = [axis.x, axis.y, axis.z];
                let mut r = [[0.0; 3]; 3];
                for (i, row) in r.iter_mut().enumerate() {
                    for (j, value) in row.iter_mut().enumerate() {
                        *value = (1.0 - cos) * k[i] * k[j] + if i == j { cos } else { 0.0 };
                    }
                }
                r[0][1] -= sin * k[2];
                r[0][2] += sin * k[1];
                r[1][0] += sin * k[2];
                r[1][2] -= sin * k[0];
                r[2][0] -= sin * k[1];
                r[2][1] += sin * k[0];
                let m = [0, 1, 2].map(|i| {
                    let t = about[i] - (0..3).map(|j| r[i][j] * about[j]).sum::<f64>();
                    [r[i][0], r[i][1], r[i][2], t]
                });
                Shape::Faceted(f.transformed(m))
            }
        };
        Ok(Body {
            shape,
            shown: Default::default(),
        })
    }
}

/// A pin as the primitive it is, longer by `over` at each end.
fn pin_of(pin: Pin, over: f64) -> Option<Body> {
    // Turned from +Z to the pin's axis.
    let axis = pin.axis;
    let angle = axis.z.clamp(-1.0, 1.0).acos().to_degrees();
    let about = if axis.x.hypot(axis.y) > 1e-9 {
        [-axis.y, axis.x, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let made = crate::Primitive::Cylinder {
        radius: pin.radius,
        height: pin.height + 2.0 * over,
    }
    .build([0.0; 3])
    .ok()?;
    let start = pin.base - axis * over;
    Some(
        made.rotated([0.0; 3], about, angle)
            .ok()?
            .translated(start.into()),
    )
}

/// `tool` applied a hair larger than it is, when the kernel takes that.
fn taken_larger(a: &Solid, tool: &Body, operation: Boolean) -> Option<Body> {
    [TOUCH, HAIR]
        .into_iter()
        .find_map(|reach| match &tool.grown(reach).shape {
            Shape::Exact(larger) => exact_boolean(a, larger, operation, false).ok(),
            Shape::Faceted(_) => None,
        })
}

/// The faces a body may have for a second try at the kernel to be quick.
const SIMPLE: usize = 120;

/// The most faces of a tool taken for a slot: a drawn outline of a few
/// lines and arcs.
const SLOT: usize = 10;

/// How far a slot is made to run out of the end it is flush with, mm.
const RUN_OUT: f64 = 0.01;

/// How far a tool that only touches is made to reach in, mm.
const TOUCH: f64 = 1e-3;

/// How much longer at each end a pin is made as the last try, mm.
const LONGER: f64 = 2e-3;

/// The most separate solids in a tool that are applied one by one.
const MOST_APART: usize = 16;

/// The second reach to try: the kernel now and then takes this one only, mm.
const HAIR: f64 = 1e-6;

/// Whether two boxes share any volume.
/// Whether there is room between two boxes.
fn clear((a_min, a_max): ([f64; 3], [f64; 3]), (b_min, b_max): ([f64; 3], [f64; 3])) -> bool {
    (0..3).any(|i| a_min[i] > b_max[i] + 1e-3 || b_min[i] > a_max[i] + 1e-3)
}

pub(crate) fn overlap(
    (a_min, a_max): ([f64; 3], [f64; 3]),
    (b_min, b_max): ([f64; 3], [f64; 3]),
) -> bool {
    (0..3).all(|i| a_min[i] < b_max[i] && b_min[i] < a_max[i])
}

/// Bounds of the vertices of `solids`. Curved faces can bulge past their
/// vertices; that is fine for picking a scale.
fn bounds<'a>(solids: impl IntoIterator<Item = &'a Solid>) -> (Point3, Point3) {
    let mut min = Point3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = Point3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for solid in solids {
        for shell in solid.boundaries() {
            for vertex in shell.vertex_iter() {
                let p = vertex.point();
                min = Point3::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
                max = Point3::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
            }
        }
    }
    if !min.x.is_finite() {
        return (Point3::origin(), Point3::origin());
    }
    (min, max)
}

fn boxed(x: f64, y: f64, z: f64) -> Solid {
    let v = builder::vertex(Point3::origin());
    let e = builder::extrude(&v, Vector3::unit_x() * x);
    let f = builder::extrude(&e, Vector3::unit_y() * y);
    builder::extrude(&f, Vector3::unit_z() * z)
}

impl Body {
    /// A round pin of `radius` along −z from the xy plane, `length` long,
    /// bevelled at 45° down to `point` at its lower end, with a pocket in
    /// its top: `pocket` is the outline on the xy plane, counter-clockwise,
    /// and `depth` how deep it goes. It is put together face by face, as the
    /// kernel cannot cut such a pocket out of a turned body.
    pub fn pocketed_pin(
        radius: f64,
        length: f64,
        point: f64,
        pocket: &[[f64; 2]],
        depth: f64,
    ) -> Result<Body> {
        let bevel = radius - point;
        let inside = |p: &[f64; 2]| p[0].hypot(p[1]) < radius - MIN_SIZE;
        if !(point > MIN_SIZE && bevel >= 0.0 && depth > MIN_SIZE && depth < length - bevel)
            || pocket.len() < 3
            || !pocket.iter().all(inside)
        {
            return Err(CoreError::new(
                ErrorKind::InvalidInput,
                "the pocket or the bevel does not fit the pin",
            ));
        }
        let broken = |e: String| CoreError::new(ErrorKind::InvalidResult, e);
        let ring = |radius: f64, z: f64| -> Wire {
            let start = builder::vertex(Point3::new(radius, 0.0, z));
            builder::revolve(
                &start,
                Point3::new(0.0, 0.0, z),
                Vector3::unit_z(),
                builder::SweepAngle::Closed,
                4,
            )
        };
        let outline = |z: f64| -> Wire {
            let corners: Vec<Vertex> = pocket
                .iter()
                .map(|p| builder::vertex(Point3::new(p[0], p[1], z)))
                .collect();
            (0..corners.len())
                .map(|i| builder::line(&corners[i], &corners[(i + 1) % corners.len()]))
                .collect()
        };
        let flat = |wires: Vec<Wire>| -> Result<Face> {
            builder::try_attach_plane(wires).map_err(|e| broken(format!("an end of the pin: {e}")))
        };
        let skin = |from: &Wire, to: &Wire| -> Result<Shell> {
            builder::try_wire_homotopy(from, to)
                .map_err(|e| broken(format!("a wall of the pin: {e}")))
        };
        let (lowest, above, top) = (
            ring(point, -length),
            ring(radius, -length + bevel),
            ring(radius, 0.0),
        );
        let (mouth, floor) = (outline(0.0), outline(-depth));
        let mut shell = Shell::new();
        shell.push(flat(vec![lowest.inverse()])?);
        if bevel > MIN_SIZE {
            shell.extend(skin(&lowest, &above)?);
            shell.extend(skin(&above, &top)?);
        } else {
            shell.extend(skin(&lowest, &top)?);
        }
        shell.push(flat(vec![top, mouth.inverse()])?);
        shell.extend(skin(&mouth, &floor)?);
        shell.push(flat(vec![floor])?);
        Body::checked(Solid::new(vec![shell]))
    }
}

/// How finely a result is meshed to see that it holds together.
const SOUND_TOLERANCE: f64 = 0.02;

fn cylinder(radius: f64, height: f64) -> Result<Solid> {
    let v = builder::vertex(Point3::new(radius, 0.0, 0.0));
    let circle = builder::revolve(
        &v,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        4,
    );
    let disk = builder::try_attach_plane(&[circle])
        .map_err(|e| CoreError::new(ErrorKind::InvalidResult, format!("the base disk: {e}")))?;
    Ok(builder::extrude(&disk, Vector3::unit_z() * height))
}

fn sphere(radius: f64) -> Solid {
    let v = builder::vertex(Point3::new(0.0, 0.0, radius));
    let arc: Wire = builder::revolve(
        &v,
        Point3::origin(),
        Vector3::unit_x(),
        builder::SweepAngle::Partial(Rad(PI)),
        3,
    );
    Solid::new(vec![builder::revolve_wire(
        &arc,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        4,
    )])
}

fn cone(radius: f64, height: f64) -> Solid {
    let apex = builder::vertex(Point3::new(0.0, 0.0, height));
    let rim = builder::vertex(Point3::new(radius, 0.0, 0.0));
    let centre = builder::vertex(Point3::origin());
    let profile: Wire = vec![builder::line(&apex, &rim), builder::line(&rim, &centre)].into();
    Solid::new(vec![builder::revolve_wire(
        &profile,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        4,
    )])
}

fn torus(major: f64, minor: f64) -> Solid {
    let v = builder::vertex(Point3::new(major, 0.0, minor));
    let tube = builder::revolve(
        &v,
        Point3::new(major, 0.0, 0.0),
        Vector3::unit_y(),
        builder::SweepAngle::Closed,
        2,
    );
    Solid::new(vec![builder::revolve_wire(
        &tube,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        2,
    )])
}

/// A position or offset within [`MAX_SIZE`] of the origin on every axis.
pub fn check_position(p: [f64; 3]) -> Result<()> {
    match p.iter().find(|v| !v.is_finite() || v.abs() > MAX_SIZE) {
        Some(bad) => Err(CoreError::new(
            ErrorKind::InvalidInput,
            format!("coordinate {bad} mm is not a number within {MAX_SIZE} mm of the origin"),
        )),
        None => Ok(()),
    }
}

/// Faces lying in one plane and covering each other in part can defeat the
/// mesh boolean. `b` made larger by a few microns about its middle turns
/// such a touch into a thin overlap, which it can cut.
fn nudged(a: &Facets, operation: Boolean, b: &Facets) -> Option<Facets> {
    let mut min = [f64::MAX; 3];
    let mut max = [f64::MIN; 3];
    for p in &b.positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    [0.002, 0.01, 0.05].into_iter().find_map(|by| {
        let mut grown = b.clone();
        for p in &mut grown.positions {
            for i in 0..3 {
                let middle = (min[i] + max[i]) / 2.0;
                let half = (max[i] - min[i]) / 2.0;
                if half > 0.0 {
                    p[i] = middle + (p[i] - middle) * (1.0 + by / half);
                }
            }
        }
        a.boolean(operation, &grown).ok()
    })
}

#[cfg(test)]
mod tessellation_tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use crate::Primitive;

    #[test]
    fn a_long_cylinder_needs_no_more_triangles_than_a_short_one() {
        let triangles = |height: f64| {
            let cylinder = Primitive::Cylinder {
                radius: 43.0,
                height,
            }
            .build([0.0; 3])
            .unwrap();
            cylinder.facets(0.14).unwrap().triangles.len()
        };
        let (short, long) = (triangles(90.0), triangles(1300.0));

        assert!(long < 600 && long == short, "{short} {long}");
    }
}

#[cfg(test)]
mod sound_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_result_with_more_gone_than_the_tool_holds_is_refused() {
        let block = |size: [f64; 3]| Primitive::Box { size }.build([0.0; 3]).unwrap();
        let body = block([40.0, 40.0, 20.0]);
        let drill = Primitive::Cylinder {
            radius: 5.0,
            height: 30.0,
        }
        .build([20.0, 20.0, -5.0])
        .unwrap();
        let drilled = body.boolean(Boolean::Difference, &drill).unwrap();
        assert!(body.sound(&drill, Boolean::Difference, &drilled));
        // Far more gone than a drill takes, and material out of nowhere.
        assert!(!body.sound(&drill, Boolean::Difference, &block([40.0, 40.0, 10.0])));
        assert!(!body.sound(&drill, Boolean::Difference, &block([40.0, 40.0, 30.0])));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod enclosed_tests {
    use super::*;

    #[test]
    fn a_tool_inside_the_body_leaves_a_cavity_and_the_body() {
        let block = Primitive::Box {
            size: [100.0, 100.0, 100.0],
        }
        .build([0.0; 3])
        .unwrap();
        let (min, max) = block.bounding_box();
        let at = std::array::from_fn(|i| (min[i] + max[i]) / 2.0 - 5.0);
        let tool = Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build(at)
        .unwrap();
        let cut = block.boolean(Boolean::Difference, &tool).unwrap();
        let volume = cut.mass_properties(0.1).volume;
        assert!((volume - 999_000.0).abs() < 1.0, "volume {volume}");
        assert_eq!(cut.bounding_box(), block.bounding_box());
        assert_eq!(cut.face_count(), 12);
        // The body with its cavity is still cut: a pit in the top, one in
        // the side, and one that opens the cavity.
        for (size, from) in [
            ([10.0, 10.0, 10.0], [-5.0, -5.0, 45.0]),
            ([10.0, 10.0, 10.0], [45.0, -5.0, -5.0]),
            ([4.0, 4.0, 60.0], [-2.0, -2.0, -2.0]),
        ] {
            let middle: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
            let tool = Primitive::Box { size }
                .build(std::array::from_fn(|i| middle[i] + from[i]))
                .unwrap();
            let again = cut.boolean(Boolean::Difference, &tool).unwrap();
            let volume = again.mass_properties(0.1).volume;
            assert!(
                volume > 990_000.0 && volume < 999_000.0,
                "{from:?}: {volume}"
            );
            assert_eq!(again.bounding_box(), block.bounding_box(), "{from:?}");
        }
    }

    #[test]
    fn a_long_body_is_cut_in_half() {
        let bar = Primitive::Box {
            size: [10.0, 10.0, 200.0],
        }
        .build([0.0; 3])
        .unwrap();
        let (min, max) = bar.bounding_box();
        let middle: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
        // Everything below the middle goes: the half left is shorter, and so
        // is the margin of its box.
        let tool = Primitive::Box {
            size: [40.0, 40.0, 150.0],
        }
        .build([middle[0] - 20.0, middle[1] - 20.0, middle[2] - 150.0])
        .unwrap();
        let half = bar.boolean(Boolean::Difference, &tool).unwrap();
        let volume = half.mass_properties(0.1).volume;
        assert!((volume - 10_000.0).abs() < 1.0, "volume {volume}");
    }
}

#[cfg(test)]
mod pin_tests {
    #![allow(clippy::unwrap_used)]
    use crate::{Boolean, Primitive};

    #[test]
    fn a_round_pin_is_built_again_where_it_was_and_a_tube_is_not_one() {
        let pin = Primitive::Cylinder {
            radius: 34.0,
            height: 6.0,
        }
        .build([0.0; 3])
        .unwrap()
        .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
        .unwrap()
        .translated([-56.0, 7.0, 3.0]);
        let again = pin.plain_pin(0.0).unwrap();
        let (was, is) = (pin.bounding_box(), again.bounding_box());
        for i in 0..3 {
            assert!((was.0[i] - is.0[i]).abs() < 1e-3, "{was:?} {is:?}");
            assert!((was.1[i] - is.1[i]).abs() < 1e-3, "{was:?} {is:?}");
        }
        let core = Primitive::Cylinder {
            radius: 20.0,
            height: 6.0,
        }
        .build([0.0; 3])
        .unwrap();
        let tube = Primitive::Cylinder {
            radius: 34.0,
            height: 6.0,
        }
        .build([0.0; 3])
        .unwrap()
        .boolean(Boolean::Difference, &core)
        .unwrap();
        assert!(tube.plain_pin(0.0).is_none());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod line_tests {
    use super::*;

    #[test]
    fn a_line_of_a_cut_is_divided_on_itself() {
        let block = Primitive::Box {
            size: [40.0, 40.0, 10.0],
        };
        let pin = Primitive::Cylinder {
            radius: 7.25,
            height: 12.0,
        };
        let block = block.build([-20.0, -20.0, 0.0]).unwrap();
        let pin = pin.build([0.0, 0.0, -1.0]).unwrap();
        let (Shape::Exact(a), Shape::Exact(b)) = (&block.shape, &pin.shape) else {
            panic!("both are exact");
        };
        let bored = exact_boolean(a, b, Boolean::Difference, false).unwrap();
        let Shape::Exact(solid) = &bored.shape else {
            panic!("the cut is exact");
        };
        let mut divided = 0;
        for edge in solid.edge_iter() {
            let mut curve = edge.curve();
            if !matches!(curve, Curve::IntersectionCurve(_)) {
                continue;
            }
            let (from, to) = curve.range_tuple();
            let rest = curve.cut(from + (to - from) * 0.3);
            for end in [curve.back(), rest.front()] {
                assert!((end.x.hypot(end.y) - 7.25).abs() < 1e-6, "{end:?}");
                divided += 1;
            }
        }
        assert!(divided > 0);
    }

    #[test]
    fn a_line_that_runs_past_its_corners_goes_one_way() {
        // As the kernel left it at an oil hole of a rocker shaft.
        let at = |x: f64| Point3::new(x, 0.0, 0.0);
        let mut line: Vec<_> = [
            174.0, 174.07, 174.058, 174.026, 173.996, 173.9, 173.2, 172.6, 172.47, 172.5,
        ]
        .map(at)
        .to_vec();
        one_way(&mut line);
        assert!(line.windows(2).all(|w| w[1].x < w[0].x), "{line:?}");
        assert_eq!((line[0], line[line.len() - 1]), (at(174.0), at(172.5)));
        assert!(line.len() >= 5, "{line:?}");
        // A ring of a few chords keeps every corner.
        let mut ring: Vec<_> = (0..=3)
            .map(|k| f64::from(k) * std::f64::consts::TAU / 3.0)
            .map(|a| Point3::new(a.cos(), a.sin(), 0.0))
            .collect();
        one_way(&mut ring);
        assert_eq!(ring.len(), 4);
    }
}
