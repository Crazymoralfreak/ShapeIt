//! Bodies: what the kernel builds, wrapped so the rest of ShapeIt never
//! sees kernel types. Every operation checks its result is a closed,
//! manifold solid (NFR 5.2.2) before handing it back.

use std::f64::consts::PI;

use monstertruck_modeling::topology::shell::ShellCondition;
use monstertruck_modeling::*;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, ErrorKind, Result};

/// Tolerances the boolean operations try, finest first, relative to the
/// size of the two bodies. The kernel's booleans work only in a window of
/// tolerance that moves with the model's size (see docs/kernel-probe.md),
/// so both bodies are scaled to unit size first and the result scaled
/// back. The tolerance is how far intersection curves may stray: 0.001 of
/// a 50 mm part is 0.05 mm, as fine as the display mesh.
const BOOLEAN_TOLERANCES: [f64; 7] = [0.001, 0.002, 0.003, 0.005, 0.01, 0.02, 0.05];

/// The smallest size a body may have, in millimetres. Smaller sizes are
/// below the kernel's tolerance and give broken geometry.
pub const MIN_SIZE: f64 = 0.001;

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

/// A solid body.
#[derive(Clone, Debug)]
pub struct Body {
    pub(crate) solid: Solid,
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
        Ok(Self { solid })
    }

    /// `self` combined with `other`.
    pub fn boolean(&self, operation: Boolean, other: &Body) -> Result<Body> {
        // Bodies that are apart: the kernel cannot combine them (it needs
        // surfaces that cross), and the answer needs no kernel.
        if !overlap(self.bounding_box(), other.bounding_box()) {
            return match operation {
                Boolean::Difference => Ok(self.clone()),
                Boolean::Union => {
                    let mut shells = self.solid.boundaries().clone();
                    shells.extend(other.solid.boundaries().iter().cloned());
                    Body::checked(Solid::new(shells))
                }
                Boolean::Intersection => Err(CoreError::new(
                    ErrorKind::InvalidInput,
                    "the bodies do not touch, so they have nothing in common",
                )),
            };
        }
        // Unit size around the common centre.
        let (min, max) = bounds([&self.solid, &other.solid]);
        let centre = Point3::from_vec((min.to_vec() + max.to_vec()) / 2.0);
        let size = (max - min).magnitude().max(MIN_SIZE);
        let to_unit = |solid: &Solid| {
            let moved = builder::translated(solid, -centre.to_vec());
            builder::scaled(&moved, Point3::origin(), Vector3::new(1.0, 1.0, 1.0) / size)
        };
        let (a, b) = (to_unit(&self.solid), to_unit(&other.solid));
        let mut last = String::new();
        for tol in BOOLEAN_TOLERANCES {
            let result = match operation {
                Boolean::Union => monstertruck_solid::or(&a, &b, tol),
                Boolean::Difference => monstertruck_solid::difference(&a, &b, tol),
                Boolean::Intersection => monstertruck_solid::and(&a, &b, tol),
            };
            match result
                .map_err(|e| e.to_string())
                .and_then(|solid| Body::checked(solid).map_err(|e| e.detail))
            {
                Ok(body) => {
                    let back = builder::scaled(
                        &body.solid,
                        Point3::origin(),
                        Vector3::new(size, size, size),
                    );
                    return Body::checked(builder::translated(&back, centre.to_vec()));
                }
                Err(e) => last = e,
            }
        }
        Err(CoreError::new(ErrorKind::Unsupported, last))
    }

    /// The box around the body, from a coarse mesh: vertices alone miss
    /// curved faces (a sphere's are its poles).
    pub fn bounding_box(&self) -> ([f64; 3], [f64; 3]) {
        use monstertruck_meshing::prelude::*;
        let (lo, hi) = bounds([&self.solid]);
        let tolerance = ((hi - lo).magnitude() * 0.005).max(MIN_SIZE);
        let polygon = self.solid.robust_triangulation(tolerance).to_polygon();
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in polygon.positions() {
            for (i, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                min[i] = min[i].min(v);
                max[i] = max[i].max(v);
            }
        }
        // The chords of the mesh cut inside curved faces by up to the
        // tolerance.
        (min.map(|v| v - tolerance), max.map(|v| v + tolerance))
    }

    /// How many faces the body has.
    pub fn face_count(&self) -> usize {
        self.solid.boundaries().iter().map(|s| s.len()).sum()
    }

    /// The body moved by `offset`.
    pub fn translated(&self, offset: [f64; 3]) -> Body {
        Body {
            solid: builder::translated(&self.solid, Vector3::new(offset[0], offset[1], offset[2])),
        }
    }
}

/// Whether two boxes share any volume.
fn overlap((a_min, a_max): ([f64; 3], [f64; 3]), (b_min, b_max): ([f64; 3], [f64; 3])) -> bool {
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
