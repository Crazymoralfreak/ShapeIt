//! An enclosure for a printed circuit board (Д-3): a box around the
//! board's outline with a floor, standoffs under its mounting holes with
//! pilot holes for self-tapping screws, openings in the walls where
//! connectors reach an edge, and a lid with a lip that presses into the
//! box. The box follows the board's overall rectangle (✅*: not the exact
//! outline of a shaped board).

use serde::{Deserialize, Serialize};
use shapeit_core::{Body, Boolean, CoreError, ErrorKind, Primitive, Result};

/// Where a connector meets the wall: the edge, the span along it, and its
/// side of the board.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    /// 0: −x (left), 1: +x (right), 2: −y (front), 3: +y (back).
    pub edge: u8,
    /// Where it runs along the edge, mm.
    pub from: f64,
    pub to: f64,
    /// On the bottom side of the board.
    #[serde(default)]
    pub bottom: bool,
}

/// What the box is built around.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardShape {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub thickness: f64,
    /// Mounting holes: centre and diameter.
    pub holes: Vec<([f64; 2], f64)>,
    pub openings: Vec<Opening>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Params {
    pub wall: f64,
    pub floor: f64,
    /// Gap between the board and the walls.
    pub clearance: f64,
    /// Height of the standoffs the board sits on.
    pub standoff: f64,
    /// Free height above the board.
    pub above: f64,
    pub lid: f64,
    /// Height of a connector opening above the board.
    pub port: f64,
    /// Gap of the lid's lip in the box, for a press fit.
    pub fit: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            wall: 2.0,
            floor: 2.0,
            clearance: 1.0,
            standoff: 5.0,
            above: 15.0,
            lid: 2.0,
            port: 8.0,
            fit: 0.2,
        }
    }
}

fn bad(text: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, text)
}

