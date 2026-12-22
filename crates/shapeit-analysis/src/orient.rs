//! How to stand a part on the bed (Д-5): tries the directions its faces
//! look in and scores each by the area that hangs over the bed, the area
//! that lies on it and the height.

use shapeit_mesh::Soup;
use shapeit_mesh::linalg::{V3, cross, dot, norm, scale, unit};

use crate::Error;

/// One way to stand a part.
#[derive(Clone, Debug, PartialEq)]
pub struct Orientation {
    /// The direction of the part that goes down to the bed.
    pub down: V3,
    /// Area that needs supports, mm².
    pub overhang: f64,
    /// Area touching the bed, mm².
    pub contact: f64,
    /// Height on the bed, mm.
    pub height: f64,
    pub score: f64,
}

const CANDIDATES: usize = 60;

/// The best `count` ways to stand `soup`, best first. A face hangs when
/// the angle between it and straight down is under `overhang_degrees`.
pub fn orient(soup: &Soup, overhang_degrees: f64, count: usize) -> Result<Vec<Orientation>, Error> {
    if soup.triangles.is_empty() || !soup.is_valid() {
        return Err(Error::Empty);
    }
    if !(overhang_degrees > 0.0 && overhang_degrees < 90.0) {
        return Err(Error::Range);
    }
    let faces: Vec<(V3, f64, [V3; 3])> = soup
        .triangles
        .iter()
        .filter_map(|&t| {
            let n = soup.normal(t);
            let area = norm(n) / 2.0;
            (area > 1e-12).then(|| (unit(n), area, soup.corners(t)))
        })
        .collect();
    let total: f64 = faces.iter().map(|f| f.1).sum();
    // Directions: the normals that carry the most area, then the axes.
    let mut clusters: Vec<(V3, f64)> = Vec::new();
    for &(n, area, _) in &faces {
        match clusters.iter_mut().find(|c| dot(c.0, n) > 0.999) {
            Some(c) => c.1 += area,
            None => clusters.push((n, area)),
        }
    }
    clusters.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut downs: Vec<V3> = clusters.iter().take(CANDIDATES).map(|c| c.0).collect();
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0, 0.0, 1.0] {
                let v: V3 = [x, y, z];
                if norm(v) > 0.0 {
                    downs.push(unit(v));
                }
            }
        }
    }
    let limit = overhang_degrees.to_radians().cos();
    let size = shapeit_mesh::size(&soup.points).max(1e-9);
    let mut all: Vec<Orientation> = downs
        .into_iter()
        .map(|down| {
            let up = scale(down, -1.0);
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for p in &soup.points {
                let h = dot(*p, up);
                lo = lo.min(h);
                hi = hi.max(h);
            }
            let on_bed = lo + size * 1e-4;
            let (mut overhang, mut contact) = (0.0, 0.0);
            for &(n, area, corners) in &faces {
                let towards_bed = dot(n, down);
                if towards_bed > 0.999 && corners.iter().all(|p| dot(*p, up) <= on_bed) {
                    contact += area;
                } else if towards_bed > limit {
                    overhang += area;
                }
            }
            let height = hi - lo;
            let score = 3.0 * overhang / total - 1.0 * contact / total + 0.5 * height / size;
            Orientation {
                down,
                overhang,
                contact,
                height,
                score,
            }
        })
        .collect();
    all.sort_by(|a, b| a.score.total_cmp(&b.score));
    let mut best: Vec<Orientation> = Vec::new();
    for o in all {
        if best.len() == count {
            break;
        }
        // The same way of standing by another face of a symmetric part is
        // no other choice.
        let same = |b: &Orientation| {
            dot(b.down, o.down) >= 0.98
                || ((b.overhang - o.overhang).abs() < total * 1e-3
                    && (b.contact - o.contact).abs() < total * 1e-3
                    && (b.height - o.height).abs() < size * 1e-3)
        };
        if !best.iter().any(same) {
            best.push(o);
        }
    }
    Ok(best)
}

/// The turn that brings `down` to point at the bed: axis and degrees.
pub fn turn_to_bed(down: V3) -> (V3, f64) {
    let bed: V3 = [0.0, 0.0, -1.0];
    let d = unit(down);
    let c = dot(d, bed).clamp(-1.0, 1.0);
    let axis = cross(d, bed);
    if norm(axis) < 1e-9 {
        return ([1.0, 0.0, 0.0], if c > 0.0 { 0.0 } else { 180.0 });
    }
    (unit(axis), c.acos().to_degrees())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use shapeit_mesh::shapes::cube;

    #[test]
    fn a_plate_lies_flat() {
        let plate = cube([0.0, 0.0, 0.0], [40.0, 30.0, 4.0]);
        // Stood on end: the best way is to lay it on a big face again.
        let best = orient(&plate, 45.0, 3).unwrap();
        assert!(best[0].down[2].abs() > 0.99, "{:?}", best[0]);
        assert!((best[0].height - 4.0).abs() < 1e-6);
        assert!((best[0].contact - 1200.0).abs() < 1e-6);
        assert!(best[0].overhang < 1e-6);
        assert!(best.len() == 3);
        assert!(best[0].score <= best[1].score);
    }

    #[test]
    fn a_cube_has_one_way_to_stand_on_a_face() {
        let found = orient(&cube([0.0; 3], [10.0; 3]), 45.0, 5).unwrap();
        let flat = found.iter().filter(|o| o.contact > 99.0).count();
        assert_eq!(flat, 1, "{found:?}");
    }

    #[test]
    fn bad_input_is_refused() {
        assert_eq!(orient(&Soup::default(), 45.0, 3), Err(Error::Empty));
        let cube = cube([0.0; 3], [1.0; 3]);
        assert_eq!(orient(&cube, 0.0, 3), Err(Error::Range));
    }

    #[test]
    fn the_turn_points_down_at_the_bed() {
        assert_eq!(turn_to_bed([0.0, 0.0, -1.0]).1, 0.0);
        assert_eq!(turn_to_bed([0.0, 0.0, 1.0]).1, 180.0);
        let (axis, degrees) = turn_to_bed([1.0, 0.0, 0.0]);
        assert!((degrees - 90.0).abs() < 1e-9);
        assert!(axis[1].abs() > 0.99);
    }
}
