//! Sizes in the view (plan Д-40): a label next to each selected part and
//! the one under the pointer, the gap between two selected parts, the size
//! and volume of a selected body, and the sizes pinned to the model.
//! Labels are pushed apart so they do not cover each other, and kept
//! inside the view. A click on a label copies its value; a double click on
//! a size that can be changed opens a field for it; a right click on a
//! pinned one unpins it.

use eframe::egui;
use shapeit_core::measure::{EdgeShape, FaceShape, Measure, Measured, between};
use shapeit_document::commands::Part;
use shapeit_document::{PartKind, PinPart, StepId};
use shapeit_i18n::Localizer;
use shapeit_render::glam::DVec3;
use shapeit_ui_kit::Palette;

use crate::document::Workspace;
use crate::size_edit::{self, Editable};
use crate::units::Sizes;

/// Space between a part and its label, and round the text.
const OFFSET: egui::Vec2 = egui::vec2(14.0, -14.0);
const PADDING: egui::Vec2 = egui::vec2(6.0, 3.0);
/// The most labels drawn; more would only cover the model.
const MOST: usize = 16;
/// With more parts selected than this, one label speaks for them all.
const APART: usize = 8;
/// Ticks at the ends of a straight edge's dimension line.
const TICK: f32 = 6.0;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Selected,
    /// Under the pointer, not selected: drawn fainter.
    Hover,
    /// Pinned to the model, with its index among the pins.
    Pinned(usize),
}

struct Label {
    anchor: egui::Pos2,
    lines: Vec<String>,
    kind: Kind,
    /// What a double click changes, if anything.
    editable: Option<Editable>,
}

/// What a label asked for.
pub enum LabelEvent {
    /// A double click on a size that can be changed: edit it in a field
    /// at this point.
    Edit(Editable, egui::Pos2),
    /// A right click on a pinned size.
    Unpin(usize),
}

fn screen_of(p: [f64; 3], screen: &impl Fn(DVec3) -> Option<egui::Pos2>) -> Option<egui::Pos2> {
    screen(DVec3::from(p))
}

pub fn anchor_of(m: &Measure) -> [f64; 3] {
    match m {
        Measure::Edge { at, .. } | Measure::Face { at, .. } | Measure::Vertex { at } => *at,
    }
}

pub fn kind_of(part: Part) -> Option<PartKind> {
    match part {
        Part::Face(_) => Some(PartKind::Face),
        Part::Edge(_) => Some(PartKind::Edge),
        Part::Vertex(_) => Some(PartKind::Vertex),
        Part::Body => None,
    }
}

fn measured(workspace: &Workspace, parts: &[(StepId, Part)]) -> Vec<((StepId, Part), Measured)> {
    parts
        .iter()
        .filter_map(|&(body, part)| Some(((body, part), workspace.measure(body, part)?)))
        .collect()
}

/// The selected parts as they would be pinned: one pin for each, and one
/// for the gap when there are two.
pub fn pins_of_selection(workspace: &Workspace) -> Vec<shapeit_document::Pin> {
    let parts: Vec<PinPart> = measured(workspace, &workspace.parts)
        .into_iter()
        .filter_map(|((body, part), m)| {
            Some(PinPart {
                body,
                kind: kind_of(part)?,
                at: anchor_of(&m.measure),
            })
        })
        .collect();
    let mut pins: Vec<shapeit_document::Pin> = parts
        .iter()
        .map(|p| shapeit_document::Pin { parts: vec![*p] })
        .collect();
    if parts.len() == 2 {
        pins.push(shapeit_document::Pin { parts });
    }
    pins
}

/// The parts a pin is of, in the model as it is now.
pub fn pin_parts(
    workspace: &Workspace,
    pin: &shapeit_document::Pin,
) -> Option<Vec<(StepId, Part)>> {
    pin.parts
        .iter()
        .map(|p| {
            let mesh = workspace.built.meshes.get(&p.body)?;
            Some((p.body, crate::picking::nearest(mesh, p.kind, p.at)?))
        })
        .collect()
}

/// What the labels of the view are drawn from.
pub struct Scene<'a> {
    pub rect: egui::Rect,
    pub workspace: &'a Workspace,
    pub hovered: Option<(StepId, Part)>,
    pub palette: &'a Palette,
    pub sizes: &'a Sizes<'a>,
    pub tr: &'a Localizer,
    /// Where the grips are: labels keep off them.
    pub avoid: Vec<egui::Rect>,
}

