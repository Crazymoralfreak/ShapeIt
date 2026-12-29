//! Bodies that run into one another: what two of them both fill.
//!
//! Told from their meshes, so round parts that fit each other share thin
//! slivers between the flats of one and the flats of the other. Each
//! separate piece of the shared volume is weighed by how thick it is, and
//! the films are left out.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::body::Body;
use crate::facets::{Facets, Solidified};

/// How finely the bodies are meshed, mm.
const FINE: f64 = 0.02;
/// Cracks in a mesh up to this wide are sewn up, mm: a pair that is judged
/// a little off by the crack is better than one not judged at all.
const WIDEST: f64 = 1.0;
/// Shared pieces thinner than this are the meshes' own, mm.
pub const THINNEST: f64 = 0.05;
/// And so are pieces smaller than this, mm³.
const SMALLEST: f64 = 0.01;

/// Two bodies in one place.
#[derive(Clone, Debug)]
pub struct Clash {
    /// The bodies, as places in the list that was checked.
    pub a: usize,
    pub b: usize,
    /// What both fill, mm³.
    pub volume: f64,
    /// How thick the thickest piece of it is on average, mm.
    pub depth: f64,
    pub min: [f64; 3],
    pub max: [f64; 3],
    /// The separate places where they meet, as one body can be many bolts.
    pub pieces: Vec<Piece>,
    /// The surface of what both fill.
    pub triangles: Vec<[[f64; 3]; 3]>,
}

/// One place where two bodies run into each other.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub volume: f64,
    pub depth: f64,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

/// What came of a check.
#[derive(Clone, Debug, Default)]
pub struct Clashes {
    /// The largest first.
    pub found: Vec<Clash>,
    /// Pairs that could not be compared.
    pub unsure: Vec<(usize, usize)>,
}

/// The pairs of `bodies` that run into one another. `go_on` is asked
/// between pairs; once it says no the rest is left.
pub fn clashes(bodies: &[&Body], go_on: impl Fn() -> bool + Sync) -> Clashes {
    let solids = side_by_side(bodies.len(), |k| {
        if !go_on() {
            return None;
        }
        let facets = bodies[k].facets_sewn(FINE, WIDEST).ok()?;
        let bounds = facets.bounds();
        Some((Solidified::new(&facets).ok()?, bounds))
    });
    let boxes: Vec<_> = (bodies.iter().zip(&solids))
        .map(|(body, solid)| match solid {
            Some((_, bounds)) => *bounds,
            None => body.bounding_box(),
        })
        .collect();
    let mut pairs = Vec::new();
    for a in 0..bodies.len() {
        for b in a + 1..bodies.len() {
            let (one, two) = (boxes[a], boxes[b]);
            if (0..3).all(|i| one.1[i].min(two.1[i]) - one.0[i].max(two.0[i]) > THINNEST) {
                pairs.push((a, b));
            }
        }
    }
    let answers = side_by_side(pairs.len(), |k| {
        let (a, b) = pairs[k];
        if !go_on() {
            return Ok(None);
        }
        let (Some((one, _)), Some((two, _))) = (&solids[a], &solids[b]) else {
            return Err((a, b));
        };
        match one.shared(two) {
            Ok(shared) => Ok(weighed(&shared).map(|w| Clash { a, b, ..w })),
            Err(_) => Err((a, b)),
        }
    });
    let mut out = Clashes::default();
    for answer in answers {
        match answer {
            Ok(clash) => out.found.extend(clash),
            Err(pair) => out.unsure.push(pair),
        }
    }
    out.found.sort_by(|x, y| y.volume.total_cmp(&x.volume));
    out
}

/// The answers of `work` for `0..count`, worked out on several threads.
fn side_by_side<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(count));
    // One is left for the window.
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get().saturating_sub(1))
        .clamp(1, count.max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= count {
                        break;
                    }
                    let answer = work(k);
                    done.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push((k, answer));
                }
            });
        }
    });
    let mut done = done
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    done.sort_by_key(|(k, _)| *k);
    done.into_iter().map(|(_, answer)| answer).collect()
}

