//! Fitting planes, spheres, cylinders and cones to points: RANSAC on a
//! repeatable random sequence, then least squares on the points that fit.
//! Used on scans (Д-37) and on patches of meshes (Д-9).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::linalg::{
    Rng, V3, add, cross, dot, eigen, norm, perpendicular, scale, solve, sub, unit,
};

/// A surface found on points. Angles are in degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Primitive {
    Plane { point: V3, normal: V3 },
    Sphere { center: V3, radius: f64 },
    Cylinder { point: V3, axis: V3, radius: f64 },
    Cone { apex: V3, axis: V3, half_angle: f64 },
}

/// Which primitive to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Plane,
    Sphere,
    Cylinder,
    Cone,
}

/// A primitive and how well it fits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fit {
    pub primitive: Primitive,
    /// Points within the tolerance.
    pub inliers: usize,
    /// Root mean square and largest distance of those points, in mm.
    pub rms: f64,
    pub max: f64,
}

impl Primitive {
    /// The distance from `p` to the surface (unsigned).
    pub fn distance(&self, p: V3) -> f64 {
        match *self {
            Self::Plane { point, normal } => dot(sub(p, point), normal).abs(),
            Self::Sphere { center, radius } => (norm(sub(p, center)) - radius).abs(),
            Self::Cylinder {
                point,
                axis,
                radius,
            } => {
                let v = sub(p, point);
                (norm(sub(v, scale(axis, dot(v, axis)))) - radius).abs()
            }
            Self::Cone {
                apex,
                axis,
                half_angle,
            } => {
                let v = sub(p, apex);
                let h = dot(v, axis);
                let r = norm(sub(v, scale(axis, h)));
                let a = half_angle.to_radians();
                (r * a.cos() - h * a.sin()).abs()
            }
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Plane { .. } => Kind::Plane,
            Self::Sphere { .. } => Kind::Sphere,
            Self::Cylinder { .. } => Kind::Cylinder,
            Self::Cone { .. } => Kind::Cone,
        }
    }
}

fn centroid(points: &[V3]) -> V3 {
    let n = points.len().max(1) as f64;
    scale(points.iter().fold([0.0; 3], |s, &p| add(s, p)), 1.0 / n)
}

/// The scatter `Σ (p − c)(p − c)ᵀ`.
fn scatter(points: &[V3], c: V3) -> [[f64; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    for &p in points {
        let d = sub(p, c);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j];
            }
        }
    }
    m
}

pub fn plane_ls(points: &[V3]) -> Option<Primitive> {
    if points.len() < 3 {
        return None;
    }
    let c = centroid(points);
    let (values, vectors) = eigen(scatter(points, c));
    (values[1] > 1e-18).then_some(Primitive::Plane {
        point: c,
        normal: vectors[0],
    })
}

pub fn sphere_ls(points: &[V3]) -> Option<Primitive> {
    if points.len() < 4 {
        return None;
    }
    // Centred first, for a well conditioned system.
    let c0 = centroid(points);
    let mut m = [[0.0; 4]; 4];
    let mut b = [0.0; 4];
    for &p in points {
        let d = sub(p, c0);
        let row = [d[0], d[1], d[2], 1.0];
        let rhs = -dot(d, d);
        for i in 0..4 {
            for j in 0..4 {
                m[i][j] += row[i] * row[j];
            }
            b[i] += row[i] * rhs;
        }
    }
    let x = solve(m, b)?;
    let centre = [-x[0] / 2.0, -x[1] / 2.0, -x[2] / 2.0];
    let r2 = dot(centre, centre) - x[3];
    (r2 > 0.0).then(|| Primitive::Sphere {
        center: add(c0, centre),
        radius: r2.sqrt(),
    })
}

