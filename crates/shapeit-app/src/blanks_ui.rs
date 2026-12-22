//! Plan Д-4: the user's blanks. «Save as blank» turns the document into a
//! blank, its ticked variables into parameters with a range; the library
//! window shows the blanks under «My blanks» with a picture drawn from the
//! blank itself; a blank goes in as one step whose card changes its
//! parameters in place.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use serde_json::json;
use shapeit_document::StepId;
use shapeit_document::blanks::{self, BlankInfo, BlankParam, Found, ParamKind};
use shapeit_i18n::Localizer;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// The blanks part of the library, the save dialog and the open card.
#[derive(Default)]
pub struct BlanksUi {
    /// «My blanks» is the group shown in the library.
    pub mine: bool,
    /// The blanks in the folder, read when the group is first shown and
    /// again after a save, an import or a delete.
    list: Option<Vec<Entry>>,
    pub save: Option<SaveDialog>,
    pub card: Option<BlankCard>,
    /// A blank to delete once the user says so.
    delete: Option<Found>,
}

struct Entry {
    found: Found,
    preview: Preview,
}

/// The blank seen from the front, right and top: triangles in a unit
/// square, far ones first, each with its shade.
#[derive(Default)]
struct Preview {
    triangles: Vec<([Pos2; 3], f32)>,
}

/// The dialog that saves the document as a blank.
pub struct SaveDialog {
    pub name: String,
    pub description: String,
    pub rows: Vec<SaveRow>,
    pub error: Option<String>,
}

/// A variable of the document in the save dialog.
pub struct SaveRow {
    pub variable: String,
    pub value: f64,
    pub on: bool,
    pub kind: ParamKind,
    pub min: String,
    pub max: String,
}

/// The card of a blank step.
pub struct BlankCard {
    pub step: StepId,
    pub fields: Vec<(BlankParam, String)>,
    pub error: Option<String>,
}

fn kind_key(kind: ParamKind) -> &'static str {
    match kind {
        ParamKind::Length => "blank-kind-length",
        ParamKind::Angle => "blank-kind-angle",
        ParamKind::Number => "blank-kind-number",
    }
}

fn number_text(value: f64) -> String {
    let rounded = (value * 1e6).round() / 1e6;
    format!("{rounded}")
}

/// A number typed by the user, with a comma or a point.
fn typed(text: &str) -> Option<f64> {
    shapeit_numbers::evaluate_plain(text.trim()).ok()
}

impl ShapeItApp {
    /// Opens «Save as blank» for the document.
    pub(crate) fn open_save_blank(&mut self) {
        if blanks::folder().is_none() {
            self.notices.push(self.tr.tr("blank-no-folder"));
            return;
        }
        let document = self.workspace.document();
        if document.steps.is_empty() {
            self.notices.push(self.tr.tr("blank-nothing"));
            return;
        }
        let (known, _) = shapeit_document::variables::values(document);
        let rows = document
            .variables
            .iter()
            .filter_map(|v| {
                let value = *known.get(&v.name)?;
                Some(SaveRow {
                    variable: v.name.clone(),
                    value,
                    // A plain number is meant to be set; an expression
                    // follows the others.
                    on: typed(&v.expression).is_some(),
                    kind: ParamKind::Length,
                    min: String::new(),
                    max: String::new(),
                })
            })
            .collect();
        let name = match &self.workspace.path {
            Some(path) => path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => self.tr.tr("blank-default-name"),
        };
        self.blanks.save = Some(SaveDialog {
            name,
            description: String::new(),
            rows,
            error: None,
        });
    }

    /// What the dialog would save, or why it cannot.
    fn blank_info(&self, dialog: &SaveDialog) -> Result<BlankInfo, String> {
        let units = self.workspace.document().units;
        let mut params = Vec::new();
        for row in dialog.rows.iter().filter(|r| r.on) {
            let bound = |text: &str| -> Result<Option<f64>, String> {
                if text.trim().is_empty() {
                    return Ok(None);
                }
                let n = typed(text).ok_or_else(|| {
                    self.tr
                        .tr_args("blank-bad-number", &[("name", &row.variable)])
                })?;
                Ok(Some(match row.kind {
                    ParamKind::Length => n * units.millimetres(),
                    _ => n,
                }))
            };
            params.push(BlankParam {
                variable: row.variable.clone(),
                kind: row.kind,
                min: bound(&row.min)?,
                max: bound(&row.max)?,
            });
        }
        Ok(BlankInfo {
            name: dialog.name.trim().to_owned(),
            description: dialog.description.trim().to_owned(),
            params,
        })
    }

