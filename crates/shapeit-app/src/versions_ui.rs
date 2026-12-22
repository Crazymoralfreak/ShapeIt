//! File → Versions (plan phase 5): named snapshots kept in the document.
//! Going back keeps the current state as a version first; deleting asks a
//! second time (п.28).

use eframe::egui::{self, RichText};

use crate::ShapeItApp;
use crate::sidebar::card;

#[derive(Default)]
pub struct VersionsUi {
    pub open: bool,
    pub name: String,
    /// The version whose deletion waits for a second click.
    confirm_delete: Option<u32>,
}

impl ShapeItApp {
    pub(crate) fn versions_window(&mut self, ctx: &egui::Context) {
        if !self.versions_ui.open {
            return;
        }
        let palette = self.palette(ctx);
        let versions = self.workspace.document().versions.clone();
        let mut open = true;
        let mut save = false;
        let mut restore = None;
        let mut delete = None;
        egui::Window::new(self.tr.tr("versions-title"))
            .open(&mut open)
            .collapsible(false)
            .default_width(400.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(self.tr.tr("versions-about"))
                        .small()
                        .color(palette.text_muted),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.versions_ui.name)
                            .hint_text(self.tr.tr("versions-name-hint"))
                            .desired_width(ui.available_width() - 140.0),
                    );
                    let name = self.tr.tr("versions-name-hint");
                    field.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name)
                    });
                    let button = egui::Button::new(
                        RichText::new(self.tr.tr("versions-save")).color(palette.on_accent),
                    )
                    .fill(palette.accent)
                    .corner_radius(6.0);
                    if ui.add(button).clicked()
                        || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        save = true;
                    }
                });
                ui.add_space(6.0);
                if versions.is_empty() {
                    card(&palette).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(self.tr.tr("versions-empty")).color(palette.text_muted),
                        );
                    });
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for v in versions.iter().rev() {
                            card(&palette).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&v.name).strong());
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let asking =
                                                self.versions_ui.confirm_delete == Some(v.id);
                                            let text = if asking {
                                                self.tr.tr("versions-delete-sure")
                                            } else {
                                                self.tr.tr("versions-delete")
                                            };
                                            if ui.button(text).clicked() {
                                                delete = Some(v.id);
                                            }
                                            if ui.button(self.tr.tr("versions-restore")).clicked() {
                                                restore = Some(v.id);
                                            }
                                        },
                                    );
                                });
                                let steps = self
                                    .workspace
                                    .document()
                                    .version_document(v.id)
                                    .map_or(0, |d| d.steps.len());
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {}",
                                        crate::recovery::ago(&self.tr, v.created),
                                        self.tr.tr_count("versions-steps", "n", steps as f64)
                                    ))
                                    .small()
                                    .color(palette.text_muted),
                                );
                            });
                            ui.add_space(4.0);
                        }
                    });
            });
        self.versions_ui.open = open;
        if save && !self.refuse_read_only() {
            let name = std::mem::take(&mut self.versions_ui.name);
            let label = self.tr.tr("versions-save");
            self.workspace.change(&label, |d| d.save_version(&name));
        }
        if let Some(id) = restore
            && !self.refuse_read_only()
        {
            let before = self.tr.tr("versions-before-restore");
            let label = self.tr.tr("versions-restore");
            let result = self
                .workspace
                .change(&label, |d| d.restore_version(id, &before));
            if let Err(e) = result {
                self.notices.push(e.to_string());
            }
            self.workspace.select(None, false);
        }
        if let Some(id) = delete {
            if self.versions_ui.confirm_delete == Some(id) {
                if !self.refuse_read_only() {
                    let label = self.tr.tr("versions-delete");
                    let _ = self.workspace.change(&label, |d| d.delete_version(id));
                }
                self.versions_ui.confirm_delete = None;
            } else {
                self.versions_ui.confirm_delete = Some(id);
            }
        }
    }
}