pub fn draw(
    ui: &egui::Ui,
    scene: &Scene<'_>,
    screen: impl Fn(DVec3) -> Option<egui::Pos2>,
) -> Option<LabelEvent> {
    let Scene {
        rect,
        workspace,
        hovered,
        palette,
        sizes,
        ..
    } = *scene;
    let painter = ui.painter_at(rect);
    let document = workspace.document();
    // What is not seen has no size written over the view.
    let seen = |body: &StepId| {
        !document.looks.get(body).is_some_and(|l| l.hidden) && !workspace.left_out(*body)
    };
    let mut labels = Vec::new();
    let mut selected = measured(workspace, &workspace.parts);
    selected.retain(|((body, _), _)| seen(body));
    let together = (selected.len() > APART).then(|| counted(sizes, &selected));
    for ((body, part), m) in &selected {
        marks(&painter, m, palette, &screen);
        if together.is_some() {
            continue;
        }
        if let Some(anchor) = screen_of(anchor_of(&m.measure), &screen) {
            labels.push(Label {
                anchor,
                lines: sizes.of(m),
                kind: Kind::Selected,
                editable: size_edit::editable(document, *body, m)
                    .or_else(|| crate::handles::wall_size(workspace, *body, *part)),
            });
        }
    }
    if let Some(lines) = together
        && let Some(anchor) = selected
            .iter()
            .rev()
            .find_map(|(_, m)| screen_of(anchor_of(&m.measure), &screen))
    {
        labels.push(Label {
            anchor,
            lines,
            kind: Kind::Selected,
            editable: None,
        });
    }
    if let [(_, a), (_, b)] = selected.as_slice()
        && let Some(label) = gap(&painter, palette, sizes, a, b, Kind::Selected, &screen)
    {
        labels.push(label);
    }
    // Whole bodies selected without a part of them: size and volume.
    let whole: Vec<StepId> = workspace
        .selection
        .iter()
        .copied()
        .filter(|body| seen(body) && !workspace.parts.iter().any(|(b, _)| b == body))
        .collect();
    // Many of them would hide the model under their labels: one for all.
    let many = whole.len() > APART;
    if many && let Some(label) = all_of(sizes, workspace, &whole, &screen) {
        labels.push(label);
    }
    for body in whole.iter().filter(|_| !many) {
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
                lines: {
                    let mut lines = vec![
                        approx(sizes.sides(&[hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])),
                        approx(format!("V {}", sizes.volume(mass.volume))),
                    ];
                    if document
                        .looks
                        .get(body)
                        .is_some_and(|l| !l.material.is_empty())
                    {
                        let grams = document.material_of(*body).mass(mass.volume);
                        lines.push(approx(format!("m {}", sizes.mass(grams))));
                    }
                    lines
                },
                kind: Kind::Selected,
                editable: None,
            });
        }
    }
    for (index, pin) in document.pins.iter().enumerate() {
        let Some(parts) = pin_parts(workspace, pin) else {
            continue;
        };
        if !parts.iter().all(|(body, _)| seen(body)) {
            continue;
        }
        let found = measured(workspace, &parts);
        let kind = Kind::Pinned(index);
        match found.as_slice() {
            [((body, _), m)] => {
                if let Some(anchor) = screen_of(anchor_of(&m.measure), &screen) {
                    labels.push(Label {
                        anchor,
                        lines: sizes.of(m),
                        kind,
                        editable: size_edit::editable(document, *body, m),
                    });
                }
            }
            [(_, a), (_, b)] => {
                labels.extend(gap(&painter, palette, sizes, a, b, kind, &screen));
            }
            _ => {}
        }
    }
    let hovered = hovered.filter(|p| !workspace.parts.contains(p));
    let under = hovered.and_then(|(body, part)| {
        let found = workspace.measure_soon(body, part);
        if found.is_none() && workspace.measuring(body, part) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        found
    });
    if let Some(m) = under
        && let Some(anchor) = screen_of(anchor_of(&m.measure), &screen)
    {
        labels.push(Label {
            anchor,
            lines: sizes.of(&m),
            kind: Kind::Hover,
            editable: None,
        });
    }
    place(ui, scene, labels)
}

/// How many bodies are selected, the box round them all and their volume.
fn all_of(
    sizes: &Sizes<'_>,
    workspace: &Workspace,
    bodies: &[StepId],
    screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
) -> Option<Label> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let (mut volume, mut exact) = (0.0, true);
    for body in bodies {
        let mass = workspace.built.mass.get(body)?;
        for i in 0..3 {
            lo[i] = lo[i].min(mass.min[i]);
            hi[i] = hi[i].max(mass.max[i]);
        }
        volume += mass.volume;
        exact &= !workspace.built.faceted.contains(body);
    }
    let approx = |t: String| if exact { t } else { format!("≈ {t}") };
    let top = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2]];
    Some(Label {
        anchor: screen_of(top, screen)?,
        lines: vec![
            format!("{} ×", bodies.len()),
            approx(sizes.sides(&[hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])),
            approx(format!("V {}", sizes.volume(volume))),
        ],
        kind: Kind::Selected,
        editable: None,
    })
}

/// How many are selected, and their size when they all have the same one.
fn counted(sizes: &Sizes<'_>, selected: &[((StepId, Part), Measured)]) -> Vec<String> {
    let first = selected
        .first()
        .map(|(_, m)| sizes.of(m))
        .unwrap_or_default();
    if selected.iter().all(|(_, m)| sizes.of(m) == first) {
        let count = selected.len();
        first
            .iter()
            .map(|line| format!("{count} × {line}"))
            .collect()
    } else {
        vec![format!("{} ×", selected.len())]
    }
}