    pub(crate) fn save_blank(&mut self) {
        let Some(dialog) = &self.blanks.save else {
            return;
        };
        let Some(folder) = blanks::folder() else {
            return;
        };
        let info = match self.blank_info(dialog) {
            Ok(info) => info,
            Err(e) => {
                if let Some(d) = &mut self.blanks.save {
                    d.error = Some(e);
                }
                return;
            }
        };
        let name = info.name.clone();
        match blanks::save_in(&folder, self.workspace.document(), info) {
            Ok(_) => {
                self.blanks.save = None;
                self.blanks.list = None;
                self.notices
                    .push(self.tr.tr_args("blank-saved", &[("name", &name)]));
            }
            Err(e) => {
                if let Some(d) = &mut self.blanks.save {
                    d.error = Some(e);
                }
            }
        }
    }

    /// The «Save as blank» dialog.
    pub(crate) fn save_blank_dialog(&mut self, ctx: &egui::Context) {
        if self.blanks.save.is_none() {
            return;
        }
        let palette = self.palette(ctx);
        let units = self.workspace.document().units;
        let unit = crate::units::unit_name(&self.tr, units);
        let tr = &self.tr;
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        let Some(dialog) = &mut self.blanks.save else {
            return;
        };
        egui::Window::new(tr.tr("blank-save-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.set_width(440.0);
                egui::Grid::new("blank-save-head")
                    .num_columns(2)
                    .spacing(vec2(10.0, 8.0))
                    .show(ui, |ui| {
                        let label =
                            ui.label(RichText::new(tr.tr("blank-name")).color(palette.text_muted));
                        ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(300.0))
                            .labelled_by(label.id);
                        ui.end_row();
                        let label = ui.label(
                            RichText::new(tr.tr("blank-description")).color(palette.text_muted),
                        );
                        ui.add(
                            egui::TextEdit::multiline(&mut dialog.description)
                                .desired_rows(2)
                                .desired_width(300.0),
                        )
                        .labelled_by(label.id);
                        ui.end_row();
                    });
                ui.add_space(10.0);
                ui.label(
                    RichText::new(tr.tr("blank-params").to_uppercase())
                        .small()
                        .strong()
                        .color(palette.text_muted),
                );
                if dialog.rows.is_empty() {
                    egui::Frame::new()
                        .fill(palette.surface)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(tr.tr("blank-no-variables"))
                                    .color(palette.text_muted),
                            );
                        });
                } else {
                    ui.label(
                        RichText::new(tr.tr("blank-params-hint"))
                            .small()
                            .color(palette.text_muted),
                    );
                    ui.add_space(4.0);
                    egui::Grid::new("blank-save-params")
                        .num_columns(5)
                        .striped(true)
                        .spacing(vec2(8.0, 6.0))
                        .show(ui, |ui| {
                            for head in [
                                String::new(),
                                tr.tr("blank-kind"),
                                tr.tr("blank-now"),
                                tr.tr("blank-min"),
                                tr.tr("blank-max"),
                            ] {
                                ui.label(RichText::new(head).small().color(palette.text_muted));
                            }
                            ui.end_row();
                            for (i, row) in dialog.rows.iter_mut().enumerate() {
                                ui.checkbox(&mut row.on, RichText::new(&row.variable).strong());
                                let kind_name = format!("{} {}", row.variable, tr.tr("blank-kind"));
                                ui.add_enabled_ui(row.on, |ui| {
                                    egui::ComboBox::from_id_salt(("blank-kind", i))
                                        .width(78.0)
                                        .selected_text(tr.tr(kind_key(row.kind)))
                                        .show_ui(ui, |ui| {
                                            for k in [
                                                ParamKind::Length,
                                                ParamKind::Angle,
                                                ParamKind::Number,
                                            ] {
                                                ui.selectable_value(
                                                    &mut row.kind,
                                                    k,
                                                    tr.tr(kind_key(k)),
                                                );
                                            }
                                        })
                                        .response
                                        .widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::ComboBox,
                                                true,
                                                &kind_name,
                                            )
                                        });
                                });
                                let shown = match row.kind {
                                    ParamKind::Length => {
                                        format!(
                                            "{} {unit}",
                                            number_text(row.value / units.millimetres())
                                        )
                                    }
                                    ParamKind::Angle => format!("{}°", number_text(row.value)),
                                    ParamKind::Number => number_text(row.value),
                                };
                                ui.label(RichText::new(shown).color(palette.text_muted));
                                for (text, key) in
                                    [(&mut row.min, "blank-min"), (&mut row.max, "blank-max")]
                                {
                                    let field = ui.add_enabled(
                                        row.on,
                                        egui::TextEdit::singleline(text).desired_width(56.0),
                                    );
                                    let name = format!("{} {}", row.variable, tr.tr(key));
                                    field.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::TextInput,
                                            row.on,
                                            &name,
                                        )
                                    });
                                }
                                ui.end_row();
                            }
                        });
                }
                if let Some(error) = &dialog.error {
                    ui.add_space(6.0);
                    ui.colored_label(palette.danger, error);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let button = egui::Button::new(
                        RichText::new(tr.tr("blank-save")).color(palette.on_accent),
                    )
                    .fill(palette.accent)
                    .corner_radius(6.0);
                    if ui.add(button).clicked() {
                        save = true;
                    }
                    if ui.button(tr.tr("blank-cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if save {
            self.save_blank();
        }
        if cancel || !open {
            self.blanks.save = None;
        }
    }

    fn blank_entries(&mut self) {
        self.blanks.list.get_or_insert_with(|| {
            blanks::list()
                .into_iter()
                .map(|found| Entry {
                    preview: preview(&found.document),
                    found,
                })
                .collect()
        });
    }

    /// The tiles of «My blanks» in the library window.
    pub(crate) fn blank_tiles(&mut self, ui: &mut egui::Ui, palette: &Palette, query: &str) {
        self.blank_entries();
        let tr = &self.tr;
        let entries = self.blanks.list.as_deref().unwrap_or_default();
        let mut insert = None;
        let mut export = None;
        let mut delete = None;
        let mut import = false;
        ui.horizontal(|ui| {
            if ui
                .button(format!("⤓ {}", tr.tr("blank-import")))
                .on_hover_text(tr.tr("blank-import-hint"))
                .clicked()
            {
                import = true;
            }
        });
        ui.add_space(6.0);
        if entries.is_empty() {
            egui::Frame::new()
                .fill(palette.surface)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(tr.tr("blank-empty-title")).strong());
                    ui.label(RichText::new(tr.tr("blank-empty")).color(palette.text_muted));
                });
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for entry in entries.iter().filter(|e| {
                query.is_empty()
                    || e.found.info.name.to_lowercase().contains(query)
                    || e.found.info.description.to_lowercase().contains(query)
            }) {
                let response = blank_tile(ui, palette, tr, entry);
                if response.clicked() {
                    insert = Some(entry.found.info.name.clone());
                }
                response.context_menu(|ui| {
                    if ui.button(tr.tr("blank-export")).clicked() {
                        export = Some(entry.found.clone());
                        ui.close();
                    }
                    if ui.button(tr.tr("blank-delete")).clicked() {
                        delete = Some(entry.found.clone());
                        ui.close();
                    }
                });
            }
        });
        if let Some(found) = delete {
            self.blanks.delete = Some(found);
        }
        if let Some(name) = insert {
            self.insert_blank(&name);
        }
        if let Some(found) = export {
            self.export_blank(&found);
        }
        if import {
            self.import_blank();
        }
    }

    /// Puts blank `name` at the origin as one step and opens its card.
    pub(crate) fn insert_blank(&mut self, name: &str) {
        if self.refuse_read_only() {
            return;
        }
        let args = json!({ "name": name });
        let command = match shapeit_document::commands::command(
            self.workspace.document(),
            "model.blank",
            &args,
        ) {
            Ok(c) => c,
            Err(e) => {
                self.notices.push(e.message);
                return;
            }
        };
        let label = self.tr.tr("cmd-blank");
        let title = name.to_owned();
        let step = self.workspace.change(&label, |d| {
            let step = shapeit_document::commands::apply(d, command);
            d.look_mut(step).name = title;
            step
        });
        self.workspace.select(Some(step), false);
        self.parts.open = false;
        self.edit_blank(step);
    }

    pub(crate) fn edit_blank(&mut self, step: StepId) {
        let Some(operation) = self.workspace.document().step(step).map(|s| &s.operation) else {
            return;
        };
        let units = self.workspace.document().units;
        let fields = blanks::params_of(operation)
            .into_iter()
            .map(|(p, v)| {
                let shown = match p.kind {
                    ParamKind::Length => v / units.millimetres(),
                    _ => v,
                };
                (p, number_text(shown))
            })
            .collect();
        self.blanks.card = Some(BlankCard {
            step,
            fields,
            error: None,
        });
    }

    /// Puts the card's values into its step.
    pub(crate) fn blank_changed(&mut self) {
        let units = self.workspace.document().units;
        let Some(card) = &mut self.blanks.card else {
            return;
        };
        let Some(operation) = self
            .workspace
            .document()
            .step(card.step)
            .map(|s| s.operation.clone())
        else {
            self.blanks.card = None;
            return;
        };
        let mut params = BTreeMap::new();
        for (p, text) in &card.fields {
            let Some(n) = typed(text) else {
                card.error = Some(
                    self.tr
                        .tr_args("blank-bad-number", &[("name", &p.variable)]),
                );
                return;
            };
            let value = match p.kind {
                ParamKind::Length => n * units.millimetres(),
                _ => n,
            };
            params.insert(p.variable.clone(), value);
        }
        match blanks::with_params(&operation, params) {
            Err(e) => card.error = Some(e),
            Ok(next) => {
                card.error = None;
                let step = card.step;
                // A typed value replaces an expression the chat may have
                // given: the step no longer follows variables.
                self.workspace.amend(|d| d.replace_from(step, next, None));
            }
        }
    }

    /// The card of the blank being edited, at the top right of the view.
    pub(crate) fn blank_card(&mut self, ctx: &egui::Context, viewport: Rect) {
        let Some(card) = &self.blanks.card else {
            return;
        };
        let Some(shapeit_document::Operation::Blank { name, source, .. }) = self
            .workspace
            .document()
            .step(card.step)
            .map(|s| s.operation.clone())
        else {
            self.blanks.card = None;
            return;
        };
        let description = source
            .blank
            .as_ref()
            .map(|i| i.description.clone())
            .unwrap_or_default();
        let palette = self.palette(ctx);
        let units = self.workspace.document().units;
        let unit = crate::units::unit_name(&self.tr, units);
        let tr = &self.tr;
        let mut changed = false;
        let mut done = false;
        let Some(card) = &mut self.blanks.card else {
            return;
        };
        let width = 312.0;
        egui::Area::new(egui::Id::unique("blank-card"))
            .fixed_pos(pos2(viewport.right() - width - 12.0, viewport.top() + 8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.label(RichText::new(&name).strong().size(15.0));
                        ui.label(
                            RichText::new(tr.tr("blank-of-user"))
                                .small()
                                .color(palette.text_muted),
                        );
                        if !description.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(&description).color(palette.text_muted));
                        }
                        ui.add_space(8.0);
                        if card.fields.is_empty() {
                            ui.label(
                                RichText::new(tr.tr("blank-no-params")).color(palette.text_muted),
                            );
                        }
                        egui::Grid::new("blank-fields")
                            .num_columns(2)
                            .spacing(vec2(8.0, 6.0))
                            .show(ui, |ui| {
                                for (p, text) in &mut card.fields {
                                    let label = ui.label(
                                        RichText::new(&p.variable).color(palette.text_muted),
                                    );
                                    let suffix = match p.kind {
                                        ParamKind::Length => unit.clone(),
                                        ParamKind::Angle => "°".to_owned(),
                                        ParamKind::Number => String::new(),
                                    };
                                    let shown = |v: f64| match p.kind {
                                        ParamKind::Length => number_text(v / units.millimetres()),
                                        _ => number_text(v),
                                    };
                                    let range = match (p.min, p.max) {
                                        (Some(a), Some(b)) => {
                                            format!("{} … {}", shown(a), shown(b))
                                        }
                                        (Some(a), None) => format!("≥ {}", shown(a)),
                                        (None, Some(b)) => format!("≤ {}", shown(b)),
                                        (None, None) => String::new(),
                                    };
                                    ui.horizontal(|ui| {
                                        let before = text.clone();
                                        ui.add(
                                            egui::TextEdit::singleline(text)
                                                .desired_width(90.0)
                                                .hint_text(range.clone()),
                                        )
                                        .labelled_by(label.id)
                                        .on_hover_text(range);
                                        ui.label(RichText::new(suffix).color(palette.text_muted));
                                        changed |= *text != before;
                                    });
                                    ui.end_row();
                                }
                            });
                        if let Some(error) = &card.error {
                            ui.colored_label(palette.danger, error);
                        }
                        ui.add_space(8.0);
                        let button = egui::Button::new(
                            RichText::new(tr.tr("parts-done")).color(palette.on_accent),
                        )
                        .fill(palette.accent)
                        .corner_radius(6.0);
                        if ui.add(button).clicked() {
                            done = true;
                        }
                    });
            });
        if changed {
            self.blank_changed();
        }
        if done {
            self.blanks.card = None;
        }
    }

    /// Asks before deleting a blank file.
    pub(crate) fn blank_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(found) = &self.blanks.delete else {
            return;
        };
        let palette = self.palette(ctx);
        let text = self
            .tr
            .tr_args("blank-delete-confirm", &[("name", &found.info.name)]);
        let mut answer = None;
        egui::Window::new(self.tr.tr("blank-delete"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(360.0);
                ui.label(text);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let button = egui::Button::new(
                        RichText::new(self.tr.tr("blank-delete")).color(palette.on_accent),
                    )
                    .fill(palette.danger)
                    .corner_radius(6.0);
                    if ui.add(button).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(self.tr.tr("blank-cancel")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => {
                if let Some(found) = self.blanks.delete.take() {
                    if let Err(e) = std::fs::remove_file(&found.path) {
                        self.notices.push(e.to_string());
                    }
                    self.blanks.list = None;
                }
            }
            Some(false) => self.blanks.delete = None,
            None => {}
        }
    }

    fn export_blank(&mut self, found: &Found) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ShapeIt", &["shapeit"])
            .set_file_name(blanks::file_name(&found.info.name))
            .save_file()
        else {
            return;
        };
        if let Err(e) = std::fs::copy(&found.path, &path) {
            self.notices.push(e.to_string());
        }
    }

    fn import_blank(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ShapeIt", &["shapeit"])
            .pick_file()
        else {
            return;
        };
        self.import_blank_from(&path);
    }

    /// Copies blank file `path` into the folder of blanks.
    pub(crate) fn import_blank_from(&mut self, path: &std::path::Path) {
        let Some(folder) = blanks::folder() else {
            self.notices.push(self.tr.tr("blank-no-folder"));
            return;
        };
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let info = shapeit_document::file::load(path)
            .ok()
            .and_then(|d| d.blank);
        let Some(info) = info else {
            self.notices
                .push(self.tr.tr_args("blank-not-blank", &[("file", &file)]));
            return;
        };
        let target: PathBuf = folder.join(blanks::file_name(&info.name));
        let copied = std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(path, &target));
        match copied {
            Ok(_) => {
                self.blanks.list = None;
                self.notices
                    .push(self.tr.tr_args("blank-saved", &[("name", &info.name)]));
            }
            Err(e) => self.notices.push(e.to_string()),
        }
    }
}

