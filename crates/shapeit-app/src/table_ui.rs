//! Configurations under the variables (plan phase 5): rows of the design
//! table as cards, one click to apply a row, import and export as CSV or
//! XLSX.

use eframe::egui::{self, RichText};
use shapeit_document::design_table::{DesignTable, TableError};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::sidebar::card;

impl ShapeItApp {
    pub(crate) fn configurations(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let table = self.workspace.document().table.clone();
        let has_variables = !self.workspace.document().variables.is_empty();
        ui.add_space(10.0);
        let mut import = false;
        let mut export = false;
        let mut add = false;
        let mut apply = None;
        let mut delete = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.tr.tr("table-heading"))
                    .strong()
                    .size(15.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(self.tr.tr("table-file"), |ui| {
                    if ui.button(self.tr.tr("table-import")).clicked() {
                        import = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            table.is_some(),
                            egui::Button::new(self.tr.tr("table-export")),
                        )
                        .clicked()
                    {
                        export = true;
                        ui.close();
                    }
                });
                if has_variables
                    && ui
                        .add(egui::Button::new(self.tr.tr("table-add")).corner_radius(6.0))
                        .on_hover_text(self.tr.tr("table-add-tip"))
                        .clicked()
                {
                    add = true;
                }
            });
        });
        ui.add_space(4.0);
        match &table {
            None => {
                card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(self.tr.tr("table-empty")).color(palette.text_muted));
                });
            }
            Some(table) => {
                for (i, row) in table.rows.iter().enumerate() {
                    let on = table.active == Some(i);
                    let frame = if on {
                        card(palette).stroke(egui::Stroke::new(1.5, palette.accent))
                    } else {
                        card(palette)
                    };
                    let response = frame
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let colour = if on {
                                    palette.accent
                                } else {
                                    palette.text_muted
                                };
                                let (dot, _) = ui.allocate_exact_size(
                                    egui::vec2(12.0, 12.0),
                                    egui::Sense::hover(),
                                );
                                if on {
                                    ui.painter().circle_filled(dot.center(), 4.5, colour);
                                } else {
                                    let line = egui::Stroke::new(1.5, colour);
                                    ui.painter().circle_stroke(dot.center(), 4.0, line);
                                }
                                ui.add(
                                    egui::Label::new(RichText::new(&row.name).strong()).truncate(),
                                );
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                for (name, value) in table.columns.iter().zip(&row.values) {
                                    if value.is_empty() {
                                        continue;
                                    }
                                    let value = match value.parse::<f64>() {
                                        Ok(n) => shapeit_numbers::format(n, 6, self.comma()),
                                        Err(_) => value.clone(),
                                    };
                                    ui.label(
                                        RichText::new(format!("{name} = {value}"))
                                            .monospace()
                                            .size(12.0)
                                            .color(palette.text_muted),
                                    );
                                }
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, &row.name)
                    });
                    let response = response.on_hover_text(self.tr.tr("table-apply-tip"));
                    if response.clicked() && !on {
                        apply = Some(i);
                    }
                    response.context_menu(|ui| {
                        if ui.button(self.tr.tr("table-apply")).clicked() {
                            apply = Some(i);
                            ui.close();
                        }
                        if ui.button(self.tr.tr("table-delete-row")).clicked() {
                            delete = Some(i);
                            ui.close();
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        }
        if let Some(i) = apply {
            self.apply_configuration(i);
        }
        if let Some(i) = delete {
            self.change_table(|d| {
                if let Some(t) = &mut d.table {
                    t.rows.remove(i);
                    t.active = t
                        .active
                        .filter(|a| *a != i)
                        .map(|a| if a > i { a - 1 } else { a });
                    if t.rows.is_empty() {
                        d.table = None;
                    }
                }
                Ok(())
            });
        }
        if add {
            let n = table.as_ref().map_or(0, |t| t.rows.len()) + 1;
            let name = self.tr.tr_args("table-row-name", &[("n", &n.to_string())]);
            self.change_table(|d| {
                d.add_table_row(&name);
                Ok(())
            });
        }
        if import {
            self.import_table();
        }
        if export {
            self.export_table();
        }
    }

    fn comma(&self) -> bool {
        self.tr.language() == shapeit_i18n::Language::Russian
    }

    pub(crate) fn apply_configuration(&mut self, i: usize) {
        self.change_table(|d| d.apply_table_row(i));
    }

    /// A change of the table or the variables as one step of undo; a
    /// refused change leaves none and says why.
    fn change_table(
        &mut self,
        edit: impl FnOnce(&mut shapeit_document::Document) -> Result<(), TableError>,
    ) {
        if self.refuse_read_only() {
            return;
        }
        let mut trial = self.workspace.document().clone();
        match edit(&mut trial) {
            Ok(()) => {
                let label = self.tr.tr("table-heading");
                self.workspace.change(&label, |d| *d = trial);
            }
            Err(e) => self.notices.push(self.table_error(&e)),
        }
    }

    fn table_error(&self, e: &TableError) -> String {
        match e {
            TableError::NoColumns => self.tr.tr("table-error-no-columns"),
            TableError::NoRows => self.tr.tr("table-error-no-rows"),
            TableError::BadColumn(n, _) => self.tr.tr_args("table-error-column", &[("name", n)]),
            TableError::Twice(n) => self.tr.tr_args("table-error-twice", &[("name", n)]),
            TableError::NoRow(_) | TableError::Variable(_) => {
                format!("{} {e}", self.tr.tr("table-error-apply"))
            }
        }
    }

    /// Reads a table from `path`: XLSX by its extension, CSV otherwise.
    pub(crate) fn load_table(&mut self, path: &std::path::Path) {
        let grid = match std::fs::read(path) {
            Ok(bytes) => {
                let xlsx = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
                if xlsx {
                    shapeit_table::read_xlsx(&bytes)
                } else {
                    shapeit_table::read_csv(&String::from_utf8_lossy(&bytes))
                }
            }
            Err(e) => {
                self.notices.push(format!("{}: {e}", path.display()));
                return;
            }
        };
        match grid {
            Ok(grid) => self.change_table(|d| {
                d.table = Some(DesignTable::from_grid(&grid)?);
                Ok(())
            }),
            Err(e) => self
                .notices
                .push(format!("{} {e}", self.tr.tr("table-error-read"))),
        }
    }

    fn import_table(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(self.tr.tr("table-filter"), &["csv", "xlsx"])
            .pick_file()
        {
            self.load_table(&path);
        }
    }

    /// Writes the table to `path`: XLSX by its extension, CSV otherwise.
    pub(crate) fn save_table(&mut self, path: &std::path::Path) {
        let Some(table) = &self.workspace.document().table else {
            return;
        };
        let comma = self.comma();
        let grid = table.to_grid(&self.tr.tr("table-first-column"), comma);
        let xlsx = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
        let bytes = if xlsx {
            shapeit_table::write_xlsx(&grid)
        } else {
            Ok(shapeit_table::write_csv(&grid, comma).into_bytes())
        };
        let result = bytes
            .map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string()));
        if let Err(e) = result {
            self.notices.push(format!("{}: {e}", path.display()));
        }
    }

    fn export_table(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Excel", &["xlsx"])
            .add_filter("CSV", &["csv"])
            .set_file_name("table.xlsx")
            .save_file()
        {
            self.save_table(&path);
        }
    }
}
