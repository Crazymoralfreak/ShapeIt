//! Raising a picture as relief on faces of a mesh (Д-11): the triangles of
//! the faces are split until they are fine enough, then their inner points
//! move along the normal by the brightness of the picture. Points on the
//! outline of the faces stay, so the mesh stays closed.

use std::collections::HashMap;

use shapeit_mesh::Soup;
use shapeit_mesh::linalg::{V3, add, cross, dist, dot, norm, scale, unit};

use crate::Error;

/// The picture and how to raise it.
#[derive(Clone, Debug)]
pub struct Relief {
    /// Brightness 0..1, rows from the top.
    pub pixels: Vec<f32>,
    pub width: usize,
    pub height: usize,
    /// How far white is raised, mm; negative sinks it.
    pub depth: f64,
    /// Longest edge of the raised triangles, mm.
    pub detail: f64,
}

const MAX_TRIANGLES: usize = 600_000;

impl Relief {
    fn sample(&self, u: f64, v: f64) -> f64 {
        let x = (u.clamp(0.0, 1.0) * (self.width - 1) as f64).round() as usize;
        let y = ((1.0 - v.clamp(0.0, 1.0)) * (self.height - 1) as f64).round() as usize;
        f64::from(self.pixels.get(y * self.width + x).copied().unwrap_or(0.0))
    }
}

/// Splits the longest edge of chosen triangles (and of their neighbours
/// across it) until every chosen triangle is finer than `detail`.
fn refine(soup: &mut Soup, chosen: &mut Vec<bool>, detail: f64) -> Result<(), Error> {
    let mut middles: HashMap<(u32, u32), u32> = HashMap::new();
    loop {
        // Edges to split in this pass: the longest of each chosen triangle.
        let mut split: HashMap<(u32, u32), ()> = HashMap::new();
        for (i, t) in soup.triangles.iter().enumerate() {
            if !chosen[i] {
                continue;
            }
            let (mut best, mut length) = (None, detail);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let l = dist(soup.points[a as usize], soup.points[b as usize]);
                if l > length {
                    (best, length) = (Some((a.min(b), a.max(b))), l);
                }
            }
            if let Some(edge) = best {
                split.insert(edge, ());
            }
        }
        if split.is_empty() {
            return Ok(());
        }
        let mut triangles = Vec::with_capacity(soup.triangles.len() * 2);
        let mut flags = Vec::with_capacity(chosen.len() * 2);
        for (i, t) in soup.triangles.clone().into_iter().enumerate() {
            let mids: [Option<u32>; 3] = [0, 1, 2].map(|k| {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let key = (a.min(b), a.max(b));
                split.contains_key(&key).then(|| {
                    *middles.entry(key).or_insert_with(|| {
                        let p = scale(
                            add(soup.points[key.0 as usize], soup.points[key.1 as usize]),
                            0.5,
                        );
                        soup.points.push(p);
                        (soup.points.len() - 1) as u32
                    })
                })
            });
            // Rotate so the split edges come first.
            let count = mids.iter().flatten().count();
            let r = match count {
                1 => mids.iter().position(Option::is_some).unwrap_or(0),
                2 => (mids.iter().position(Option::is_none).unwrap_or(0) + 1) % 3,
                _ => 0,
            };
            let v = [t[r], t[(r + 1) % 3], t[(r + 2) % 3]];
            let m = [mids[r], mids[(r + 1) % 3], mids[(r + 2) % 3]];
            match (m[0], m[1], m[2]) {
                (None, _, _) => triangles.push(v),
                (Some(a), None, _) => triangles.extend([[v[0], a, v[2]], [a, v[1], v[2]]]),
                (Some(a), Some(b), None) => {
                    triangles.extend([[v[0], a, v[2]], [a, b, v[2]], [a, v[1], b]]);
                }
                (Some(a), Some(b), Some(c)) => {
                    triangles.extend([[v[0], a, c], [a, v[1], b], [c, b, v[2]], [a, b, c]])
                }
            }
            flags.resize(triangles.len(), chosen[i]);
        }
        if triangles.len() > MAX_TRIANGLES {
            return Err(Error::TooLarge);
        }
        soup.triangles = triangles;
        *chosen = flags;
    }
}

