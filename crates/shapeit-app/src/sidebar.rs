//! The left sidebar (plan phase 5): a segmented switch between the bodies,
//! the variables and the requirements of the document, and the variables
//! tab itself.

use eframe::egui::{self, RichText};
use shapeit_document::variables::{Variable, VariableError};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// Which tab of the sidebar is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideTab {
    #[default]
    Bodies,
    Variables,
    Requirements,
}

impl SideTab {
    pub const ALL: [SideTab; 3] = [SideTab::Bodies, SideTab::Variables, SideTab::Requirements];

    fn label_key(self) -> &'static str {
        match self {
            SideTab::Bodies => "side-bodies",
            SideTab::Variables => "side-variables",
            SideTab::Requirements => "side-requirements",
        }
    }
}

/// Text being typed into one variable's card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub expression: String,
    pub comment: String,
}

/// The variables tab's typing state.
#[derive(Default)]
pub struct VariablesUi {
    /// The variables the rows were made from; new rows when they change.
    from: Vec<Variable>,
    pub rows: Vec<Row>,
    /// Why the last change of a row was refused, by row.
    pub refused: Option<(usize, String)>,
    /// A new variable's row, not in the document yet.
    pub adding: Option<Row>,
}

/// A segmented control: one row of equal buttons, the chosen one filled.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut T,
    choices: &[(T, String)],
) -> bool {
    let mut changed = false;
    let width = ui.available_width();
    let height = 26.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 7.0, palette.surface_sunken);
    let n = choices.len().max(1) as f32;
    let each = (rect.width() - 4.0) / n;
    for (i, (choice, label)) in choices.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            rect.min + egui::vec2(2.0 + each * i as f32, 2.0),
            egui::vec2(each, height - 4.0),
        );
        let id = ui.scope_id().with(("segment", i));
        let response = ui.interact(cell, id, egui::Sense::click());
        let on = *value == *choice;
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label.clone()));
        if on {
            ui.painter().rect_filled(cell, 6.0, palette.surface_raised);
            ui.painter().rect_stroke(
                cell,
                6.0,
                egui::Stroke::new(1.0, palette.border),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter()
                .rect_filled(cell, 6.0, palette.surface_raised.gamma_multiply(0.5));
        }
        let colour = if on { palette.text } else { palette.text_muted };
        // The largest size that fits the cell, down to 10 pt.
        let mut size = 13.0;
        let galley = loop {
            let g = ui.painter().layout_no_wrap(
                label.clone(),
                egui::FontId::proportional(size),
                colour,
            );
            if g.size().x <= cell.width() - 8.0 || size <= 10.0 {
                break g;
            }
            size -= 0.5;
        };
        ui.painter()
            .galley(cell.center() - galley.size() / 2.0, galley, colour);
        if response.clicked() && !on {
            *value = *choice;
            changed = true;
        }
    }
    changed
}

/// A card: a rounded, raised frame on the panel.
pub fn card(palette: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.surface_raised)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
}

