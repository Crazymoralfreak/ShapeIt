//! Lofts and sweeps (plan phase 4). Both skin a row of closed sections
//! with ruled faces and cap the ends: a loft between profiles, a sweep
//! between copies of one profile carried along a path. The kernel has no
//! sweep along a curve, so a path is a polyline (arcs are sampled) and
//! each corner is a mitre: straight runs and corners are exact.

use monstertruck_modeling::*;

use crate::body::{Body, MIN_SIZE};
use crate::error::{CoreError, ErrorKind, Result};
use crate::profile::Profile;

/// Points on a section: a loop is resampled to this many by length, so
/// every section has the same number of edges.
pub const SECTION_POINTS: usize = 64;

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn v(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

impl Profile {
    /// The outer loop as `n` points evenly spaced by length, in space.
    fn section(&self, n: usize) -> Result<Vec<Vector3>> {
        if !self.holes.is_empty() {
            return Err(bad(
                "a loft or sweep profile must be one loop, without holes",
            ));
        }
        let pieces = self.outer.len();
        if pieces == 0 {
            return Err(bad("the profile is empty"));
        }
        // Fine samples of the loop, then evenly by length along them.
        let mut fine: Vec<[f64; 2]> = Vec::new();
        for s in &self.outer {
            let k = 64;
            for i in 0..k {
                fine.push(s.point(i as f64 / k as f64));
            }
        }
        let mut lengths = vec![0.0];
        for i in 0..fine.len() {
            let (a, b) = (fine[i], fine[(i + 1) % fine.len()]);
            let step = (b[0] - a[0]).hypot(b[1] - a[1]);
            lengths.push(lengths[i] + step);
        }
        let total = lengths[fine.len()];
        if total < MIN_SIZE {
            return Err(bad("the profile has no length"));
        }
        let mut out = Vec::with_capacity(n);
        let mut j = 0;
        for i in 0..n {
            let want = total * i as f64 / n as f64;
            while lengths[j + 1] < want {
                j += 1;
            }
            let span = (lengths[j + 1] - lengths[j]).max(1e-15);
            let t = (want - lengths[j]) / span;
            let (a, b) = (fine[j], fine[(j + 1) % fine.len()]);
            let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            let w = self.world_point(p);
            out.push(v(w));
        }
        Ok(out)
    }

    /// A solid through `profiles` in order, each joined to the next by
    /// ruled faces; the first and last are its ends.
    pub fn loft(profiles: &[Profile]) -> Result<Body> {
        if profiles.len() < 2 {
            return Err(bad("a loft needs at least two profiles"));
        }
        let mut sections: Vec<Vec<Vector3>> = Vec::new();
        for p in profiles {
            let mut s = p.section(SECTION_POINTS)?;
            if let Some(last) = sections.last() {
                align(last, &mut s);
            }
            sections.push(s);
        }
        skin(&sections)
    }

    /// The profile carried along `path` (points in space), keeping its
    /// place relative to the path's first point and turning with it.
    pub fn sweep(&self, path: &[[f64; 3]]) -> Result<Body> {
        skin(&self.carried(path)?)
    }

    /// The sections of a sweep along `path`, one at each of its points.
    pub(crate) fn carried(&self, path: &[[f64; 3]]) -> Result<Vec<Vec<Vector3>>> {
        let mut points: Vec<Vector3> = Vec::new();
        for p in path {
            let p = v(*p);
            if points
                .last()
                .is_none_or(|q| (p - *q).magnitude() > MIN_SIZE)
            {
                points.push(p);
            }
        }
        if points.len() < 2 {
            return Err(bad("the path needs at least two points apart"));
        }
        let closed_path = (points[0] - points[points.len() - 1]).magnitude() < MIN_SIZE * 10.0;
        if closed_path {
            return Err(bad("a closed path cannot be swept yet; leave a gap"));
        }
        let directions: Vec<Vector3> = points
            .windows(2)
            .map(|w| (w[1] - w[0]).normalize())
            .collect();
        let n = v(self.normal());
        if directions[0].dot(n).abs() < 1e-3 {
            return Err(bad("the path must leave the profile's plane"));
        }
        let base = self.section(SECTION_POINTS)?;
        let start = points[0];
        // The section on each run: the first as drawn, the next ones turned
        // by the least rotation from one run's direction to the next.
        let mut runs: Vec<Vec<Vector3>> = vec![base.iter().map(|q| q - start).collect()];
        for k in 1..directions.len() {
            let turned = runs[k - 1]
                .iter()
                .map(|q| turn(*q, directions[k - 1], directions[k]))
                .collect();
            runs.push(turned);
        }
        let mut sections = Vec::with_capacity(points.len());
        sections.push(runs[0].iter().map(|q| points[0] + q).collect::<Vec<_>>());
        for i in 1..points.len() - 1 {
            // The mitre plane halves the corner; the incoming run's section
            // is carried along its direction onto it.
            let (d0, d1) = (directions[i - 1], directions[i]);
            let mitre = (d0 + d1).normalize();
            if (d0 + d1).magnitude() < 1e-6 {
                return Err(bad("the path turns straight back on itself"));
            }
            let section = runs[i - 1]
                .iter()
                .map(|q| {
                    let p = points[i] + q;
                    p - d0 * ((p - points[i]).dot(mitre) / d0.dot(mitre))
                })
                .collect();
            sections.push(section);
        }
        let last = points.len() - 1;
        sections.push(runs[last - 1].iter().map(|q| points[last] + q).collect());
        Ok(sections)
    }
}

/// `q` turned by the least rotation that takes `from` to `to` (both unit).
fn turn(q: Vector3, from: Vector3, to: Vector3) -> Vector3 {
    let axis = from.cross(to);
    let sin = axis.magnitude();
    let cos = from.dot(to);
    if sin < 1e-12 {
        return q;
    }
    let k = axis / sin;
    // Rodrigues.
    q * cos + k.cross(q) * sin + k * k.dot(q) * (1.0 - cos)
}

/// Turns `next` (and reverses it if that matches better) so its points
/// follow `previous` point for point, without a twist.
fn align(previous: &[Vector3], next: &mut Vec<Vector3>) {
    let n = next.len();
    let cost = |s: &[Vector3], shift: usize| -> f64 {
        (0..n)
            .map(|i| (s[(i + shift) % n] - previous[i]).magnitude2())
            .sum()
    };
    let best = |s: &[Vector3]| {
        (0..n)
            .map(|k| (k, cost(s, k)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, f64::INFINITY))
    };
    let (shift, forward) = best(next);
    let mut reversed = next.clone();
    reversed.reverse();
    let (back_shift, backward) = best(&reversed);
    let (source, shift) = if backward < forward {
        (reversed, back_shift)
    } else {
        (next.clone(), shift)
    };
    *next = (0..n).map(|i| source[(i + shift) % n]).collect();
}

fn rings(sections: &[Vec<Vector3>]) -> Vec<Wire> {
    sections
        .iter()
        .map(|s| {
            let vertices: Vec<Vertex> = s
                .iter()
                .map(|p| builder::vertex(Point3::new(p.x, p.y, p.z)))
                .collect();
            (0..vertices.len())
                .map(|i| builder::line(&vertices[i], &vertices[(i + 1) % vertices.len()]))
                .collect()
        })
        .collect()
}

/// A hollow sweep: the walls of `outer` and `inner` and a ring at each end.
pub(crate) fn skin_tube(outer: &[Vec<Vector3>], inner: &[Vec<Vector3>]) -> Result<Body> {
    let failed = |e: String| CoreError::new(ErrorKind::InvalidResult, e);
    let (outer, inner) = (rings(outer), rings(inner));
    let walls = |wires: &[Wire]| -> Result<Vec<Face>> {
        let shell: Shell =
            builder::try_skin_wires(wires).map_err(|e| failed(format!("the sides: {e}")))?;
        Ok(shell.face_iter().cloned().collect())
    };
    let ring = |at: usize| -> Result<Face> {
        builder::try_attach_plane(&[outer[at].clone(), inner[at].inverse()])
            .map_err(|e| failed(format!("an end: {e}")))
    };
    let (out, within) = (walls(&outer)?, walls(&inner)?);
    let (first, last) = (ring(0)?, ring(outer.len() - 1)?);
    let turned = |f: &Face, yes: bool| if yes { f.inverse() } else { f.clone() };
    for way in 0..16u8 {
        let bit = |k: u8| way & (1 << k) != 0;
        let mut faces: Vec<Face> = out.iter().map(|f| turned(f, bit(0))).collect();
        faces.extend(within.iter().map(|f| turned(f, bit(1))));
        faces.push(turned(&first, bit(2)));
        faces.push(turned(&last, bit(3)));
        let shell: Shell = faces.into_iter().collect();
        let Ok(solid) = Solid::try_new(vec![shell]) else {
            continue;
        };
        let Ok(body) = Body::checked(solid) else {
            continue;
        };
        if body.mass_properties(0.1).volume > 0.0 {
            return Ok(body);
        }
    }
    Err(failed("the pipe's walls cross each other".to_owned()))
}

/// The closed solid through `sections`: ruled faces between neighbours and
/// a flat cap at each end.
fn skin(sections: &[Vec<Vector3>]) -> Result<Body> {
    let wires = rings(sections);
    let side: Shell = builder::try_skin_wires(&wires)
        .map_err(|e| CoreError::new(ErrorKind::InvalidResult, format!("the sides: {e}")))?;
    let cap = |wire: &Wire| -> Result<Face> {
        builder::try_attach_plane(std::slice::from_ref(wire))
            .map_err(|e| CoreError::new(ErrorKind::InvalidResult, format!("an end: {e}")))
    };
    let first = cap(&wires[0])?;
    let last = cap(&wires[wires.len() - 1])?;
    let sides: Vec<Face> = side.face_iter().cloned().collect();
    let crossed = || CoreError::new(ErrorKind::InvalidResult, "the sections cross each other");
    // The ends must turn the way the sides do; whichever pair closes the
    // shell is the one.
    for (a, b) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut faces = sides.clone();
        faces.push(if a { first.inverse() } else { first.clone() });
        faces.push(if b { last.inverse() } else { last.clone() });
        let shell: Shell = faces.iter().cloned().collect();
        let Ok(solid) = Solid::try_new(vec![shell]) else {
            continue;
        };
        let body = Body::checked(solid).map_err(|_| crossed())?;
        if body.mass_properties(0.1).volume > 0.0 {
            return Ok(body);
        }
        // Inside out: every face the other way.
        let shell: Shell = faces.iter().map(Face::inverse).collect();
        let solid = Solid::try_new(vec![shell]).map_err(|_| crossed())?;
        let body = Body::checked(solid).map_err(|_| crossed())?;
        return if body.mass_properties(0.1).volume > 0.0 {
            Ok(body)
        } else {
            Err(crossed())
        };
    }
    Err(crossed())
}