/// Raises `relief` on the triangles for which `chosen` is true. The
/// picture spans the box of those triangles seen along their mean normal.
pub fn raise(soup: &Soup, chosen: &[bool], relief: &Relief) -> Result<Soup, Error> {
    if soup.triangles.is_empty() || !chosen.iter().any(|&c| c) {
        return Err(Error::Empty);
    }
    if chosen.len() != soup.triangles.len()
        || relief.width < 2
        || relief.height < 2
        || relief.pixels.len() != relief.width * relief.height
        || !relief.depth.is_finite()
        || !(relief.detail.is_finite() && relief.detail > 0.0)
    {
        return Err(Error::Range);
    }
    let mut soup = soup.clone();
    let mut chosen = chosen.to_vec();
    refine(&mut soup, &mut chosen, relief.detail)?;
    // Directions per point, and which points touch an unchosen triangle.
    let mut normals: Vec<V3> = vec![[0.0; 3]; soup.points.len()];
    let mut fixed = vec![false; soup.points.len()];
    let mut mean: V3 = [0.0; 3];
    for (i, &t) in soup.triangles.iter().enumerate() {
        let n = soup.normal(t);
        if chosen[i] {
            mean = add(mean, n);
        }
        for v in t {
            if chosen[i] {
                normals[v as usize] = add(normals[v as usize], n);
            } else {
                fixed[v as usize] = true;
            }
        }
    }
    let mean = unit(mean);
    if norm(mean) < 0.5 {
        return Err(Error::Range);
    }
    // Picture axes: "right" and "up" seen from outside the faces.
    let up_guess: V3 = if mean[2].abs() > 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let right = unit(cross(up_guess, mean));
    let up = cross(mean, right);
    let mut used: Vec<u32> = soup
        .triangles
        .iter()
        .zip(&chosen)
        .filter(|(_, c)| **c)
        .flat_map(|(t, _)| *t)
        .collect();
    used.sort_unstable();
    used.dedup();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for &v in &used {
        let p = soup.points[v as usize];
        let q = [dot(p, right), dot(p, up)];
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let span = [(hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9)];
    for &v in &used {
        let i = v as usize;
        if fixed[i] {
            continue;
        }
        let p = soup.points[i];
        let u = (dot(p, right) - lo[0]) / span[0];
        let w = (dot(p, up) - lo[1]) / span[1];
        let rise = relief.depth * relief.sample(u, w);
        soup.points[i] = add(p, scale(unit(normals[i]), rise));
    }
    Ok(soup)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use shapeit_mesh::shapes::cube;

    fn top_of(soup: &Soup) -> Vec<bool> {
        soup.triangles
            .iter()
            .map(|&t| unit(soup.normal(t))[2] > 0.99)
            .collect()
    }

    fn white(depth: f64) -> Relief {
        Relief {
            pixels: vec![1.0; 4],
            width: 2,
            height: 2,
            depth,
            detail: 1.0,
        }
    }

    #[test]
    fn a_white_picture_raises_the_top_and_the_mesh_stays_closed() {
        let cube = cube([0.0; 3], [20.0; 3]);
        let out = raise(&cube, &top_of(&cube), &white(1.0)).unwrap();
        assert!(out.is_closed_manifold());
        assert!(out.triangles.len() > 500);
        // The top rose by 1 mm except near its outline.
        let grown = out.volume() - cube.volume();
        assert!(grown > 300.0 && grown <= 400.0, "{grown}");
        let max_z = out.points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        assert!((max_z - 21.0).abs() < 1e-9);
    }

    #[test]
    fn a_black_picture_changes_nothing() {
        let cube = cube([0.0; 3], [20.0; 3]);
        let mut black = white(1.0);
        black.pixels = vec![0.0; 4];
        let out = raise(&cube, &top_of(&cube), &black).unwrap();
        assert!((out.volume() - cube.volume()).abs() < 1e-6);
    }

    #[test]
    fn bad_input_is_refused() {
        let cube = cube([0.0; 3], [20.0; 3]);
        let none = vec![false; cube.triangles.len()];
        assert_eq!(raise(&cube, &none, &white(1.0)), Err(Error::Empty));
        let mut fine = white(1.0);
        fine.detail = 0.001;
        assert_eq!(raise(&cube, &top_of(&cube), &fine), Err(Error::TooLarge));
    }
}
