//! 2.5D machining (plan phase 15, Д-8): toolpaths for facing, outer
//! contours, pockets, drilling and engraving made from the part itself, a
//! height-map simulation, G-code and the route card. Sizes in mm, feeds in
//! mm/min, Z up.

use serde::{Deserialize, Serialize};

mod field;
mod paths;
mod post;
mod sim;

pub use field::Mesh;
pub use paths::{Move, MoveKind, Toolpath, Warning, toolpaths};
pub use post::{Origin, Post, check_gcode, gcode};
pub use sim::{Simulation, simulate};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    EndMill,
    Drill,
    Engraver,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub number: u32,
    pub kind: ToolKind,
    pub diameter: f64,
    /// How deep it can cut before the shank rubs.
    pub flute: f64,
    pub rpm: f64,
    pub feed: f64,
    pub plunge: f64,
    /// The most taken off in one pass, mm down.
    pub stepdown: f64,
    /// Sideways between passes, as a share of the diameter.
    pub stepover: f64,
}

impl Tool {
    /// Cutting data that is safe for a hobby router in soft material.
    pub fn new(number: u32, kind: ToolKind, diameter: f64) -> Tool {
        let small = diameter.max(0.1);
        Tool {
            number,
            kind,
            diameter,
            flute: small * 4.0,
            rpm: (60_000.0 / small).clamp(8_000.0, 18_000.0).round(),
            feed: (small * 150.0).clamp(150.0, 1_500.0),
            plunge: (small * 40.0).clamp(50.0, 400.0),
            stepdown: (small * 0.5).clamp(0.2, 5.0),
            stepover: 0.4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    /// The top of the stock down to the top of the part.
    Face { tool: u32 },
    /// Around the outside, with `tabs` bridges that hold the part.
    Contour {
        tool: u32,
        #[serde(default)]
        tabs: u32,
    },
    /// Everything enclosed by the part: pockets and holes.
    Pocket { tool: u32 },
    /// The round holes the drill fits, pecked.
    Drill { tool: u32 },
    /// Along lines, `depth` below the top of the part.
    Engrave {
        tool: u32,
        lines: Vec<Vec<[f64; 2]>>,
        depth: f64,
    },
}

impl Operation {
    pub fn tool(&self) -> u32 {
        match self {
            Operation::Face { tool }
            | Operation::Contour { tool, .. }
            | Operation::Pocket { tool }
            | Operation::Drill { tool }
            | Operation::Engrave { tool, .. } => *tool,
        }
    }
}

/// What to machine and how; kept with the document, the toolpaths follow
/// the part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    /// Stock around the part, sideways and on top.
    pub margin: f64,
    pub top: f64,
    /// Height above the stock for rapid moves.
    pub safe: f64,
    pub tools: Vec<Tool>,
    pub operations: Vec<Operation>,
    pub post: Post,
    pub origin: Origin,
    /// Work done by hand, added to the route card after the machine.
    pub manual: Vec<ManualStep>,
}

/// A step of the process that no toolpath does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualStep {
    pub name: String,
    pub content: String,
    pub equipment: String,
    /// Time for one part, minutes.
    pub minutes: f64,
}

impl Default for Job {
    fn default() -> Self {
        Job {
            margin: 5.0,
            top: 1.0,
            safe: 5.0,
            tools: vec![
                Tool::new(1, ToolKind::EndMill, 6.0),
                Tool::new(2, ToolKind::EndMill, 3.0),
                Tool::new(3, ToolKind::Drill, 5.0),
                Tool::new(4, ToolKind::Engraver, 0.4),
            ],
            operations: vec![
                Operation::Face { tool: 1 },
                Operation::Pocket { tool: 2 },
                Operation::Contour { tool: 1, tabs: 4 },
            ],
            post: Post::Grbl,
            origin: Origin::Corner,
            manual: Vec::new(),
        }
    }
}

/// The block the part is cut from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Stock {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Job {
    pub fn stock(&self, part: &Mesh) -> Stock {
        let (lo, hi) = part.bounds();
        Stock {
            min: [lo[0] - self.margin, lo[1] - self.margin, lo[2]],
            max: [hi[0] + self.margin, hi[1] + self.margin, hi[2] + self.top],
        }
    }

    pub fn tool(&self, number: u32) -> Option<&Tool> {
        self.tools.iter().find(|t| t.number == number)
    }

    /// Sizes that make no sense, before anything is computed.
    pub fn check(&self) -> Result<(), String> {
        let sane = |v: f64, lo: f64, hi: f64| v.is_finite() && v >= lo && v <= hi;
        if !(sane(self.margin, 0.0, 200.0)
            && sane(self.top, 0.0, 100.0)
            && sane(self.safe, 1.0, 200.0))
        {
            return Err("the stock allowance or the safe height is out of range".into());
        }
        for t in &self.tools {
            if !(sane(t.diameter, 0.1, 50.0)
                && sane(t.stepdown, 0.05, 50.0)
                && sane(t.stepover, 0.05, 0.9)
                && sane(t.feed, 1.0, 20_000.0)
                && sane(t.plunge, 1.0, 20_000.0)
                && sane(t.rpm, 0.0, 100_000.0)
                && sane(t.flute, 0.1, 300.0))
            {
                return Err(format!("tool {} has sizes out of range", t.number));
            }
        }
        for o in &self.operations {
            if self.tool(o.tool()).is_none() {
                return Err(format!("there is no tool {}", o.tool()));
            }
        }
        if self.operations.is_empty() {
            return Err("there are no operations".into());
        }
        Ok(())
    }
}