impl ShapeItApp {
    /// The whole sidebar.
    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) {
        let palette = self.palette(ui.ctx());
        ui.add_space(6.0);
        let choices: Vec<(SideTab, String)> = SideTab::ALL
            .iter()
            .map(|t| (*t, self.tr.tr(t.label_key())))
            .collect();
        let mut tab = self.side_tab;
        segmented(ui, &palette, &mut tab, &choices);
        self.side_tab = tab;
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.side_tab {
                SideTab::Bodies => self.bodies_panel(ui),
                SideTab::Variables => self.variables_tab(ui, &palette),
                SideTab::Requirements => self.requirements_tab(ui, &palette),
            });
    }

    fn requirements_tab(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        ui.label(
            RichText::new(self.tr.tr("requirements-heading"))
                .strong()
                .size(15.0),
        );
        ui.add_space(4.0);
        card(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.tr.tr("requirements-empty-title")).strong());
            ui.add_space(2.0);
            ui.label(RichText::new(self.tr.tr("requirements-empty")).color(palette.text_muted));
        });
    }

    fn variables_tab(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let variables = self.workspace.document().variables.clone();
        if self.variables_ui.from != variables {
            self.variables_ui.rows = variables
                .iter()
                .map(|v| Row {
                    name: v.name.clone(),
                    expression: v.expression.clone(),
                    comment: v.comment.clone(),
                })
                .collect();
            self.variables_ui.from = variables.clone();
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.tr.tr("variables-heading"))
                    .strong()
                    .size(15.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let add = ui
                    .add(egui::Button::new(self.tr.tr("variables-add")).corner_radius(6.0))
                    .on_hover_text(self.tr.tr("variables-add-tip"));
                if add.clicked() && self.variables_ui.adding.is_none() {
                    self.variables_ui.adding = Some(Row {
                        name: free_name(&variables),
                        expression: "10".into(),
                        comment: String::new(),
                    });
                }
            });
        });
        ui.add_space(4.0);
        if variables.is_empty() && self.variables_ui.adding.is_none() {
            card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(self.tr.tr("variables-empty-title")).strong());
                ui.add_space(2.0);
                ui.label(RichText::new(self.tr.tr("variables-empty")).color(palette.text_muted));
            });
            return;
        }
        // Values in order, each seeing those above it.
        let comma = self.tr.language() == shapeit_i18n::Language::Russian;
        let mut known = std::collections::BTreeMap::new();
        let mut shown = Vec::new();
        for v in &variables {
            let found = known.clone();
            match shapeit_numbers::evaluate(&v.expression, &|n| found.get(n).copied()) {
                Ok(value) => {
                    known.insert(v.name.clone(), value);
                    shown.push(Ok(shapeit_numbers::format(value, 4, comma)));
                }
                Err(e) => shown.push(Err(self.tr.tr(e.message_key()))),
            }
        }
        let mut commit: Option<(usize, Row)> = None;
        let mut delete = None;
        let mut moved = None;
        let count = variables.len();
        for (i, v) in variables.iter().enumerate() {
            let uses = self.workspace.document().uses_of(&v.name).len();
            let Some(row) = self.variables_ui.rows.get_mut(i) else {
                continue;
            };
            let refused = self
                .variables_ui
                .refused
                .as_ref()
                .filter(|(at, _)| *at == i)
                .map(|(_, why)| why.clone());
            let mut done = false;
            card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let name = named(
                        ui.add(
                            egui::TextEdit::singleline(&mut row.name)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(80.0)
                                .hint_text(self.tr.tr("variables-name")),
                        ),
                        &self.tr.tr("variables-name"),
                    );
                    ui.label(RichText::new("=").color(palette.text_muted));
                    let expression = named(
                        ui.add(
                            egui::TextEdit::singleline(&mut row.expression)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(ui.available_width() - 4.0)
                                .hint_text(self.tr.tr("variables-expression")),
                        ),
                        &self.tr.tr("variables-expression"),
                    );
                    done |= committed(ui, &name) || committed(ui, &expression);
                });
                ui.horizontal(|ui| {
                    match &shown[i] {
                        Ok(value) => {
                            pill(ui, palette, &format!("= {value}"), palette.accent);
                        }
                        Err(why) => {
                            pill(
                                ui,
                                palette,
                                &self.tr.tr("variables-no-value"),
                                palette.danger,
                            )
                            .on_hover_text(why);
                        }
                    }
                    let used = self.tr.tr_count("variables-used", "count", uses as f64);
                    ui.label(RichText::new(used).small().color(palette.text_muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, "✕", &self.tr.tr("variables-delete")).clicked() {
                            delete = Some(v.name.clone());
                        }
                        if i + 1 < count
                            && icon_button(ui, "↓", &self.tr.tr("variables-down")).clicked()
                        {
                            moved = Some((v.name.clone(), false));
                        }
                        if i > 0 && icon_button(ui, "↑", &self.tr.tr("variables-up")).clicked() {
                            moved = Some((v.name.clone(), true));
                        }
                    });
                });
                let comment = named(
                    ui.add(
                        egui::TextEdit::singleline(&mut row.comment)
                            .desired_width(ui.available_width())
                            .hint_text(self.tr.tr("variables-comment"))
                            .text_color(palette.text_muted),
                    ),
                    &self.tr.tr("variables-comment"),
                );
                done |= committed(ui, &comment);
                if let Some(why) = refused {
                    ui.label(RichText::new(why).small().color(palette.danger));
                }
            });
            ui.add_space(6.0);
            if done {
                commit = Some((i, row.clone()));
            }
        }
        // The new variable's card.
        let mut add_done = None;
        let mut add_cancel = false;
        if let Some(row) = &mut self.variables_ui.adding {
            card(palette)
                .stroke(egui::Stroke::new(1.5, palette.accent))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let name = named(
                            ui.add(
                                egui::TextEdit::singleline(&mut row.name)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(80.0),
                            ),
                            &self.tr.tr("variables-name"),
                        );
                        if name.gained_focus() || (!name.has_focus() && row.name.is_empty()) {
                            name.request_focus();
                        }
                        ui.label(RichText::new("=").color(palette.text_muted));
                        let expression = named(
                            ui.add(
                                egui::TextEdit::singleline(&mut row.expression)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(ui.available_width() - 4.0),
                            ),
                            &self.tr.tr("variables-expression"),
                        );
                        if (name.lost_focus() || expression.lost_focus())
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            add_done = Some(row.clone());
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(self.tr.tr("variables-create"))
                                        .color(palette.on_accent),
                                )
                                .fill(palette.accent)
                                .corner_radius(6.0),
                            )
                            .clicked()
                        {
                            add_done = Some(row.clone());
                        }
                        if ui.button(self.tr.tr("feature-cancel")).clicked() {
                            add_cancel = true;
                        }
                    });
                    if let Some((at, why)) = &self.variables_ui.refused
                        && *at == usize::MAX
                    {
                        ui.label(RichText::new(why).small().color(palette.danger));
                    }
                });
        }
        if add_cancel {
            self.variables_ui.adding = None;
            self.variables_ui.refused = None;
        }
        if let Some(row) = add_done {
            if variables.iter().any(|v| v.name == row.name.trim()) {
                let why = self.variable_error(&VariableError::Taken(row.name.clone()));
                self.variables_ui.refused = Some((usize::MAX, why));
            } else {
                match self.change_variables(|d| {
                    d.set_variable(&row.name, &row.expression, Some(&row.comment))
                }) {
                    Ok(()) => {
                        self.variables_ui.adding = None;
                        self.variables_ui.refused = None;
                    }
                    Err(e) => {
                        let why = self.variable_error(&e);
                        self.variables_ui.refused = Some((usize::MAX, why));
                    }
                }
            }
        }
        if let Some((i, row)) = commit
            && let Some(old) = variables.get(i)
            && (row.name.trim() != old.name
                || row.expression.trim() != old.expression
                || row.comment != old.comment)
        {
            let result = if row.name.trim() == old.name {
                self.change_variables(|d| {
                    d.set_variable(&old.name, &row.expression, Some(&row.comment))
                })
            } else {
                self.change_variables(|d| {
                    d.rename_variable(&old.name, &row.name)?;
                    d.set_variable(row.name.trim(), &row.expression, Some(&row.comment))
                })
            };
            self.variables_ui.refused = result.err().map(|e| (i, self.variable_error(&e)));
        }
        if let Some(name) = delete {
            let _ = self.change_variables(|d| d.delete_variable(&name));
        }
        if let Some((name, up)) = moved {
            let _ = self.change_variables(|d| d.move_variable(&name, up));
        }
    }

    /// Runs a change of the variables as one step of the undo history; a
    /// refused change leaves no step.
    fn change_variables(
        &mut self,
        edit: impl FnOnce(&mut shapeit_document::Document) -> Result<(), VariableError>,
    ) -> Result<(), VariableError> {
        if self.refuse_read_only() {
            return Ok(());
        }
        let mut trial = self.workspace.document().clone();
        edit(&mut trial)?;
        let label = self.tr.tr("history-variables");
        self.workspace.change(&label, |d| *d = trial);
        Ok(())
    }

    fn variable_error(&self, e: &VariableError) -> String {
        match e {
            VariableError::BadName(n, _) => self.tr.tr_args("variables-bad-name", &[("name", n)]),
            VariableError::Taken(n) => self.tr.tr_args("variables-taken", &[("name", n)]),
            VariableError::NotFound(n) => self.tr.tr_args("variables-not-found", &[("name", n)]),
            VariableError::NoValue(n, _) => {
                self.tr.tr_args("variables-bad-expression", &[("name", n)])
            }
        }
    }
}

