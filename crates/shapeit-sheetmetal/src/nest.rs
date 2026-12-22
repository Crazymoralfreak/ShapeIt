//! Laying flat parts out on stock sheets for a laser or a router (Д-7).
//!
//! Each part is turned to the angle (of those allowed) that gives the
//! smallest box, and the boxes are packed into rows, tallest first, sheet
//! after sheet (the "skyline" of shelves). Boxes waste the corners of
//! odd shapes, but the layout is quick, predictable and never overlaps.

use serde::{Deserialize, Serialize};
use shapeit_core::{CoreError, ErrorKind, Result};
use shapeit_io::drawing::{Drawing, Element};

/// A flat part to lay out: its outline and holes as closed polygons, and
/// how many are needed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub outline: Vec<[f64; 2]>,
    #[serde(default)]
    pub holes: Vec<Vec<[f64; 2]>>,
    pub count: usize,
}

/// How to lay the parts out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stock {
    pub width: f64,
    pub height: f64,
    /// Between parts and from the sheet's edges, mm.
    pub gap: f64,
    /// Turns tried, in degrees between them: 90 tries 0, 90, 180, 270;
    /// 0 keeps the parts as drawn.
    pub step: f64,
    /// The sheet has a grain along its width: parts turn only by 180°.
    pub grain: bool,
}

/// One part on a sheet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Placed {
    pub part: usize,
    pub sheet: usize,
    /// Degrees it was turned.
    pub angle: f64,
    /// Where its box's lower left corner is on the sheet.
    pub at: [f64; 2],
    pub outline: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

/// The layout.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Layout {
    pub sheets: usize,
    pub placed: Vec<Placed>,
    /// Parts' area over the sheets' area, 0–1.
    pub usage: f64,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn area(p: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s.abs() / 2.0
}

fn turned(p: &[[f64; 2]], degrees: f64) -> Vec<[f64; 2]> {
    let (s, c) = degrees.to_radians().sin_cos();
    p.iter()
        .map(|q| [q[0] * c - q[1] * s, q[0] * s + q[1] * c])
        .collect()
}

fn bounds(p: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in p {
        for i in 0..2 {
            lo[i] = lo[i].min(q[i]);
            hi[i] = hi[i].max(q[i]);
        }
    }
    (lo, hi)
}

struct Item {
    part: usize,
    angle: f64,
    w: f64,
    h: f64,
    lo: [f64; 2],
}