/// The gap between two measured parts, along a dashed line.
fn gap(
    painter: &egui::Painter,
    palette: &Palette,
    sizes: &Sizes<'_>,
    a: &Measured,
    b: &Measured,
    kind: Kind,
    screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
) -> Option<Label> {
    let gap = between(a, b);
    let (from, to) = (screen_of(gap.from, screen)?, screen_of(gap.to, screen)?);
    let stroke = egui::Stroke::new(1.5, palette.accent);
    painter.extend(egui::Shape::dashed_line(&[from, to], stroke, 6.0, 4.0));
    for p in [from, to] {
        painter.circle_filled(p, 3.0, palette.accent);
    }
    Some(Label {
        anchor: from + (to - from) / 2.0,
        lines: vec![sizes.between(&gap)],
        kind,
        editable: None,
    })
}

/// What marks a measured part: a cross at the centre of something round,
/// ticks at the ends of a straight edge.
fn marks(
    painter: &egui::Painter,
    m: &Measured,
    palette: &Palette,
    screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
) {
    let stroke = egui::Stroke::new(1.5, palette.accent);
    match &m.measure {
        Measure::Edge {
            shape: EdgeShape::Circle { centre, .. },
            ..
        }
        | Measure::Face {
            shape: FaceShape::Sphere { centre, .. },
            ..
        } => {
            if let Some(c) = screen_of(*centre, screen) {
                painter.line_segment([c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)], stroke);
                painter.line_segment([c - egui::vec2(0.0, 5.0), c + egui::vec2(0.0, 5.0)], stroke);
            }
        }
        Measure::Edge {
            shape: EdgeShape::Line { start, end },
            ..
        } => {
            if let (Some(a), Some(b)) = (screen_of(*start, screen), screen_of(*end, screen)) {
                let along = (b - a).normalized();
                let across = egui::vec2(-along.y, along.x) * TICK;
                for p in [a, b] {
                    painter.line_segment([p - across, p + across], stroke);
                }
            }
        }
        _ => {}
    }
}

/// Draws the labels, each moved down past those already placed and kept
/// inside the view, with a leader back to its part, and answers clicks on
/// them.
fn place(ui: &egui::Ui, scene: &Scene<'_>, labels: Vec<Label>) -> Option<LabelEvent> {
    let (rect, palette, tr) = (scene.rect, scene.palette, scene.tr);
    let painter = ui.painter_at(rect);
    let mut taken: Vec<egui::Rect> = scene.avoid.clone();
    let font = egui::FontId::proportional(13.0);
    let mut event = None;
    for (n, label) in labels.into_iter().take(MOST).enumerate() {
        if !rect.contains(label.anchor) {
            continue;
        }
        let hover = label.kind == Kind::Hover;
        let text = palette.text.gamma_multiply(if hover { 0.8 } else { 1.0 });
        let galley = painter.layout_no_wrap(label.lines.join("\n"), font.clone(), text);
        let size = galley.size() + PADDING * 2.0;
        let mut at = label.anchor + OFFSET - egui::vec2(0.0, size.y);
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
        let fill = if hover {
            palette.surface_raised.gamma_multiply(0.85)
        } else {
            palette.surface_raised
        };
        let border = match label.kind {
            Kind::Pinned(_) => egui::Stroke::new(1.5, palette.accent),
            _ => egui::Stroke::new(1.0, palette.border),
        };
        painter.rect(boxed, 4.0, fill, border, egui::StrokeKind::Inside);
        painter.galley(boxed.min + PADDING, galley, text);
        // The label of what is under the pointer is not clickable: it
        // would cover what it describes.
        if hover {
            continue;
        }
        let whole = label.lines.join(", ");
        let response = ui
            .interact(
                boxed,
                ui.scope_id().with(("size-label", n)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &whole));
        let mut hint = tr.tr("size-copy-hint");
        if label.editable.is_some() {
            hint = format!("{hint}\n{}", tr.tr("size-edit-hint"));
        }
        if matches!(label.kind, Kind::Pinned(_)) {
            hint = format!("{hint}\n{}", tr.tr("size-unpin-hint"));
        }
        let response = response.on_hover_text(hint);
        if response.double_clicked()
            && let Some(editable) = label.editable
        {
            event = Some(LabelEvent::Edit(editable, boxed.left_bottom()));
        } else if response.clicked() {
            // The first line is the size itself: "R 4,00 мм".
            let value = label.lines.first().cloned().unwrap_or_default();
            ui.ctx()
                .copy_text(value.trim_start_matches("≈ ").to_owned());
        }
        if response.secondary_clicked()
            && let Kind::Pinned(index) = label.kind
        {
            event = Some(LabelEvent::Unpin(index));
        }
    }
    event
}
