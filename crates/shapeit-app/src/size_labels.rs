//! Sizes in the view (plan Д-40): a label next to each selected part and
//! the one under the pointer, the gap between two selected parts, and the
//! size and volume of a selected body. Labels are pushed apart so they do
//! not cover each other, and kept inside the view.

use eframe::egui;
use shapeit_core::measure::{EdgeShape, FaceShape, Measure, Measured, between};
use shapeit_document::StepId;
use shapeit_document::commands::Part;
use shapeit_render::glam::DVec3;
use shapeit_ui_kit::Palette;

use crate::document::Workspace;
use crate::units::Sizes;

/// Space between a part and its label, and round the text.
const OFFSET: egui::Vec2 = egui::vec2(14.0, -14.0);
const PADDING: egui::Vec2 = egui::vec2(6.0, 3.0);
/// The most labels drawn; more would only cover the model.
const MOST: usize = 12;

struct Label {
    anchor: egui::Pos2,
    lines: Vec<String>,
    /// Under the pointer, not selected: drawn fainter.
    hover: bool,
}

fn screen_of(p: [f64; 3], screen: &impl Fn(DVec3) -> Option<egui::Pos2>) -> Option<egui::Pos2> {
    screen(DVec3::from(p))
}

fn anchor_of(m: &Measure) -> [f64; 3] {
    match m {
        Measure::Edge { at, .. } | Measure::Face { at, .. } | Measure::Vertex { at } => *at,
    }
}

fn measured(workspace: &Workspace) -> Vec<((StepId, Part), Measured)> {
    workspace
        .parts
        .iter()
        .filter_map(|&(body, part)| Some(((body, part), workspace.measure(body, part)?)))
        .collect()
}

pub fn draw(
    painter: &egui::Painter,
    rect: egui::Rect,
    workspace: &Workspace,
    hovered: Option<(StepId, Part)>,
    palette: &Palette,
    sizes: &Sizes<'_>,
    screen: impl Fn(DVec3) -> Option<egui::Pos2>,
) {
    let mut labels = Vec::new();
    let selected = measured(workspace);
    for (_, m) in &selected {
        marks(painter, &m.measure, palette, &screen);
        if let Some(anchor) = screen_of(anchor_of(&m.measure), &screen) {
            labels.push(Label {
                anchor,
                lines: sizes.of(m),
                hover: false,
            });
        }
    }
    // Two parts: the gap between them, along a dashed line.
    if let [(_, a), (_, b)] = selected.as_slice() {
        let gap = between(a, b);
        if let (Some(from), Some(to)) = (screen_of(gap.from, &screen), screen_of(gap.to, &screen)) {
            let stroke = egui::Stroke::new(1.5, palette.accent);
            painter.extend(egui::Shape::dashed_line(&[from, to], stroke, 6.0, 4.0));
            for p in [from, to] {
                painter.circle_filled(p, 3.0, palette.accent);
            }
            labels.push(Label {
                anchor: from + (to - from) / 2.0,
                lines: vec![sizes.between(&gap)],
                hover: false,
            });
        }
    }
    // Whole bodies selected without a part of them: size and volume.
    for body in &workspace.selection {
        if workspace.parts.iter().any(|(b, _)| b == body) {
            continue;
        }
        let Some(mass) = workspace.built.mass.get(body) else {
            continue;
        };
        let (lo, hi) = (mass.min, mass.max);
        let top = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2]];
        let exact = !workspace.built.faceted.contains(body);
        let approx = |t: String| if exact { t } else { format!("≈ {t}") };
        if let Some(anchor) = screen_of(top, &screen) {
            labels.push(Label {
                anchor,
                lines: vec![
                    approx(sizes.sides(&[hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])),
                    approx(format!("V {}", sizes.volume(mass.volume))),
                ],
                hover: false,
            });
        }
    }
    if let Some((body, part)) = hovered
        && !workspace.parts.contains(&(body, part))
        && let Some(m) = workspace.measure(body, part)
        && let Some(anchor) = screen_of(anchor_of(&m.measure), &screen)
    {
        labels.push(Label {
            anchor,
            lines: sizes.of(&m),
            hover: true,
        });
    }
    place(painter, rect, palette, labels);
}

/// Centres of round edges and faces, as a small cross.
fn marks(
    painter: &egui::Painter,
    m: &Measure,
    palette: &Palette,
    screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
) {
    let centre = match m {
        Measure::Edge {
            shape: EdgeShape::Circle { centre, .. },
            ..
        }
        | Measure::Face {
            shape: FaceShape::Sphere { centre, .. },
            ..
        } => Some(*centre),
        _ => None,
    };
    if let Some(c) = centre.and_then(|c| screen_of(c, screen)) {
        let stroke = egui::Stroke::new(1.5, palette.accent);
        painter.line_segment([c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)], stroke);
        painter.line_segment([c - egui::vec2(0.0, 5.0), c + egui::vec2(0.0, 5.0)], stroke);
    }
}

/// Draws the labels, each moved down past those already placed and kept
/// inside `rect`, with a leader back to its part.
fn place(painter: &egui::Painter, rect: egui::Rect, palette: &Palette, labels: Vec<Label>) {
    let mut taken: Vec<egui::Rect> = Vec::new();
    let font = egui::FontId::proportional(13.0);
    for label in labels.into_iter().take(MOST) {
        if !rect.contains(label.anchor) {
            continue;
        }
        let text = palette
            .text
            .gamma_multiply(if label.hover { 0.8 } else { 1.0 });
        let galley = painter.layout_no_wrap(label.lines.join("\n"), font.clone(), text);
        let size = galley.size() + PADDING * 2.0;
        let mut at = label.anchor + OFFSET - egui::vec2(0.0, size.y);
        // Keep inside the view.
        at.x = at.x.min(rect.right() - size.x - 4.0).max(rect.left() + 4.0);
        at.y = at.y.max(rect.top() + 4.0);
        let mut boxed = egui::Rect::from_min_size(at, size);
        for _ in 0..16 {
            match taken.iter().find(|r| r.expand(2.0).intersects(boxed)) {
                Some(r) => boxed = boxed.translate(egui::vec2(0.0, r.bottom() + 4.0 - boxed.top())),
                None => break,
            }
        }
        if boxed.bottom() > rect.bottom() - 4.0 {
            continue;
        }
        taken.push(boxed);
        let line = palette.text_muted;
        let corner = egui::pos2(boxed.left(), boxed.bottom());
        painter.line_segment([label.anchor, corner], egui::Stroke::new(1.0, line));
        painter.circle_filled(label.anchor, 2.5, line);
        let fill = if label.hover {
            palette.surface_raised.gamma_multiply(0.85)
        } else {
            palette.surface_raised
        };
        painter.rect(
            boxed,
            4.0,
            fill,
            egui::Stroke::new(1.0, palette.border),
            egui::StrokeKind::Inside,
        );
        painter.galley(boxed.min + PADDING, galley, text);
    }
}