/// A circle through points of a plane by least squares (Kåsa).
fn circle_ls(flat: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    if flat.len() < 3 {
        return None;
    }
    let n = flat.len() as f64;
    let c = flat
        .iter()
        .fold([0.0; 2], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
    let mut m = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for p in flat {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        let row = [x, y, 1.0];
        let rhs = -(x * x + y * y);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            b[i] += row[i] * rhs;
        }
    }
    let s = solve(m, b)?;
    let centre = [-s[0] / 2.0, -s[1] / 2.0];
    let r2 = centre[0] * centre[0] + centre[1] * centre[1] - s[2];
    (r2 > 0.0).then(|| ([c[0] + centre[0], c[1] + centre[1]], r2.sqrt()))
}

/// A cylinder: the axis is where the normals do not point; the circle is
/// fitted to the points seen along it.
pub fn cylinder_ls(points: &[V3], normals: &[V3]) -> Option<Primitive> {
    if points.len() < 6 || normals.len() != points.len() {
        return None;
    }
    let mut m = [[0.0; 3]; 3];
    for &n in normals {
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += n[i] * n[j];
            }
        }
    }
    let (values, vectors) = eigen(m);
    let total = values.iter().sum::<f64>();
    if total <= 0.0 || values[0] / total > 0.05 || values[1] / total < 0.02 {
        return None;
    }
    let axis = vectors[0];
    let u = perpendicular(axis);
    let v = cross(axis, u);
    let flat: Vec<[f64; 2]> = points.iter().map(|&p| [dot(p, u), dot(p, v)]).collect();
    let (c, radius) = circle_ls(&flat)?;
    let along = dot(centroid(points), axis);
    let point = add(add(scale(u, c[0]), scale(v, c[1])), scale(axis, along));
    Some(Primitive::Cylinder {
        point,
        axis,
        radius,
    })
}

/// A cone: the apex is where the tangent planes meet; the normals of a cone
/// lie on a circle of the unit sphere around its axis.
pub fn cone_ls(points: &[V3], normals: &[V3]) -> Option<Primitive> {
    if points.len() < 6 || normals.len() != points.len() {
        return None;
    }
    let mut m = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for (&p, &n) in points.iter().zip(normals) {
        let k = dot(n, p);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += n[i] * n[j];
            }
            b[i] += n[i] * k;
        }
    }
    let apex = solve(m, b)?;
    // Normals turned to one side of their mean before the plane fit.
    let mean = unit(normals.iter().fold([0.0; 3], |s, &n| add(s, n)));
    let units: Vec<V3> = normals
        .iter()
        .map(|&n| {
            if dot(n, mean) < 0.0 {
                scale(n, -1.0)
            } else {
                n
            }
        })
        .collect();
    let Primitive::Plane { normal, .. } = plane_ls(&units)? else {
        return None;
    };
    let axis = if dot(sub(centroid(points), apex), normal) < 0.0 {
        scale(normal, -1.0)
    } else {
        normal
    };
    let angles: Vec<f64> = points
        .iter()
        .map(|&p| dot(unit(sub(p, apex)), axis).clamp(-1.0, 1.0).acos())
        .collect();
    let half = angles.iter().sum::<f64>() / angles.len() as f64;
    (half > 1e-3 && half < std::f64::consts::FRAC_PI_2 - 1e-3).then(|| Primitive::Cone {
        apex,
        axis,
        half_angle: half.to_degrees(),
    })
}

fn least_squares(kind: Kind, points: &[V3], normals: &[V3]) -> Option<Primitive> {
    match kind {
        Kind::Plane => plane_ls(points),
        Kind::Sphere => sphere_ls(points),
        Kind::Cylinder => cylinder_ls(points, normals),
        Kind::Cone => cone_ls(points, normals),
    }
}

