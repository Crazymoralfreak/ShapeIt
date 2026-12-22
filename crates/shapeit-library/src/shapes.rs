//! Shapes the parts are built from: loops of a profile, prisms and turned
//! bodies with exact faces, and tubes and closed surfaces as meshes for the
//! shapes the kernel has no surfaces for.

use std::f64::consts::TAU;

use shapeit_core::profile::{Extent, Profile, Segment};
use shapeit_core::{Body, Boolean, CoreError, ErrorKind, Result};

pub(crate) fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

/// Twice the signed area of a polygon: positive counter-clockwise.
fn area2(points: &[[f64; 2]]) -> f64 {
    (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

fn lines(points: &[[f64; 2]]) -> Vec<Segment> {
    (0..points.len())
        .map(|i| Segment::Line {
            a: points[i],
            b: points[(i + 1) % points.len()],
        })
        .collect()
}

/// The outer loop through `points`, turned counter-clockwise.
pub(crate) fn outer(mut points: Vec<[f64; 2]>) -> Vec<Segment> {
    if area2(&points) < 0.0 {
        points.reverse();
    }
    lines(&points)
}

/// A hole through `points`, turned clockwise.
pub(crate) fn hole(mut points: Vec<[f64; 2]>) -> Vec<Segment> {
    if area2(&points) > 0.0 {
        points.reverse();
    }
    lines(&points)
}

/// A circle as one arc: counter-clockwise for an outer loop, clockwise for
/// a hole.
pub(crate) fn circle(center: [f64; 2], radius: f64, hole: bool) -> Vec<Segment> {
    vec![Segment::Arc {
        center,
        radius,
        start: 0.0,
        sweep: if hole { -TAU } else { TAU },
    }]
}

/// `n` corners on a circle of `radius`, the first at `phase` radians.
pub(crate) fn regular(n: usize, radius: f64, phase: f64) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let a = phase + TAU * i as f64 / n as f64;
            [radius * a.cos(), radius * a.sin()]
        })
        .collect()
}

/// A hexagon by its width across flats, flats parallel to x.
pub(crate) fn hexagon(across_flats: f64) -> Vec<[f64; 2]> {
    regular(6, across_flats / 3.0_f64.sqrt(), 0.0)
}

/// A flat area on the plane z = `z`, swept up by `height`.
pub(crate) fn prism(
    outer: Vec<Segment>,
    holes: Vec<Vec<Segment>>,
    z: f64,
    height: f64,
) -> Result<Body> {
    Profile {
        origin: [0.0, 0.0, z],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        outer,
        holes,
    }
    .extrude(Extent::Distance { distance: height })
}

/// A body turned about the z axis from a profile in (radius, z).
pub(crate) fn turned(points: Vec<[f64; 2]>) -> Result<Body> {
    Profile {
        origin: [0.0; 3],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 0.0, 1.0],
        outer: outer(points),
        holes: vec![],
    }
    .revolve([0.0, 0.0], [0.0, 1.0], 360.0)
}

/// A flat area on the xz plane (x across, z up) swept along +y by `length`.
pub(crate) fn slab(points: Vec<[f64; 2]>, length: f64) -> Result<Body> {
    Profile {
        origin: [0.0; 3],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 0.0, 1.0],
        outer: outer(points),
        holes: vec![],
    }
    .extrude(Extent::Distance { distance: -length })
}

pub(crate) fn union(a: &Body, b: &Body) -> Result<Body> {
    a.boolean(Boolean::Union, b)
}

pub(crate) fn cut(a: &Body, b: &Body) -> Result<Body> {
    a.boolean(Boolean::Difference, b)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// A tube of `radius` along the open polyline `path`, `sides` around, with
/// flat ends: a mesh body. Its frame is carried along the path without
/// twisting. Face 0 is the tube, 1 and 2 its ends.
pub(crate) fn tube(path: &[[f64; 3]], radius: f64, sides: usize) -> Result<Body> {
    if path.len() < 2 || sides < 3 {
        return Err(bad("a tube needs a path of two points"));
    }
    let n = path.len();
    let tangent = |i: usize| {
        let (a, b) = if i == 0 {
            (path[0], path[1])
        } else if i == n - 1 {
            (path[n - 2], path[n - 1])
        } else {
            (path[i - 1], path[i + 1])
        };
        unit(sub(b, a)).ok_or_else(|| bad("two points of the path coincide"))
    };
    let t0 = tangent(0)?;
    let helper = if t0[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut normal = unit(cross(t0, helper)).ok_or_else(|| bad("the path has no direction"))?;
    let mut points = Vec::with_capacity(n * sides + 2);
    for (i, p) in path.iter().enumerate() {
        let t = tangent(i)?;
        let along = dot(normal, t);
        normal = unit([
            normal[0] - t[0] * along,
            normal[1] - t[1] * along,
            normal[2] - t[2] * along,
        ])
        .ok_or_else(|| bad("the path turns back on itself"))?;
        let binormal = cross(t, normal);
        for j in 0..sides {
            let a = TAU * j as f64 / sides as f64;
            let (c, s) = (a.cos() * radius, a.sin() * radius);
            points.push([
                p[0] + c * normal[0] + s * binormal[0],
                p[1] + c * normal[1] + s * binormal[1],
                p[2] + c * normal[2] + s * binormal[2],
            ]);
        }
    }
    let mut triangles = Vec::with_capacity(2 * n * sides);
    for i in 0..n - 1 {
        for j in 0..sides {
            let a = i * sides + j;
            let b = i * sides + (j + 1) % sides;
            let c = a + sides;
            let d = b + sides;
            triangles.push(([a, b, c], 0));
            triangles.push(([b, d, c], 0));
        }
    }
    let start = points.len();
    points.push(path[0]);
    let end = points.len();
    points.push(path[n - 1]);
    for j in 0..sides {
        let k = (j + 1) % sides;
        triangles.push(([start, k, j], 1));
        triangles.push(([end, (n - 1) * sides + j, (n - 1) * sides + k], 2));
    }
    Body::from_triangles(&points, &triangles)
}

/// A closed surface about the z axis from z = 0 to `height`: the radius at
/// angle and height is `radius(angle, z)`; `around` points on a ring,
/// `rings` rings. Face 0 is the side, 1 and 2 the bottom and top.
pub(crate) fn surface_of(
    around: usize,
    rings: usize,
    height: f64,
    radius: impl Fn(f64, f64) -> f64,
) -> Result<Body> {
    if around < 3 || rings < 2 {
        return Err(bad("the surface needs at least three points and two rings"));
    }
    let mut points = Vec::with_capacity(around * rings + 2);
    for i in 0..rings {
        let z = height * i as f64 / (rings - 1) as f64;
        for j in 0..around {
            let a = TAU * j as f64 / around as f64;
            let r = radius(a, z);
            points.push([r * a.cos(), r * a.sin(), z]);
        }
    }
    let mut triangles = Vec::with_capacity(2 * around * rings);
    for i in 0..rings - 1 {
        for j in 0..around {
            let a = i * around + j;
            let b = i * around + (j + 1) % around;
            let c = a + around;
            let d = b + around;
            triangles.push(([a, b, c], 0));
            triangles.push(([b, d, c], 0));
        }
    }
    let bottom = points.len();
    points.push([0.0, 0.0, 0.0]);
    let top = points.len();
    points.push([0.0, 0.0, height]);
    let last = (rings - 1) * around;
    for j in 0..around {
        let k = (j + 1) % around;
        triangles.push(([bottom, k, j], 1));
        triangles.push(([top, last + j, last + k], 2));
    }
    Body::from_triangles(&points, &triangles)
}
