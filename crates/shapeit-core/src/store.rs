//! A built body as bytes and back, so that a file may keep what was built
//! and open without building it again. Exact solids are kept as the
//! kernel writes them, mesh bodies as their points and triangles.

use monstertruck_modeling::{Curve, Point3, Solid, Surface};
use monstertruck_topology::compress::CompressedSolid;

use crate::body::{Body, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::Facets;

const EXACT: u8 = 1;
const FACETED: u8 = 2;

fn damaged(why: &str) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, format!("stored body: {why}"))
}

impl Body {
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        match &self.shape {
            Shape::Exact(solid) => {
                let mut out = vec![EXACT];
                serde_json::to_writer(&mut out, &solid.compress())
                    .map_err(|e| damaged(&e.to_string()))?;
                Ok(out)
            }
            Shape::Faceted(f) => {
                let size = 13 + f.positions.len() * 24 + f.triangles.len() * 16;
                let mut out = Vec::with_capacity(size);
                out.push(FACETED);
                for n in [f.positions.len(), f.triangles.len(), f.face_count as usize] {
                    out.extend((n as u32).to_le_bytes());
                }
                for p in &f.positions {
                    for v in p {
                        out.extend(v.to_le_bytes());
                    }
                }
                for (t, face) in f.triangles.iter().zip(&f.faces) {
                    for v in t.iter().chain([face]) {
                        out.extend(v.to_le_bytes());
                    }
                }
                Ok(out)
            }
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Body> {
        let (&tag, rest) = bytes.split_first().ok_or_else(|| damaged("empty"))?;
        let shape = match tag {
            EXACT => {
                let solid: CompressedSolid<Point3, Curve, Surface> =
                    serde_json::from_slice(rest).map_err(|e| damaged(&e.to_string()))?;
                Shape::Exact(Solid::extract(solid).map_err(|e| damaged(&e.to_string()))?)
            }
            FACETED => Shape::Faceted(facets(rest)?),
            _ => return Err(damaged("unknown kind")),
        };
        Ok(Body {
            shape,
            shown: Default::default(),
        })
    }
}

fn facets(bytes: &[u8]) -> Result<Facets> {
    let mut at = bytes;
    fn take<const N: usize>(at: &mut &[u8]) -> Result<[u8; N]> {
        let (head, tail) = at
            .split_first_chunk::<N>()
            .ok_or_else(|| damaged("cut short"))?;
        *at = tail;
        Ok(*head)
    }
    let number = |at: &mut &[u8]| take::<4>(at).map(u32::from_le_bytes);
    let (points, triangles) = (number(&mut at)? as usize, number(&mut at)? as usize);
    let face_count = number(&mut at)?;
    // Counts are checked against the length before anything is reserved.
    let wanted = points
        .checked_mul(24)
        .and_then(|p| triangles.checked_mul(16)?.checked_add(p));
    if wanted != Some(at.len()) {
        return Err(damaged("wrong length"));
    }
    let mut out = Facets {
        face_count,
        ..Facets::default()
    };
    for _ in 0..points {
        let mut p = [0.0; 3];
        for v in &mut p {
            *v = f64::from_le_bytes(take::<8>(&mut at)?);
            if !v.is_finite() {
                return Err(damaged("a point that is not a number"));
            }
        }
        out.positions.push(p);
    }
    for _ in 0..triangles {
        let mut t = [0; 3];
        for v in &mut t {
            *v = number(&mut at)?;
            if *v as usize >= points {
                return Err(damaged("a point that is not there"));
            }
        }
        let face = number(&mut at)?;
        if face >= face_count {
            return Err(damaged("a face that is not there"));
        }
        out.triangles.push(t);
        out.faces.push(face);
    }
    out.check()?;
    Ok(out)
}