/// How `primitive` fits `points` within `tolerance`.
pub fn measure(primitive: Primitive, points: &[V3], tolerance: f64) -> Fit {
    let mut inliers = 0;
    let (mut sum, mut max) = (0.0, 0.0f64);
    for &p in points {
        let d = primitive.distance(p);
        if d <= tolerance {
            inliers += 1;
            sum += d * d;
            max = max.max(d);
        }
    }
    Fit {
        primitive,
        inliers,
        rms: if inliers > 0 {
            (sum / inliers as f64).sqrt()
        } else {
            0.0
        },
        max,
    }
}

/// Fits a primitive of `kind` to `points` (normals are estimated when
/// `normals` is empty): the one most points lie on within `tolerance`.
pub fn fit(kind: Kind, points: &[V3], normals: &[V3], tolerance: f64) -> Option<Fit> {
    let needs = match kind {
        Kind::Plane => 3,
        Kind::Sphere => 4,
        Kind::Cylinder | Kind::Cone => 3,
    };
    if points.len() < needs.max(6) || tolerance.is_nan() || tolerance <= 0.0 {
        return None;
    }
    let estimated;
    let normals = if normals.len() == points.len() {
        normals
    } else {
        estimated = estimate_normals(points, 12);
        &estimated
    };
    let mut rng = Rng::new(0x5EED ^ points.len() as u64);
    let sample = |rng: &mut Rng, k: usize| -> Vec<usize> {
        let mut s = Vec::with_capacity(k);
        while s.len() < k {
            let i = rng.below(points.len());
            if !s.contains(&i) {
                s.push(i);
            }
        }
        s
    };
    let mut best: Option<Fit> = None;
    for _ in 0..300 {
        let s = sample(&mut rng, needs);
        let candidate = match kind {
            Kind::Plane => {
                let [a, b, c] = [points[s[0]], points[s[1]], points[s[2]]];
                let n = unit(cross(sub(b, a), sub(c, a)));
                (norm(n) > 0.0).then_some(Primitive::Plane {
                    point: a,
                    normal: n,
                })
            }
            Kind::Sphere => sphere_ls(&s.iter().map(|&i| points[i]).collect::<Vec<_>>()),
            Kind::Cylinder => {
                cylinder_of_two(points[s[0]], normals[s[0]], points[s[1]], normals[s[1]])
            }
            Kind::Cone => {
                let p: Vec<V3> = s.iter().map(|&i| points[i]).collect();
                let n: Vec<V3> = s.iter().map(|&i| normals[i]).collect();
                cone_of_three(&p, &n)
            }
        };
        let Some(candidate) = candidate else { continue };
        let f = measure(candidate, points, tolerance);
        if best.as_ref().is_none_or(|b| f.inliers > b.inliers) {
            best = Some(f);
        }
    }
    let mut best = best?;
    // Refine on the points that fit, twice.
    for _ in 0..2 {
        let idx: Vec<usize> = (0..points.len())
            .filter(|&i| best.primitive.distance(points[i]) <= tolerance)
            .collect();
        let p: Vec<V3> = idx.iter().map(|&i| points[i]).collect();
        let n: Vec<V3> = idx.iter().map(|&i| normals[i]).collect();
        if let Some(refined) = least_squares(kind, &p, &n) {
            let f = measure(refined, points, tolerance);
            if f.inliers >= best.inliers {
                best = f;
            }
        }
    }
    Some(best)
}

/// A cylinder through two points with their normals.
fn cylinder_of_two(p1: V3, n1: V3, p2: V3, n2: V3) -> Option<Primitive> {
    let axis = unit(cross(n1, n2));
    if norm(axis) == 0.0 {
        return None;
    }
    let u = perpendicular(axis);
    let v = cross(axis, u);
    let flat = |p: V3| [dot(p, u), dot(p, v)];
    let (a, da, b, db) = (flat(p1), flat(n1), flat(p2), flat(n2));
    // a + s·da = b + t·db
    let det = da[0] * (-db[1]) - da[1] * (-db[0]);
    if det.abs() < 1e-12 {
        return None;
    }
    let rx = [b[0] - a[0], b[1] - a[1]];
    let s = (rx[0] * (-db[1]) - rx[1] * (-db[0])) / det;
    let c = [a[0] + s * da[0], a[1] + s * da[1]];
    let r1 = ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt();
    let r2 = ((b[0] - c[0]).powi(2) + (b[1] - c[1]).powi(2)).sqrt();
    let point = add(
        add(scale(u, c[0]), scale(v, c[1])),
        scale(axis, dot(p1, axis)),
    );
    Some(Primitive::Cylinder {
        point,
        axis,
        radius: (r1 + r2) / 2.0,
    })
}