/// A tile of «My blanks»: the blank's picture, name and parameters.
fn blank_tile(
    ui: &mut egui::Ui,
    palette: &Palette,
    tr: &Localizer,
    entry: &Entry,
) -> egui::Response {
    let size = vec2(140.0, 136.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = entry.found.info.name.clone();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let hovered = response.hovered() || response.has_focus();
    let painter = ui.painter_at(rect);
    painter.rect(
        rect.shrink(0.5),
        10.0,
        if hovered {
            palette.surface_raised
        } else {
            palette.surface
        },
        Stroke::new(
            if hovered { 1.5 } else { 1.0 },
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    let picture =
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 38.0), vec2(96.0, 60.0));
    paint_preview(&painter, picture, &entry.preview, palette);
    let text_rect = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top() + 74.0),
        pos2(rect.right() - 8.0, rect.bottom() - 6.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
    child.vertical_centered(|ui| {
        ui.add(
            egui::Label::new(RichText::new(&name).strong().size(12.5).color(palette.text))
                .truncate(),
        );
        let params: Vec<&str> = entry
            .found
            .info
            .params
            .iter()
            .map(|p| p.variable.as_str())
            .collect();
        let line = if params.is_empty() {
            tr.tr("blank-no-params")
        } else {
            params.join(" · ")
        };
        ui.add(
            egui::Label::new(RichText::new(line).size(10.5).color(palette.text_muted)).truncate(),
        );
    });
    let about = if entry.found.info.description.is_empty() {
        tr.tr("blank-tile-hint")
    } else {
        format!(
            "{}\n{}",
            entry.found.info.description,
            tr.tr("blank-tile-hint")
        )
    };
    response.on_hover_text(about)
}

/// The picture of a blank: its shown bodies, isometric, shaded.
fn preview(document: &shapeit_document::Document) -> Preview {
    let mut model = shapeit_document::Model::new();
    model.rebuild_all(document);
    let sq = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let unit = |v: [f64; 3]| {
        let l = sq(v).max(1e-12);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // Seen from the front right, above: the eye along +x −y +z.
    let eye = unit([1.0, -1.0, 1.0]);
    let right = unit([1.0, 1.0, 0.0]);
    let up = unit([-1.0, 1.0, 2.0]);
    let light = unit([0.6, -1.0, 1.6]);
    let mut triangles = Vec::new();
    for (id, body) in &model.bodies() {
        if document.looks.get(id).is_some_and(|l| l.hidden) {
            continue;
        }
        let (lo, hi) = body.bounding_box();
        let size = sq([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
        let mesh = body.mesh((size / 300.0).max(0.01));
        let point = |i: u32| {
            let p = mesh.positions[i as usize];
            [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
        };
        for t in mesh.indices.as_chunks::<3>().0 {
            let (a, b, c) = (point(t[0]), point(t[1]), point(t[2]));
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = unit([
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]);
            if dot(n, eye) <= 0.0 {
                continue;
            }
            let depth = dot(a, eye) + dot(b, eye) + dot(c, eye);
            let shade = 0.3 + 0.7 * dot(n, light).max(0.0);
            #[allow(clippy::cast_possible_truncation)]
            let flat = |p: [f64; 3]| pos2(dot(p, right) as f32, -dot(p, up) as f32);
            triangles.push((depth, [flat(a), flat(b), flat(c)], shade as f32));
        }
    }
    triangles.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Into a unit square, keeping the proportions.
    let mut bounds = Rect::NOTHING;
    for (_, t, _) in &triangles {
        for p in t {
            bounds.extend_with(*p);
        }
    }
    let scale = bounds.width().max(bounds.height()).max(1e-6);
    let offset = vec2(
        (scale - bounds.width()) / 2.0,
        (scale - bounds.height()) / 2.0,
    );
    Preview {
        triangles: triangles
            .into_iter()
            .map(|(_, t, shade)| {
                (
                    t.map(|p| pos2(0.0, 0.0) + ((p - bounds.min) + offset) / scale),
                    shade,
                )
            })
            .collect(),
    }
}

fn paint_preview(painter: &egui::Painter, rect: Rect, preview: &Preview, palette: &Palette) {
    if preview.triangles.is_empty() {
        return;
    }
    let side = rect.width().min(rect.height());
    let square = Rect::from_center_size(rect.center(), vec2(side, side));
    let mut mesh = egui::Mesh::default();
    for (t, shade) in &preview.triangles {
        let color = palette.surface.lerp_to_gamma(palette.text, *shade * 0.85);
        let base = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
        for p in t {
            mesh.colored_vertex(square.min + p.to_vec2() * side, color);
        }
        mesh.add_triangle(base, base + 1, base + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}