/// The pieces of `shared` that are more than a film, together.
fn weighed(shared: &Facets) -> Option<Clash> {
    let mut leader: Vec<u32> = (0..shared.positions.len() as u32).collect();
    fn first(leader: &mut [u32], mut k: u32) -> u32 {
        while leader[k as usize] != k {
            leader[k as usize] = leader[leader[k as usize] as usize];
            k = leader[k as usize];
        }
        k
    }
    for t in &shared.triangles {
        for k in 1..3 {
            let (a, b) = (first(&mut leader, t[0]), first(&mut leader, t[k]));
            leader[a as usize] = b;
        }
    }
    let mut pieces: HashMap<u32, Facets> = HashMap::new();
    for t in &shared.triangles {
        let piece = first(&mut leader, t[0]);
        let piece = pieces.entry(piece).or_default();
        let base = piece.positions.len() as u32;
        piece
            .positions
            .extend(t.map(|i| shared.positions[i as usize]));
        piece.triangles.push([base, base + 1, base + 2]);
    }
    let mut out: Option<Clash> = None;
    for piece in pieces.values() {
        let m = piece.mass_properties();
        // A film of thickness t has t = 2 V / A.
        let depth = 2.0 * m.volume / m.area;
        if m.volume < SMALLEST || depth < THINNEST {
            continue;
        }
        let clash = out.get_or_insert(Clash {
            a: 0,
            b: 0,
            volume: 0.0,
            depth: 0.0,
            min: m.min,
            max: m.max,
            pieces: Vec::new(),
            triangles: Vec::new(),
        });
        clash.pieces.push(Piece {
            volume: m.volume,
            depth,
            min: m.min,
            max: m.max,
        });
        clash.volume += m.volume;
        clash.depth = clash.depth.max(depth);
        for i in 0..3 {
            clash.min[i] = clash.min[i].min(m.min[i]);
            clash.max[i] = clash.max[i].max(m.max[i]);
        }
        clash.triangles.extend(
            piece
                .triangles
                .iter()
                .map(|t| t.map(|i| piece.positions[i as usize])),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::body::{Boolean, Primitive};

    #[test]
    fn only_parts_in_one_place_clash() {
        let block = |at: [f64; 3]| Primitive::Box { size: [10.0; 3] }.build(at).unwrap();
        let hole = Primitive::Cylinder {
            radius: 3.0,
            height: 30.0,
        };
        let drilled = block([0.0; 3])
            .boolean(Boolean::Difference, &hole.build([5.0, 5.0, -10.0]).unwrap())
            .unwrap();
        // A pin that fits its hole, one half a millimetre too thick, a box
        // that only touches and one that goes two millimetres in.
        let fits = hole.build([5.0, 5.0, -10.0]).unwrap();
        let thick = Primitive::Cylinder {
            radius: 3.5,
            height: 30.0,
        }
        .build([5.0, 5.0, -10.0])
        .unwrap();
        let touches = block([10.0, 0.0, 0.0]);
        let deep = block([8.0, 0.0, 0.0]);

        let with = |other: &Body| clashes(&[&drilled, other], || true);
        for other in [&fits, &touches] {
            let c = with(other);
            assert!(
                c.found.is_empty() && c.unsure.is_empty(),
                "{}",
                c.found.len()
            );
        }
        let c = with(&thick);
        let ring = std::f64::consts::PI * (3.5 * 3.5 - 9.0) * 10.0;
        assert!(
            (c.found[0].volume - ring).abs() < 0.03 * ring,
            "{}",
            c.found[0].volume
        );
        assert!((c.found[0].depth - 0.5).abs() < 0.1, "{}", c.found[0].depth);
        let c = with(&deep);
        assert!(
            (c.found[0].volume - 200.0).abs() < 1.0,
            "{}",
            c.found[0].volume
        );
        assert!((c.found[0].max[0] - c.found[0].min[0] - 2.0).abs() < 1e-6);

        // Asked to stop, it finds nothing more.
        assert!(clashes(&[&drilled, &deep], || false).found.is_empty());
    }
}
