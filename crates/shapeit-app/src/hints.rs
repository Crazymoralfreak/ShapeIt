//! What to do next: a line at the bottom of the view while a tool waits for
//! a click, the list of everything under the pointer, and measuring.

use eframe::egui;
use shapeit_document::StepId;
use shapeit_document::commands::Part;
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
        } else if self.viewport.placing.is_some() {
            Some("hint-place")
        } else if self.viewport.path.is_some() {
            Some("hint-space-line")
        } else if self.viewport.fitting {
            Some("hint-fit")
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
            egui::Area::new(egui::Id::unique("step-hint"))
                .pivot(egui::Align2::CENTER_BOTTOM)
                .fixed_pos({
                    // Above the sketch's status card, which sits lower left.
                    let up = if self.sketch.is_some() { 76.0 } else { 48.0 };
                    view_rect.center_bottom() - egui::vec2(0.0, up)
                })
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).color(palette.text_muted))
                                .extend(),
                        );
                    });
                });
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
