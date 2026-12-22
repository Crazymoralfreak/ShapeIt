//! G-code for the machine. Drilling cycles are written out as moves, so
//! that every controller understands them.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::Stock;
use crate::paths::{MoveKind, Toolpath};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Post {
    #[default]
    Grbl,
    Linuxcnc,
    Mach3,
    /// Marlin with a laser: no Z, power on the cuts.
    MarlinLaser,
    /// A person's own header, tool change and footer. `{tool}` and `{rpm}`
    /// are replaced.
    Template {
        header: String,
        tool_change: String,
        footer: String,
    },
}

impl Post {
    pub const BUILT_IN: [Post; 4] = [Post::Grbl, Post::Linuxcnc, Post::Mach3, Post::MarlinLaser];

    pub fn name(&self) -> &'static str {
        match self {
            Post::Grbl => "GRBL",
            Post::Linuxcnc => "LinuxCNC",
            Post::Mach3 => "Mach3/4",
            Post::MarlinLaser => "Marlin (laser)",
            Post::Template { .. } => "Template",
        }
    }

    fn parts(&self) -> (&str, &str, &str) {
        match self {
            Post::Grbl => (
                "G21\nG90\nG17\nG54",
                "M5\n(load tool {tool})\nM0\nM3 S{rpm}",
                "M5\nM30",
            ),
            Post::Linuxcnc => (
                "G21\nG90\nG17\nG54\nG64 P0.01",
                "M5\nT{tool} M6\nG43 H{tool}\nM3 S{rpm}",
                "M5\nM2",
            ),
            Post::Mach3 => (
                "G21\nG90\nG17\nG54",
                "M5\nT{tool} M6\nG43 H{tool}\nM3 S{rpm}",
                "M5\nM30",
            ),
            Post::MarlinLaser => ("G21\nG90", "M5", "M5"),
            Post::Template {
                header,
                tool_change,
                footer,
            } => (header, tool_change, footer),
        }
    }
}

/// Where X0 Y0 is; Z0 is always the top of the stock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Corner,
    Centre,
}

/// The program for the toolpaths.
pub fn gcode(post: &Post, origin: Origin, stock: &Stock, paths: &[Toolpath]) -> String {
    let zero = match origin {
        Origin::Corner => [stock.min[0], stock.min[1], stock.max[2]],
        Origin::Centre => [
            (stock.min[0] + stock.max[0]) / 2.0,
            (stock.min[1] + stock.max[1]) / 2.0,
            stock.max[2],
        ],
    };
    let laser = *post == Post::MarlinLaser;
    let (header, tool_change, footer) = post.parts();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "(ShapeIt: check the path and the zero point on the machine before cutting)"
    );
    let _ = writeln!(
        out,
        "(stock {:.1} x {:.1} x {:.1} mm, zero at its top {})",
        stock.max[0] - stock.min[0],
        stock.max[1] - stock.min[1],
        stock.max[2] - stock.min[2],
        match origin {
            Origin::Corner => "lower left corner",
            Origin::Centre => "centre",
        }
    );
    let _ = writeln!(out, "{header}");
    let mut loaded = None;
    for path in paths {
        let tool = &path.tool;
        if loaded != Some(tool.number) {
            loaded = Some(tool.number);
            let text = tool_change
                .replace("{tool}", &tool.number.to_string())
                .replace("{rpm}", &format!("{:.0}", tool.rpm));
            let _ = writeln!(out, "{text}");
        }
        // A laser cuts each line once: only the deepest pass counts.
        let lowest = path
            .moves
            .iter()
            .map(|m| m.to[2])
            .fold(f64::INFINITY, f64::min);
        let mut feed = 0.0;
        for m in &path.moves {
            let p = [m.to[0] - zero[0], m.to[1] - zero[1], m.to[2] - zero[2]];
            if laser {
                match m.kind {
                    MoveKind::Rapid => {
                        let _ = writeln!(out, "M5\nG0 X{:.3} Y{:.3}", p[0], p[1]);
                    }
                    MoveKind::Cut if m.to[2] <= lowest + 1e-6 => {
                        let _ = writeln!(
                            out,
                            "M4 S255\nG1 X{:.3} Y{:.3} F{:.0}",
                            p[0], p[1], tool.feed
                        );
                    }
                    _ => {}
                }
                continue;
            }
            let at = format!("X{:.3} Y{:.3} Z{:.3}", p[0], p[1], p[2]);
            match m.kind {
                MoveKind::Rapid => {
                    let _ = writeln!(out, "G0 {at}");
                }
                MoveKind::Plunge | MoveKind::Cut => {
                    let now = if m.kind == MoveKind::Plunge {
                        tool.plunge
                    } else {
                        tool.feed
                    };
                    if (now - feed).abs() > 0.5 {
                        feed = now;
                        let _ = writeln!(out, "G1 {at} F{now:.0}");
                    } else {
                        let _ = writeln!(out, "G1 {at}");
                    }
                }
            }
        }
    }
    let _ = writeln!(out, "{footer}");
    out
}

/// The first line a controller could not read: every line is comments and
/// words of one letter and a number, motion has a feed, and the program
/// ends.
pub fn check_gcode(program: &str) -> Result<(), String> {
    let mut fed = false;
    for (number, line) in program.lines().enumerate() {
        let wrong = |why: &str| Err(format!("line {}: {why}", number + 1));
        let mut code = String::new();
        let mut depth = 0;
        for c in line.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                ';' if depth == 0 => break,
                _ if depth == 0 => code.push(c),
                _ => {}
            }
        }
        if depth != 0 {
            return wrong("a comment is not closed");
        }
        let mut words = Vec::new();
        for word in code.split_whitespace() {
            let mut chars = word.chars();
            let Some(letter) = chars.next().filter(char::is_ascii_uppercase) else {
                return wrong("a word starts with a capital letter");
            };
            let Ok(value) = chars.as_str().parse::<f64>() else {
                return wrong("a word is a letter and a number");
            };
            if !value.is_finite() {
                return wrong("a number is not finite");
            }
            words.push((letter, value));
        }
        fed |= words.iter().any(|w| w.0 == 'F' && w.1 > 0.0);
        if words.contains(&('G', 1.0)) && !fed {
            return wrong("a cut before any feed");
        }
    }
    Ok(())
}