/// Enter in the field, or leaving it.
fn committed(_ui: &egui::Ui, response: &egui::Response) -> bool {
    response.lost_focus()
}

/// Gives a field without a visible label the name a screen reader says.
fn named(response: egui::Response, name: &str) -> egui::Response {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
    response
}

/// A small rounded label with a tinted background.
fn pill(ui: &mut egui::Ui, palette: &Palette, text: &str, tint: egui::Color32) -> egui::Response {
    let colour = if palette.dark {
        tint
    } else {
        tint.gamma_multiply(0.9)
    };
    egui::Frame::new()
        .fill(tint.gamma_multiply(0.15))
        .corner_radius(9.0)
        .inner_margin(egui::Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).monospace().size(12.0).color(colour));
        })
        .response
}

fn icon_button(ui: &mut egui::Ui, glyph: &str, tip: &str) -> egui::Response {
    let response = ui
        .add(
            egui::Button::new(glyph)
                .frame(false)
                .min_size(egui::vec2(20.0, 20.0)),
        )
        .on_hover_text(tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response
}

/// A name not yet taken: `p1`, `p2`, …
fn free_name(variables: &[Variable]) -> String {
    (1..)
        .map(|n| format!("p{n}"))
        .find(|n| !variables.iter().any(|v| &v.name == n))
        .unwrap_or_default()
}

#[cfg(test)]
impl ShapeItApp {
    pub(crate) fn change_variables_for_test(&mut self, row: &Row) -> Result<(), VariableError> {
        self.change_variables(|d| d.set_variable(&row.name, &row.expression, None))
    }
}
