//! Design variants on the history strip (Д-36): a segmented row of the
//! variants, a button for a new one, and a menu on each to rename, make
//! main, compare with the one in use, or delete (asked twice, п.28).

use eframe::egui::{self, RichText};
use shapeit_document::StepId;
use shapeit_document::proposal::{Author, Change};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

#[derive(Default)]
pub struct VariantsUi {
    /// The variant being renamed, and the name typed so far.
    rename: Option<(u32, String)>,
    /// The variant whose deletion waits for a second click.
    confirm_delete: Option<u32>,
}

enum Action {
    Create(Option<StepId>),
    Switch(u32),
    Rename(u32, String),
    Main(u32),
    Compare(u32),
    Delete(u32),
    Copy(u32),
}

impl ShapeItApp {
    fn russian(&self) -> bool {
        self.tr.language() == shapeit_i18n::Language::Russian
    }

    /// The variants row at the left of the history strip.
    pub(crate) fn variants_strip(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let document = self.workspace.document();
        let variants: Vec<(u32, String)> = document
            .variants
            .iter()
            .map(|v| (v.id, v.name.clone()))
            .collect();
        let active = document.variant;
        let main = variants.first().map(|v| v.0);
        let mut action = None;
        if !variants.is_empty() {
            egui::Frame::new()
                .fill(palette.surface_sunken)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(2))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        for (id, name) in &variants {
                            let on = *id == active;
                            let mut text = RichText::new(name.as_str()).small();
                            text = if on {
                                text.strong().color(palette.on_accent)
                            } else {
                                text.color(palette.text)
                            };
                            let mut button = egui::Button::new(text)
                                .corner_radius(6.0)
                                .min_size(egui::vec2(26.0, 22.0));
                            button = if on {
                                button.fill(palette.accent)
                            } else {
                                button.frame(false)
                            };
                            let mut tip = self.tr.tr_args("variant-tip", &[("name", name)]);
                            if Some(*id) == main {
                                tip.push_str(" · ");
                                tip.push_str(&self.tr.tr("variant-main"));
                            }
                            let response = ui.add(button).on_hover_text(tip);
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::Tab, true, on, name)
                            });
                            if response.clicked() && !on {
                                action = Some(Action::Switch(*id));
                            }
                            response.context_menu(|ui| {
                                self.variant_menu(
                                    ui,
                                    *id,
                                    name,
                                    on,
                                    Some(*id) == main,
                                    &mut action,
                                );
                            });
                        }
                    });
                });
        }
        let new = ui
            .add(
                egui::Button::new(RichText::new(self.tr.tr("variant-new-short")).small())
                    .corner_radius(6.0),
            )
            .on_hover_text(self.tr.tr("variant-new-tip"));
        if new.clicked() {
            action = Some(Action::Create(None));
        }
        if let Some(action) = action {
            self.variant_action(action);
        }
    }

    fn variant_menu(
        &mut self,
        ui: &mut egui::Ui,
        id: u32,
        name: &str,
        on: bool,
        main: bool,
        action: &mut Option<Action>,
    ) {
        let renaming = self.variants_ui.rename.as_ref().is_some_and(|r| r.0 == id);
        if renaming {
            let mut done = false;
            if let Some((_, text)) = &mut self.variants_ui.rename {
                let mut shown = egui::TextEdit::singleline(text)
                    .desired_width(140.0)
                    .show(ui);
                let field = shown.response.response.clone();
                // What is typed takes the old name's place.
                if field.gained_focus() {
                    let all = egui::text::CCursorRange::select_all(&shown.galley);
                    shown.state.cursor.set_char_range(Some(all));
                    shown.state.store(ui.ctx(), field.id);
                }
                let label = self.tr.tr("variant-rename");
                field
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &label));
                field.request_focus();
                done = field.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
            if done || ui.button(self.tr.tr("variant-rename-done")).clicked() {
                if let Some((id, text)) = self.variants_ui.rename.take() {
                    *action = Some(Action::Rename(id, text));
                }
                ui.close();
            }
            return;
        }
        if ui.button(self.tr.tr("variant-rename")).clicked() {
            self.variants_ui.rename = Some((id, name.to_owned()));
        }
        if !main && ui.button(self.tr.tr("variant-make-main")).clicked() {
            *action = Some(Action::Main(id));
            ui.close();
        }
        if !on && ui.button(self.tr.tr("variant-compare")).clicked() {
            *action = Some(Action::Compare(id));
            ui.close();
        }
        if ui.button(self.tr.tr("variant-copy")).clicked() {
            *action = Some(Action::Copy(id));
            ui.close();
        }
        {
            ui.separator();
            let asking = self.variants_ui.confirm_delete == Some(id);
            let text = if asking {
                self.tr.tr("variant-delete-sure")
            } else {
                self.tr.tr("variant-delete")
            };
            if ui.button(text).clicked() {
                if asking {
                    *action = Some(Action::Delete(id));
                    ui.close();
                } else {
                    self.variants_ui.confirm_delete = Some(id);
                }
            }
        }
    }

    /// The variants as a list under the objects, each with its menu in sight.
    pub(crate) fn variants_list(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let document = self.workspace.document();
        let variants: Vec<(u32, String)> = document
            .variants
            .iter()
            .map(|v| (v.id, v.name.clone()))
            .collect();
        if variants.is_empty() {
            return;
        }
        let active = document.variant;
        let main = variants.first().map(|v| v.0);
        let mut action = None;
        ui.add_space(8.0);
        ui.separator();
        ui.label(
            RichText::new(self.tr.tr("variants-heading"))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        for (id, name) in &variants {
            let on = *id == active;
            ui.horizontal(|ui| {
                let spoken = self.tr.tr_args("variant-row", &[("name", name)]);
                let row = ui.selectable_label(on, name.as_str());
                row.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, spoken.clone())
                });
                if row.clicked() && !on {
                    action = Some(Action::Switch(*id));
                }
                if Some(*id) == main {
                    ui.label(
                        RichText::new(self.tr.tr("variant-main"))
                            .small()
                            .color(palette.text_muted),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let more = self.tr.tr_args("variant-actions", &[("name", name)]);
                    let button = ui.button("…").on_hover_text(&more);
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, more.clone())
                    });
                    egui::Popup::menu(&button)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            self.variant_menu(ui, *id, name, on, Some(*id) == main, &mut action);
                        });
                });
            });
        }
        if let Some(action) = action {
            self.variant_action(action);
        }
    }

    /// Makes a variant from `from` (the end when `None`); the timeline's
    /// step menu calls it too.
    pub(crate) fn create_variant(&mut self, from: Option<StepId>) {
        self.variant_action(Action::Create(from));
    }

    /// Copies a step of the variant in use to variant `to`.
    pub(crate) fn copy_step_to_variant(&mut self, step: StepId, to: u32) {
        if self.refuse_read_only() {
            return;
        }
        let label = self.tr.tr("variant-copy-step");
        if let Err(e) = self
            .workspace
            .change(&label, |d| d.copy_step_to_variant(step, to))
        {
            self.notices.push(e.to_string());
        }
    }

    fn variant_action(&mut self, action: Action) {
        if !matches!(action, Action::Compare(_)) && self.refuse_read_only() {
            return;
        }
        let russian = self.russian();
        let result = match action {
            Action::Create(from) => {
                let label = self.tr.tr("variant-new");
                self.workspace
                    .change(&label, |d| d.create_variant(from, "", russian).map(|_| ()))
            }
            Action::Switch(id) => {
                let label = self.tr.tr("variant-switch");
                self.workspace.change(&label, |d| d.switch_variant(id))
            }
            Action::Rename(id, name) => {
                let label = self.tr.tr("variant-rename");
                self.workspace
                    .change(&label, |d| d.rename_variant(id, &name))
            }
            Action::Main(id) => {
                let label = self.tr.tr("variant-make-main");
                self.workspace.change(&label, |d| d.make_main_variant(id))
            }
            Action::Delete(id) => {
                self.variants_ui.confirm_delete = None;
                let label = self.tr.tr("variant-delete");
                self.workspace.change(&label, |d| {
                    // The one in use gives way to another first.
                    if d.variant == id
                        && let Some(other) = d.variants.iter().map(|v| v.id).find(|v| *v != id)
                    {
                        d.switch_variant(other)?;
                    }
                    d.delete_variant(id)
                })
            }
            Action::Copy(id) => {
                let label = self.tr.tr("variant-copy");
                self.workspace.change(&label, |d| {
                    d.switch_variant(id)?;
                    d.create_variant(None, "", russian).map(|_| ())
                })
            }
            Action::Compare(id) => {
                self.compare_variant(id);
                Ok(())
            }
        };
        self.workspace.select(None, false);
        if let Err(e) = result {
            self.notices.push(e.to_string());
        }
    }

    /// Shows variant `id` over the one in use the way a proposal is shown:
    /// added, changed and removed marked in words, hatching and colour.
    /// Accepting it switches to it.
    pub(crate) fn compare_variant(&mut self, id: u32) {
        let document = self.workspace.document().clone();
        let Ok(other) = document.variant_document(id) else {
            return;
        };
        let name = other
            .active_variant()
            .map(|v| v.name.clone())
            .unwrap_or_default();
        self.workspace.reject_proposal();
        let proposal = self.workspace.propose(Author::Variant(name));
        proposal.document = other;
        proposal.changes.push(Change {
            command: "variant.switch".into(),
            arguments: serde_json::json!({ "id": id }),
            step: StepId(0),
            details: serde_json::Value::Null,
        });
        self.workspace.rebuild_proposal();
    }
}
