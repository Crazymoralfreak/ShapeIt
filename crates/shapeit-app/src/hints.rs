//! What to do next: a line at the bottom of the view while a tool waits for
//! a click, the list of everything under the pointer, and measuring.

use eframe::egui;
use shapeit_document::commands::Part;
use shapeit_document::{Operation, StepId};
use shapeit_render::glam::{DQuat, DVec3};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::sketch_mode::Tool;

fn tool_key(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "hint-sketch-select",
        Tool::Line => "hint-sketch-line",
        Tool::Rectangle => "hint-sketch-rectangle",
        Tool::Circle => "hint-sketch-circle",
        Tool::Arc => "hint-sketch-arc",
        Tool::Polygon => "hint-sketch-polygon",
        Tool::Point => "hint-sketch-point",
        Tool::Ellipse => "hint-sketch-ellipse",
        Tool::Spline => "hint-sketch-spline",
        Tool::Text => "hint-sketch-text",
        Tool::Dimension => "hint-sketch-dimension",
        Tool::Trim => "hint-sketch-trim",
        Tool::Construction => "hint-sketch-construction",
        Tool::Project => "hint-sketch-project",
    }
}

fn part_key(part: Part) -> &'static str {
    match part {
        Part::Body => "under-body",
        Part::Face(_) => "under-face",
        Part::Edge(_) => "under-edge",
        Part::Vertex(_) => "under-vertex",
    }
}

