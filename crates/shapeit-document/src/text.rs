//! Text in a sketch: the outlines of the letters as closed chains of
//! lines, taken from the Ubuntu Light font that ships with the program
//! (Latin, Cyrillic and Greek).

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

/// Pieces a curve of a letter is cut into.
const PIECES: usize = 5;
/// Font units are measured at this size; the result is scaled from it.
const EM: f32 = 1000.0;

#[derive(Default)]
struct Outline {
    loops: Vec<Vec<[f64; 2]>>,
    current: Vec<[f64; 2]>,
}

impl Outline {
    fn last(&self) -> [f64; 2] {
        self.current.last().copied().unwrap_or([0.0, 0.0])
    }

    fn finish(&mut self) {
        let mut done = std::mem::take(&mut self.current);
        // The end of a contour repeats its start.
        if let (Some(a), Some(b)) = (done.first(), done.last())
            && (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3
        {
            done.pop();
        }
        if done.len() > 2 {
            self.loops.push(done);
        }
    }

    fn curve(&mut self, controls: &[[f64; 2]]) {
        let start = self.last();
        for i in 1..=PIECES {
            let t = i as f64 / PIECES as f64;
            // De Casteljau: any degree.
            let mut p: Vec<[f64; 2]> = std::iter::once(start)
                .chain(controls.iter().copied())
                .collect();
            while p.len() > 1 {
                p = p
                    .windows(2)
                    .map(|w| {
                        [
                            w[0][0] + (w[1][0] - w[0][0]) * t,
                            w[0][1] + (w[1][1] - w[0][1]) * t,
                        ]
                    })
                    .collect();
            }
            self.current.extend(p);
        }
    }
}

fn at(x: f32, y: f32) -> [f64; 2] {
    [f64::from(x), f64::from(y)]
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.current.push(at(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.current.push(at(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.curve(&[at(cx, cy), at(x, y)]);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.curve(&[at(ax, ay), at(bx, by), at(x, y)]);
    }

    fn close(&mut self) {
        self.finish();
    }
}

/// The closed outlines of `text` written from `origin` (the left end of
/// the line it stands on) with capitals `height` tall. `None` when the
/// font cannot be read; a letter it does not have leaves a gap.
pub fn outlines(text: &str, origin: [f64; 2], height: f64) -> Option<Vec<Vec<[f64; 2]>>> {
    let font = FontRef::new(epaint_default_fonts::UBUNTU_LIGHT).ok()?;
    let size = Size::new(EM);
    let location = LocationRef::default();
    let capital = font
        .metrics(size, location)
        .cap_height
        .filter(|h| *h > 0.0)
        .unwrap_or(EM * 0.7);
    let scale = height / f64::from(capital);
    let advances = font.glyph_metrics(size, location);
    let glyphs = font.outline_glyphs();
    let mut out = Vec::new();
    let mut pen_at = 0.0;
    for c in text.chars() {
        let Some(glyph) = font.charmap().map(c) else {
            pen_at += f64::from(EM) * 0.5;
            continue;
        };
        if let Some(drawn) = glyphs.get(glyph) {
            let mut outline = Outline::default();
            drawn
                .draw(DrawSettings::unhinted(size, location), &mut outline)
                .ok()?;
            outline.finish();
            for points in outline.loops {
                out.push(
                    points
                        .into_iter()
                        .map(|p| {
                            [
                                origin[0] + (pen_at + p[0]) * scale,
                                origin[1] + p[1] * scale,
                            ]
                        })
                        .collect(),
                );
            }
        }
        pen_at += f64::from(advances.advance_width(glyph).unwrap_or(EM * 0.5));
    }
    Some(out)
}