fn block(min: [f64; 3], max: [f64; 3]) -> Result<Body> {
    Primitive::Box {
        size: [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
    }
    .build(min)
}

fn post(center: [f64; 2], z: f64, radius: f64, height: f64) -> Result<Body> {
    Primitive::Cylinder { radius, height }.build([center[0], center[1], z])
}

impl Params {
    fn check(&self, board: &BoardShape) -> Result<()> {
        let sizes = [
            ("wall", self.wall, 0.8, 20.0),
            ("floor", self.floor, 0.8, 20.0),
            ("clearance", self.clearance, 0.0, 50.0),
            ("standoff", self.standoff, 1.0, 100.0),
            ("above", self.above, 1.0, 500.0),
            ("lid", self.lid, 0.8, 20.0),
            ("port", self.port, 1.0, 100.0),
            ("fit", self.fit, 0.0, 1.0),
        ];
        for (name, v, lo, hi) in sizes {
            if !(lo..=hi).contains(&v) {
                return Err(bad(format!("{name} must be from {lo} to {hi} mm, not {v}")));
            }
        }
        let size = [board.max[0] - board.min[0], board.max[1] - board.min[1]];
        if !(size[0] > 1.0 && size[1] > 1.0 && size.iter().all(|s| s.is_finite())) {
            return Err(bad("the board has no size"));
        }
        if !(board.thickness > 0.1 && board.thickness < 20.0) {
            return Err(bad("the board's thickness must be from 0.1 to 20 mm"));
        }
        Ok(())
    }

    /// Inside of the walls, xy.
    fn inner(&self, b: &BoardShape) -> ([f64; 2], [f64; 2]) {
        let c = self.clearance;
        ([b.min[0] - c, b.min[1] - c], [b.max[0] + c, b.max[1] + c])
    }

    /// Height of the top of the walls.
    fn height(&self, b: &BoardShape) -> f64 {
        self.floor + self.standoff + b.thickness + self.above
    }

    /// Height of the board's top face.
    pub fn board_top(&self, b: &BoardShape) -> f64 {
        self.floor + self.standoff + b.thickness
    }
}

/// The box: walls, floor, standoffs and openings.
pub fn base(board: &BoardShape, p: &Params) -> Result<Body> {
    p.check(board)?;
    let (lo, hi) = p.inner(board);
    let w = p.wall;
    let h = p.height(board);
    let mut body = block([lo[0] - w, lo[1] - w, 0.0], [hi[0] + w, hi[1] + w, h])?;
    let hollow = block([lo[0], lo[1], p.floor], [hi[0], hi[1], h + 1.0])?;
    body = body.boolean(Boolean::Difference, &hollow)?;
    for (center, d) in &board.holes {
        if !(*d > 0.5 && *d < 10.0) {
            continue;
        }
        let r = d / 2.0 + 1.6;
        let standoff = post(*center, p.floor - 0.01, r, p.standoff + 0.01)?;
        body = body.boolean(Boolean::Union, &standoff)?;
        let pilot = post(*center, p.floor + 0.5, 0.8 * d / 2.0, p.standoff)?;
        body = body.boolean(Boolean::Difference, &pilot)?;
    }
    let top = p.board_top(board);
    for o in &board.openings {
        let (z0, z1) = if o.bottom {
            (p.floor + 0.5, top - board.thickness)
        } else {
            (top - 0.5, (top + p.port).min(h + 1.0))
        };
        if z1 - z0 < 0.5 || o.to - o.from < 0.5 {
            continue;
        }
        let (a, b) = (o.from - 0.5, o.to + 0.5);
        let cut = match o.edge {
            0 => block([lo[0] - w - 1.0, a, z0], [lo[0] + 0.01, b, z1]),
            1 => block([hi[0] - 0.01, a, z0], [hi[0] + w + 1.0, b, z1]),
            2 => block([a, lo[1] - w - 1.0, z0], [b, lo[1] + 0.01, z1]),
            _ => block([a, hi[1] - 0.01, z0], [b, hi[1] + w + 1.0, z1]),
        }?;
        body = body.boolean(Boolean::Difference, &cut)?;
    }
    Ok(body)
}

/// The lid, sitting on the box: a plate and a lip that goes into it.
pub fn lid(board: &BoardShape, p: &Params) -> Result<Body> {
    p.check(board)?;
    let (lo, hi) = p.inner(board);
    let w = p.wall;
    let h = p.height(board);
    let plate = block([lo[0] - w, lo[1] - w, h], [hi[0] + w, hi[1] + w, h + p.lid])?;
    let g = p.fit;
    let lip_wall = 1.6_f64
        .min((hi[0] - lo[0]) / 4.0)
        .min((hi[1] - lo[1]) / 4.0);
    let depth = 3.0_f64.min(p.above / 2.0);
    let lip = block(
        [lo[0] + g, lo[1] + g, h - depth],
        [hi[0] - g, hi[1] - g, h + 0.01],
    )?;
    let inside = block(
        [lo[0] + g + lip_wall, lo[1] + g + lip_wall, h - depth - 1.0],
        [hi[0] - g - lip_wall, hi[1] - g - lip_wall, h + 0.02],
    )?;
    let ring = lip.boolean(Boolean::Difference, &inside)?;
    plate.boolean(Boolean::Union, &ring)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn board() -> BoardShape {
        BoardShape {
            min: [0.0, 0.0],
            max: [60.0, 40.0],
            thickness: 1.6,
            holes: vec![([4.0, 4.0], 3.2), ([56.0, 36.0], 3.2)],
            openings: vec![Opening {
                edge: 3,
                from: 25.0,
                to: 35.0,
                bottom: false,
            }],
        }
    }

    #[test]
    fn the_box_and_lid_have_the_volumes_of_their_parts() {
        let p = Params::default();
        let b = board();
        let base = base(&b, &p).unwrap();
        let v = base.mass_properties(0.01).volume;
        // Walls and floor of a 66 × 46 × 23.6 box, 62 × 42 inside, the
        // standoffs and the opening are small next to that.
        let shell = 66.0 * 46.0 * 23.6 - 62.0 * 42.0 * 21.6;
        assert!((v - shell).abs() < 0.08 * shell, "{v} {shell}");
        let lid = lid(&b, &p).unwrap();
        let lv = lid.mass_properties(0.01).volume;
        assert!(
            lv > 66.0 * 46.0 * 2.0 && lv < 66.0 * 46.0 * 2.0 * 1.6,
            "{lv}"
        );
    }

    #[test]
    fn nonsense_is_refused() {
        let p = Params {
            wall: 0.1,
            ..Params::default()
        };
        assert!(base(&board(), &p).is_err());
        let mut b = board();
        b.max = b.min;
        assert!(lid(&b, &Params::default()).is_err());
    }
}