/// Lays `parts` out on as many `stock` sheets as they need.
pub fn nest(parts: &[Part], stock: &Stock) -> Result<Layout> {
    let ok = |x: f64| x.is_finite() && x > 0.0;
    if !ok(stock.width) || !ok(stock.height) || !(stock.gap.is_finite() && stock.gap >= 0.0) {
        return Err(invalid(
            "the sheet needs a width, a height and a gap of 0 or more",
        ));
    }
    let total: usize = parts.iter().map(|p| p.count).sum();
    if total == 0 {
        return Err(invalid("there is nothing to lay out"));
    }
    if total > 10_000 {
        return Err(invalid(format!(
            "{total} parts are too many to lay out at once"
        )));
    }
    let angles: Vec<f64> = if stock.grain {
        vec![0.0, 180.0]
    } else if stock.step > 0.0 && stock.step.is_finite() {
        let n = ((360.0 / stock.step).floor() as usize).clamp(1, 72);
        (0..n).map(|i| i as f64 * stock.step).collect()
    } else {
        vec![0.0]
    };
    let room = [
        stock.width - 2.0 * stock.gap,
        stock.height - 2.0 * stock.gap,
    ];
    let mut items = Vec::new();
    for (k, part) in parts.iter().enumerate() {
        if part.outline.len() < 3 {
            return Err(invalid(format!("{} has no outline", part.name)));
        }
        // The turn that fits and gives the smallest box, the lower first.
        let best = angles
            .iter()
            .map(|&a| {
                let (lo, hi) = bounds(&turned(&part.outline, a));
                (a, hi[0] - lo[0], hi[1] - lo[1], lo)
            })
            .filter(|(_, w, h, _)| *w <= room[0] + 1e-9 && *h <= room[1] + 1e-9)
            .min_by(|x, y| {
                (x.1 * x.2, x.2)
                    .partial_cmp(&(y.1 * y.2, y.2))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        let Some((angle, w, h, lo)) = best else {
            return Err(invalid(format!(
                "{} does not fit on a {} × {} mm sheet",
                part.name, stock.width, stock.height
            )));
        };
        for _ in 0..part.count {
            items.push(Item {
                part: k,
                angle,
                w,
                h,
                lo,
            });
        }
    }
    items.sort_by(|a, b| b.h.partial_cmp(&a.h).unwrap_or(std::cmp::Ordering::Equal));
    // Shelves: each sheet holds rows; a row is as tall as its first box.
    let mut placed = Vec::new();
    let (mut sheet, mut x, mut y, mut row) = (0usize, stock.gap, stock.gap, 0.0f64);
    for item in &items {
        if x + item.w > stock.width - stock.gap + 1e-9 {
            // A new row.
            x = stock.gap;
            y += row + stock.gap;
            row = 0.0;
        }
        if y + item.h > stock.height - stock.gap + 1e-9 {
            sheet += 1;
            x = stock.gap;
            y = stock.gap;
            row = 0.0;
        }
        let part = &parts[item.part];
        let shift = |p: &[[f64; 2]]| -> Vec<[f64; 2]> {
            turned(p, item.angle)
                .into_iter()
                .map(|q| [q[0] - item.lo[0] + x, q[1] - item.lo[1] + y])
                .collect()
        };
        placed.push(Placed {
            part: item.part,
            sheet,
            angle: item.angle,
            at: [x, y],
            outline: shift(&part.outline),
            holes: part.holes.iter().map(|h| shift(h)).collect(),
        });
        x += item.w + stock.gap;
        row = row.max(item.h);
    }
    let sheets = sheet + 1;
    let used: f64 = parts
        .iter()
        .map(|p| (area(&p.outline) - p.holes.iter().map(|h| area(h)).sum::<f64>()) * p.count as f64)
        .sum();
    Ok(Layout {
        sheets,
        placed,
        usage: used / (sheets as f64 * stock.width * stock.height),
    })
}

impl Layout {
    /// Each sheet as a drawing layer `SHEET_<n>`, the sheets side by side
    /// with their outlines, 1:1 in mm.
    pub fn layers(&self, stock: &Stock) -> Vec<(String, Drawing)> {
        let poly = |p: &[[f64; 2]], dx: f64, out: &mut Vec<Element>| {
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                out.push(Element::Line {
                    a: [a[0] + dx, a[1]],
                    b: [b[0] + dx, b[1]],
                });
            }
        };
        (0..self.sheets)
            .map(|s| {
                let dx = s as f64 * (stock.width + 50.0);
                let mut elements = Vec::new();
                poly(
                    &[
                        [0.0, 0.0],
                        [stock.width, 0.0],
                        [stock.width, stock.height],
                        [0.0, stock.height],
                    ],
                    dx,
                    &mut elements,
                );
                for p in self.placed.iter().filter(|p| p.sheet == s) {
                    poly(&p.outline, dx, &mut elements);
                    for h in &p.holes {
                        poly(h, dx, &mut elements);
                    }
                }
                (
                    format!("SHEET_{}", s + 1),
                    Drawing {
                        elements,
                        skipped: Vec::new(),
                    },
                )
            })
            .collect()
    }

    /// The layout as DXF, a layer per sheet.
    pub fn dxf(&self, stock: &Stock) -> Vec<u8> {
        let layers = self.layers(stock);
        let refs: Vec<(&str, &Drawing)> = layers.iter().map(|(n, d)| (n.as_str(), d)).collect();
        shapeit_io::dxf::write(&refs)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn rect(w: f64, h: f64, count: usize) -> Part {
        Part {
            name: format!("{w}x{h}"),
            outline: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
            holes: Vec::new(),
            count,
        }
    }

    fn stock() -> Stock {
        Stock {
            width: 1000.0,
            height: 500.0,
            gap: 5.0,
            step: 90.0,
            grain: false,
        }
    }

    fn overlap(a: &Placed, b: &Placed) -> bool {
        let (al, ah) = bounds(&a.outline);
        let (bl, bh) = bounds(&b.outline);
        a.sheet == b.sheet
            && al[0] < bh[0] - 1e-9
            && bl[0] < ah[0] - 1e-9
            && al[1] < bh[1] - 1e-9
            && bl[1] < ah[1] - 1e-9
    }

    #[test]
    fn parts_fill_sheets_without_overlap_and_inside() {
        let layout = nest(&[rect(300.0, 200.0, 7), rect(120.0, 80.0, 10)], &stock()).unwrap();
        assert_eq!(layout.placed.len(), 17);
        for (i, a) in layout.placed.iter().enumerate() {
            let (lo, hi) = bounds(&a.outline);
            assert!(
                lo[0] >= 5.0 - 1e-9
                    && lo[1] >= 5.0 - 1e-9
                    && hi[0] <= 995.0 + 1e-9
                    && hi[1] <= 495.0 + 1e-9
            );
            for b in &layout.placed[i + 1..] {
                assert!(!overlap(a, b));
            }
        }
        assert!(layout.sheets >= 2);
        assert!(layout.usage > 0.3 && layout.usage < 1.0, "{}", layout.usage);
        let dxf = layout.dxf(&stock());
        let back = shapeit_io::read_drawing(shapeit_io::Format::Dxf, &dxf).unwrap();
        assert_eq!(back.elements.len(), 4 * (layout.sheets + 17));
    }

    #[test]
    fn a_tall_part_turns_unless_the_grain_forbids() {
        let tall = rect(100.0, 700.0, 1);
        let layout = nest(std::slice::from_ref(&tall), &stock()).unwrap();
        assert!(
            (layout.placed[0].angle - 90.0).abs() < 1e-9
                || (layout.placed[0].angle - 270.0).abs() < 1e-9
        );
        let grain = Stock {
            grain: true,
            ..stock()
        };
        assert!(nest(&[tall], &grain).is_err());
        assert!(nest(&[], &stock()).is_err());
    }
}