impl ShapeItApp {
    fn hint_key(&self) -> Option<&'static str> {
        if let Some(sketch) = &self.sketch {
            Some(tool_key(sketch.tool))
        } else if self.thread_waits.is_some() {
            Some("hint-thread-pick")
        } else if self.viewport.placing.is_some() {
            Some("hint-place")
        } else if self.viewport.path.is_some() {
            Some("hint-space-line")
        } else if self.viewport.fitting {
            Some("hint-fit")
        } else if self.shelling() {
            Some("hint-shell")
        } else if self.feature.is_some() {
            Some("hint-card")
        } else if self.ruler {
            Some(match self.workspace.parts.len() {
                0 => "hint-measure-first",
                1 => "hint-measure-second",
                _ => "hint-measure-done",
            })
        } else {
            None
        }
    }

    /// A pick while measuring keeps the last thing picked and adds to it; a
    /// third starts over.
    pub(crate) fn pick(&mut self, hit: Option<(StepId, Part)>, add: bool) {
        // A card waiting for a point takes the click.
        if self
            .feature
            .as_ref()
            .is_some_and(|c| c.picking != crate::feature_card::Picking::Nothing)
        {
            if let Some((body, part)) = hit {
                self.give_point(body, part);
            }
            return;
        }
        if self.thread_waits.is_some() {
            self.pick_for_thread(hit);
            return;
        }
        let add = if self.ruler && hit.is_some() {
            if self.workspace.parts.len() >= 2 {
                self.workspace.parts.clear();
                self.workspace.selection.clear();
            }
            true
        } else {
            add
        };
        self.workspace.pick_part(hit, add);
    }

    /// The click the thread tool waited for: a round face starts its card,
    /// anything else is said to be of no use and the tool goes on waiting.
    fn pick_for_thread(&mut self, hit: Option<(StepId, Part)>) {
        use shapeit_core::measure::{FaceShape, Measure};
        let Some((body, part)) = hit else {
            return;
        };
        let round = matches!(
            self.workspace.measure(body, part).map(|m| m.measure),
            Some(Measure::Face {
                shape: FaceShape::Cylinder { .. },
                ..
            })
        );
        if round {
            self.stop_waiting_for_thread();
            self.workspace.pick_part(hit, false);
            self.start_thread();
        } else {
            self.notices.push(self.tr.tr("feature-needs-round-face"));
        }
    }

    pub(crate) fn stop_waiting_for_thread(&mut self) {
        if let Some(filter) = self.thread_waits.take()
            && self.workspace.filter == crate::picking::Filter::Faces
        {
            self.workspace.filter = filter;
        }
    }

    /// Hands the point of a picked part to the open card, as it was before
    /// the card's own preview moved it.
    pub(crate) fn give_point(&mut self, body: StepId, part: Part) {
        use crate::feature_card::Kind;
        let Some(point) = (self.workspace.built.meshes.get(&body))
            .and_then(|mesh| crate::picking::anchor(mesh, part))
        else {
            return;
        };
        let Some(card) = &mut self.feature else {
            return;
        };
        let applied = card
            .step
            .and_then(|id| self.workspace.document().steps.iter().find(|s| s.id == id));
        let point = match (&card.kind, applied.map(|s| &s.operation)) {
            (Kind::Move { body: moved, .. }, Some(Operation::Move { offset, .. }))
                if *moved == body =>
            {
                [0, 1, 2].map(|i| point[i] - offset[i])
            }
            (
                Kind::Rotate { body: turned, .. },
                Some(Operation::Rotate {
                    degrees,
                    axis,
                    about,
                    ..
                }),
            ) if *turned == body => {
                let about = DVec3::from(*about);
                let back = DQuat::from_axis_angle(
                    DVec3::from(*axis).normalize_or_zero(),
                    -degrees.to_radians(),
                );
                (about + back * (DVec3::from(point) - about)).to_array()
            }
            _ => point,
        };
        if card.take_point(point) {
            self.feature_action(crate::feature_card::CardAction::Changed);
        }
    }

    pub(crate) fn toggle_ruler(&mut self) {
        self.ruler = !self.ruler;
        self.workspace.parts.clear();
        self.workspace.selection.clear();
    }

    /// Lists what lies under the pointer; one thing alone is picked at once.
    pub(crate) fn list_under(&mut self, at: egui::Pos2, hits: Vec<(StepId, Part)>) {
        match hits.as_slice() {
            [] => self.under = None,
            [only] => {
                let only = *only;
                self.pick(Some(only), false);
            }
            _ => self.under = Some((at, hits)),
        }
    }

    pub(crate) fn hint_overlay(
        &mut self,
        ctx: &egui::Context,
        view_rect: egui::Rect,
        palette: &Palette,
    ) {
        // The ruler aims at a point.
        if self.ruler
            && ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| view_rect.contains(p))
        {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if let Some(key) = self.hint_key() {
            let text = self.tr.tr(key);
            let id = egui::Id::unique("step-hint");
            let up = if self.sketch.is_some() { 76.0 } else { 48.0 };
            let mut at = view_rect.center_bottom() - egui::vec2(0.0, up);
            // Over the sketch's status card, when the two would cross.
            if self.sketch.is_some()
                && let Some(card) =
                    ctx.data(|d| d.get_temp::<egui::Rect>(crate::sketch_mode::status_id()))
                && let Some(size) = ctx.data(|d| d.get_temp::<egui::Vec2>(id))
            {
                at.y = above_card(at, size, card);
            }
            let shown = egui::Area::new(id)
                .pivot(egui::Align2::CENTER_BOTTOM)
                .fixed_pos(at)
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).color(palette.text_muted))
                                .extend(),
                        );
                    });
                });
            let size = shown.response.rect.size();
            if ctx.data(|d| d.get_temp::<egui::Vec2>(id)) != Some(size) {
                ctx.data_mut(|d| d.insert_temp(id, size));
                ctx.request_repaint();
            }
        }
        self.under_list(ctx);
    }

    fn under_list(&mut self, ctx: &egui::Context) {
        let Some((at, hits)) = self.under.clone() else {
            return;
        };
        let names: Vec<String> = hits
            .iter()
            .map(|&(body, part)| {
                let object = crate::objects_ui::name(&self.tr, self.workspace.document(), body);
                let kind = self.tr.tr(part_key(part));
                let number = match part {
                    Part::Body => 0,
                    Part::Face(k) | Part::Edge(k) | Part::Vertex(k) => k + 1,
                };
                format!("{object} · {kind} {number}")
            })
            .collect();
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::unique("under-list"))
            .fixed_pos(at)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (name, hit) in names.iter().zip(&hits) {
                                if ui.button(name).clicked() {
                                    chosen = Some(*hit);
                                }
                            }
                        });
                });
            });
        if let Some(hit) = chosen {
            self.under = None;
            self.pick(Some(hit), false);
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || (area.response.clicked_elsewhere() && !ctx.input(|i| i.modifiers.alt))
        {
            self.under = None;
        }
    }
}

/// The bottom of a hint of `size` wanted at the middle `at`: over `card` when
/// the two would cross.
fn above_card(at: egui::Pos2, size: egui::Vec2, card: egui::Rect) -> f32 {
    let wanted = egui::Rect::from_min_size(at - egui::vec2(size.x / 2.0, size.y), size);
    if wanted.intersects(card.expand(6.0)) {
        card.top() - 8.0
    } else {
        at.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_rises_over_the_card_it_would_cross() {
        let at = egui::pos2(400.0, 500.0);
        let size = egui::vec2(300.0, 30.0);
        let far = egui::Rect::from_min_max(egui::pos2(12.0, 440.0), egui::pos2(200.0, 520.0));
        assert_eq!(above_card(at, size, far), 500.0);
        let near = egui::Rect::from_min_max(egui::pos2(12.0, 440.0), egui::pos2(320.0, 520.0));
        assert_eq!(above_card(at, size, near), 432.0);
    }
}
