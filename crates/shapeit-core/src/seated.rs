//! Uniting bodies that only touch, a flat face of one lying wholly inside a
//! flat face of the other: a journal on a web, a boss on a plate. The
//! kernel needs surfaces that cross and falls back to a mesh; none is
//! needed here. The wider face gets the outline of the other as a hole, and
//! the other face goes.

use monstertruck_modeling::*;

use crate::body::{Body, Shape};

/// A flat face: where it is and which way is out.
struct Flat {
    origin: Point3,
    normal: Vector3,
    /// Two directions of the plane.
    u: Vector3,
    v: Vector3,
    /// Its outlines as points of the plane, the outer one first.
    wires: Vec<Vec<[f64; 2]>>,
}

fn samples(wire: &Wire) -> Vec<Point3> {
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

fn flat(face: &Face) -> Option<Flat> {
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

fn inside(polygon: &[[f64; 2]], p: [f64; 2]) -> bool {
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
fn clear(polygon: &[[f64; 2]], p: [f64; 2]) -> f64 {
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
    /// Whether the whole of `small`, a face of one outline lying in the same
    /// plane, is within this face, clear of its outlines and holes.
    fn holds(&self, small: &Flat, margin: f64) -> bool {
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

impl Body {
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
            return None;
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
}
