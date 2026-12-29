//! Steps that replace a body by a mesh made from it: filling it with a
//! lattice (plan Д-10) and raising a picture as relief on a face (Д-11).
//! They are computed again whenever the body changes.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use shapeit_analysis::{Lattice, Pattern, Relief, lattice, relief};
use shapeit_core::{Body, CoreError, ErrorKind};
use shapeit_mesh::Soup;
use shapeit_mesh::deviation::closest_on_triangle;
use shapeit_mesh::linalg::{V3, dist};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LatticePattern {
    Gyroid,
    SchwarzP,
    Honeycomb,
    Struts,
}

impl LatticePattern {
    pub const ALL: [LatticePattern; 4] = [
        LatticePattern::Gyroid,
        LatticePattern::SchwarzP,
        LatticePattern::Honeycomb,
        LatticePattern::Struts,
    ];

    fn core(self) -> Pattern {
        match self {
            LatticePattern::Gyroid => Pattern::Gyroid,
            LatticePattern::SchwarzP => Pattern::SchwarzP,
            LatticePattern::Honeycomb => Pattern::Honeycomb,
            LatticePattern::Struts => Pattern::Struts,
        }
    }
}

/// A grey picture kept in the document: one byte per pixel, rows from the
/// top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub data: String,
}

pub const MAX_PICTURE: u32 = 512;

impl Picture {
    pub fn pack(width: u32, height: u32, grey: &[u8]) -> Self {
        Picture {
            width,
            height,
            data: STANDARD.encode(grey),
        }
    }

    fn unpack(&self) -> Result<Vec<f32>, CoreError> {
        let size_ok = |v: u32| (2..=MAX_PICTURE).contains(&v);
        let data = STANDARD
            .decode(&self.data)
            .map_err(|_| invalid("the picture of the relief is damaged"))?;
        if !size_ok(self.width)
            || !size_ok(self.height)
            || data.len() != self.width as usize * self.height as usize
        {
            return Err(invalid("the picture of the relief is damaged"));
        }
        Ok(data.into_iter().map(|v| f32::from(v) / 255.0).collect())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "process", rename_all = "snake_case")]
pub enum Process {
    Lattice {
        pattern: LatticePattern,
        cell: f64,
        thickness: f64,
        /// The solid skin, mm; 0 for none.
        shell: f64,
        /// The step of the sampling grid, mm.
        step: f64,
    },
    Relief {
        /// A point on the face that is raised.
        at: [f64; 3],
        /// How far white is raised, mm; negative sinks it.
        depth: f64,
        /// The longest edge of the raised triangles, mm.
        detail: f64,
        picture: Picture,
    },
}

fn invalid(message: &str) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn analysis(e: shapeit_analysis::Error) -> CoreError {
    use shapeit_analysis::Error as E;
    match e {
        E::Empty => invalid("nothing is left of the body"),
        E::Open => invalid("the body is not closed"),
        E::Range => invalid("a number is out of range"),
        E::TooLarge => invalid("too fine for this size: use a larger step or detail"),
    }
}

fn soup_of(body: &Body) -> Result<(Soup, Vec<u32>), CoreError> {
    let (lo, hi) = body.bounding_box();
    let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max);
    let (points, triangles, faces) = body.triangles((size * 1e-3).max(1e-3))?;
    Ok((Soup { points, triangles }, faces))
}

fn body_of(soup: &Soup, faces: Option<&[u32]>) -> Result<Body, CoreError> {
    Body::from_triangles(&soup.points, &soup.indexed(faces))
}

/// The face of the triangle nearest `at`.
fn face_at(soup: &Soup, faces: &[u32], at: V3) -> Option<u32> {
    (0..soup.triangles.len())
        .min_by(|&i, &j| {
            let d = |k: usize| {
                let [a, b, c] = soup.corners(soup.triangles[k]);
                dist(at, closest_on_triangle(at, a, b, c))
            };
            d(i).total_cmp(&d(j))
        })
        .and_then(|i| faces.get(i).copied())
}

impl Process {
    pub fn apply(&self, body: &Body) -> Result<Body, CoreError> {
        let (soup, faces) = soup_of(body)?;
        match self {
            Process::Lattice {
                pattern,
                cell,
                thickness,
                shell,
                step,
            } => {
                let l = Lattice {
                    pattern: pattern.core(),
                    cell: *cell,
                    thickness: *thickness,
                    shell: *shell,
                    step: *step,
                };
                let out = lattice::fill(&soup, &l).map_err(analysis)?;
                body_of(&out, None)
            }
            Process::Relief {
                at,
                depth,
                detail,
                picture,
            } => {
                let face = face_at(&soup, &faces, *at).ok_or_else(|| invalid("no face there"))?;
                let chosen: Vec<bool> = faces.iter().map(|&f| f == face).collect();
                let relief = Relief {
                    pixels: picture.unpack()?,
                    width: picture.width as usize,
                    height: picture.height as usize,
                    depth: *depth,
                    detail: *detail,
                };
                let out = relief::raise(&soup, &chosen, &relief).map_err(analysis)?;
                body_of(&out, None)
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use shapeit_core::Primitive;

    use super::*;

    fn cube() -> Body {
        Primitive::Box {
            size: [20.0, 20.0, 20.0],
        }
        .build([0.0, 0.0, 0.0])
        .unwrap()
    }

    #[test]
    fn a_lattice_makes_the_body_lighter() {
        let p = Process::Lattice {
            pattern: LatticePattern::Gyroid,
            cell: 10.0,
            thickness: 1.0,
            shell: 1.0,
            step: 0.5,
        };
        let out = p.apply(&cube()).unwrap();
        let v = out.mass_properties(0.01).volume;
        assert!(v > 1500.0 && v < 6000.0, "{v}");
    }

    #[test]
    fn a_relief_raises_the_face_it_points_at() {
        let p = Process::Relief {
            at: [10.0, 10.0, 20.0],
            depth: 1.0,
            detail: 1.0,
            picture: Picture::pack(2, 2, &[255; 4]),
        };
        let out = p.apply(&cube()).unwrap();
        let (lo, hi) = out.bounding_box();
        assert!(
            (hi[2] - 21.0).abs() < 1e-6 && lo[2].abs() < 1e-6,
            "{lo:?} {hi:?}"
        );
    }

    #[test]
    fn a_damaged_picture_is_refused() {
        let p = Process::Relief {
            at: [0.0; 3],
            depth: 1.0,
            detail: 1.0,
            picture: Picture {
                width: 3,
                height: 3,
                data: "AAAA".into(),
            },
        };
        assert!(p.apply(&cube()).is_err());
    }
}