fn cone_of_three(points: &[V3], normals: &[V3]) -> Option<Primitive> {
    let m = [normals[0], normals[1], normals[2]];
    let b = [0, 1, 2].map(|i| dot(normals[i], points[i]));
    let apex = solve(m, b)?;
    let axis = unit(cross(
        sub(normals[1], normals[0]),
        sub(normals[2], normals[0]),
    ));
    if norm(axis) == 0.0 {
        return None;
    }
    let axis = if dot(sub(points[0], apex), axis) < 0.0 {
        scale(axis, -1.0)
    } else {
        axis
    };
    let half = points
        .iter()
        .map(|&p| dot(unit(sub(p, apex)), axis).clamp(-1.0, 1.0).acos())
        .sum::<f64>()
        / 3.0;
    (half > 1e-3 && half < std::f64::consts::FRAC_PI_2 - 1e-3).then(|| Primitive::Cone {
        apex,
        axis,
        half_angle: half.to_degrees(),
    })
}

/// Normals of points from their `k` nearest neighbours (direction either
/// way).
pub fn estimate_normals(points: &[V3], k: usize) -> Vec<V3> {
    let size = crate::size(points);
    let n = points.len().max(1) as f64;
    let cell = (size / n.cbrt()).max(1e-9) * 1.5;
    let key = |p: V3| p.map(|v| (v / cell).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, &p) in points.iter().enumerate() {
        grid.entry(key(p)).or_default().push(i);
    }
    points
        .iter()
        .map(|&p| {
            let c = key(p);
            let mut near: Vec<(f64, usize)> = Vec::new();
            for r in 1i64..=3 {
                near.clear();
                for x in -r..=r {
                    for y in -r..=r {
                        for z in -r..=r {
                            if let Some(list) = grid.get(&[c[0] + x, c[1] + y, c[2] + z]) {
                                near.extend(list.iter().map(|&j| (norm(sub(points[j], p)), j)));
                            }
                        }
                    }
                }
                if near.len() > k {
                    break;
                }
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let pts: Vec<V3> = near.iter().take(k + 1).map(|&(_, j)| points[j]).collect();
            match plane_ls(&pts) {
                Some(Primitive::Plane { normal, .. }) => normal,
                _ => [0.0, 0.0, 1.0],
            }
        })
        .collect()
}

/// The points within `thickness / 2` of a plane, in the plane's own
/// coordinates along `u` and `normal × u`.
pub fn section(points: &[V3], origin: V3, normal: V3, u: V3, thickness: f64) -> Vec<[f64; 2]> {
    let normal = unit(normal);
    let u = unit(sub(u, scale(normal, dot(u, normal))));
    let v = cross(normal, u);
    points
        .iter()
        .filter(|&&p| dot(sub(p, origin), normal).abs() <= thickness / 2.0)
        .map(|&p| {
            let d = sub(p, origin);
            [dot(d, u), dot(d, v)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// Noise in ±`amp` from a repeatable sequence.
    fn noise(rng: &mut Rng, amp: f64) -> f64 {
        (rng.next_u64() % 2001) as f64 / 1000.0 * amp - amp
    }

    fn cylinder_cloud(noise_amp: f64) -> Vec<V3> {
        let mut rng = Rng::new(7);
        let mut pts = Vec::new();
        for i in 0..40 {
            for j in 0..20 {
                let a = 2.0 * PI * f64::from(i) / 40.0;
                let r = 12.0 + noise(&mut rng, noise_amp);
                pts.push([5.0 + r * a.cos(), -3.0 + f64::from(j), 2.0 + r * a.sin()]);
            }
        }
        // Outliers: a plane under it.
        for i in 0..100 {
            pts.push([f64::from(i % 10) * 4.0, f64::from(i / 10) * 2.0, -30.0]);
        }
        pts
    }

    #[test]
    fn a_cylinder_is_found_within_the_noise() {
        let pts = cylinder_cloud(0.05);
        let f = fit(Kind::Cylinder, &pts, &[], 0.2).unwrap_or_else(|| unreachable!());
        let Primitive::Cylinder {
            point,
            axis,
            radius,
        } = f.primitive
        else {
            unreachable!()
        };
        assert!((radius - 12.0).abs() < 0.05, "{radius}");
        assert!(dot(axis, [0.0, 1.0, 0.0]).abs() > 0.999);
        assert!((point[0] - 5.0).abs() < 0.1 && (point[2] - 2.0).abs() < 0.1);
        assert!(f.inliers >= 790 && f.max <= 0.2 && f.rms < 0.06);
    }

    #[test]
    fn plane_sphere_and_cone() {
        let mut rng = Rng::new(3);
        let plane: Vec<V3> = (0..200)
            .map(|i| {
                let (x, y) = (f64::from(i % 20), f64::from(i / 20));
                [x, y, 0.5 * x + 0.25 * y + 3.0 + noise(&mut rng, 0.01)]
            })
            .collect();
        let f = fit(Kind::Plane, &plane, &[], 0.05).unwrap_or_else(|| unreachable!());
        assert_eq!(f.inliers, 200);

        let sphere: Vec<V3> = (0..400)
            .map(|i| {
                let (a, b) = (f64::from(i) * 0.7, f64::from(i) * 0.31);
                [
                    1.0 + 8.0 * a.cos() * b.sin(),
                    2.0 + 8.0 * a.sin() * b.sin(),
                    3.0 + 8.0 * b.cos(),
                ]
            })
            .collect();
        let f = fit(Kind::Sphere, &sphere, &[], 0.01).unwrap_or_else(|| unreachable!());
        let Primitive::Sphere { center, radius } = f.primitive else {
            unreachable!()
        };
        assert!((radius - 8.0).abs() < 1e-6 && norm(sub(center, [1.0, 2.0, 3.0])) < 1e-6);

        // A cone with apex at the origin, axis +z, half angle 30°.
        let t = 30f64.to_radians().tan();
        let mut pts = Vec::new();
        let mut normals = Vec::new();
        for i in 0..36 {
            for j in 1..15 {
                let a = 2.0 * PI * f64::from(i) / 36.0;
                let h = f64::from(j);
                pts.push([h * t * a.cos(), h * t * a.sin(), h]);
                let n = unit([a.cos(), a.sin(), -t]);
                normals.push(n);
            }
        }
        let f = fit(Kind::Cone, &pts, &normals, 0.01).unwrap_or_else(|| unreachable!());
        let Primitive::Cone {
            apex, half_angle, ..
        } = f.primitive
        else {
            unreachable!()
        };
        assert!((half_angle - 30.0).abs() < 1e-6 && norm(apex) < 1e-6);
    }

    #[test]
    fn a_section_takes_the_slice() {
        let pts = cylinder_cloud(0.0);
        let slice = section(&pts, [0.0, 5.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 0.5);
        assert_eq!(slice.len(), 40);
    }

    #[test]
    fn too_few_points_or_a_bad_tolerance_fit_nothing() {
        assert!(fit(Kind::Plane, &[[0.0; 3]; 2], &[], 0.1).is_none());
        assert!(fit(Kind::Plane, &[[0.0; 3]; 10], &[], f64::NAN).is_none());
    }
}
