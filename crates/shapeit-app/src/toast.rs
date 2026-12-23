//! A short note after something is taken away, with the way to take it back.

use std::time::Duration;

use eframe::egui;

use crate::ShapeItApp;

/// How long the note stays.
const SECONDS: f64 = 8.0;

pub struct Toast {
    text: String,
    /// When it goes; set when first shown.
    until: Option<f64>,
}

impl ShapeItApp {
    pub(crate) fn offer_undo(&mut self, key: &str) {
        self.toast = Some(Toast {
            text: self.tr.tr(key),
            until: None,
        });
    }

    pub(crate) fn toast_overlay(&mut self, ctx: &egui::Context, view_rect: egui::Rect) {
        let Some(toast) = &mut self.toast else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let until = *toast.until.get_or_insert(now + SECONDS);
        if now >= until {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_secs_f64(until - now));
        let text = toast.text.clone();
        let mut undo = false;
        let mut close = false;
        egui::Area::new(egui::Id::unique("toast"))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(view_rect.left_bottom() + egui::vec2(12.0, -52.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(text).extend());
                        undo = ui.button(self.tr.tr("toast-undo")).clicked();
                        close = ui
                            .small_button("×")
                            .on_hover_text(self.tr.tr("toast-close"))
                            .clicked();
                    });
                });
            });
        if undo {
            self.workspace.undo();
        }
        if undo || close {
            self.toast = None;
        }
    }
}
