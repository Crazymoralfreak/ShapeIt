//! A file dialog drawn by ShapeIt itself, for `shapeit serve`: a process
//! without a window has no system dialog, and the browser must not get one
//! on the server's desktop. It lists folders and `.shapeit` files.

use std::path::{Path, PathBuf};

use eframe::egui;
use shapeit_i18n::Localizer;

/// What the chosen path is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Open,
    SaveAs,
}

pub struct PathDialog {
    pub purpose: Purpose,
    dir: PathBuf,
    /// The file name typed or picked.
    name: String,
    entries: Vec<(String, bool)>,
}

/// What the person did in the dialog.
pub enum Answer {
    Chosen(PathBuf),
    Cancelled,
}

impl PathDialog {
    pub fn new(purpose: Purpose, start: Option<&Path>, name: &str) -> Self {
        let dir = start
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let mut dialog = Self {
            purpose,
            dir,
            name: name.to_owned(),
            entries: Vec::new(),
        };
        dialog.read();
        dialog
    }

    fn read(&mut self) {
        let mut entries: Vec<(String, bool)> = std::fs::read_dir(&self.dir)
            .map(|items| {
                items
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let folder = e.file_type().is_ok_and(|t| t.is_dir());
                        let shown = !name.starts_with('.')
                            && (folder
                                || Path::new(&name)
                                    .extension()
                                    .is_some_and(|x| x == crate::model_ui::EXTENSION));
                        shown.then_some((name, folder))
                    })
                    .collect()
            })
            .unwrap_or_default();
        entries.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        self.entries = entries;
    }

    /// Draws the dialog; returns the answer once there is one.
    pub fn show(&mut self, ctx: &egui::Context, tr: &Localizer) -> Option<Answer> {
        let mut answer = None;
        let title = match self.purpose {
            Purpose::Open => tr.tr("cmd-open"),
            Purpose::SaveAs => tr.tr("cmd-save-as"),
        };
        egui::Modal::new(egui::Id::unique("path-dialog")).show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.heading(title);
            ui.horizontal(|ui| {
                if ui.button(tr.tr("path-dialog-up")).clicked()
                    && let Some(parent) = self.dir.parent()
                {
                    self.dir = parent.to_path_buf();
                    self.read();
                }
                ui.label(self.dir.display().to_string());
            });
            let mut enter = None;
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (name, folder) in &self.entries {
                        let label = if *folder {
                            format!("{name}/")
                        } else {
                            name.clone()
                        };
                        let selected = !folder && *name == self.name;
                        let response = ui.selectable_label(selected, label);
                        if response.clicked() {
                            if *folder {
                                enter = Some(name.clone());
                            } else {
                                self.name = name.clone();
                            }
                        }
                        if response.double_clicked() && !folder {
                            answer = Some(Answer::Chosen(self.dir.join(name)));
                        }
                    }
                });
            if let Some(folder) = enter {
                self.dir = self.dir.join(folder);
                self.read();
            }
            ui.horizontal(|ui| {
                let label = ui.label(tr.tr("path-dialog-name"));
                ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(280.0))
                    .labelled_by(label.id);
            });
            ui.horizontal(|ui| {
                let ok = match self.purpose {
                    Purpose::Open => tr.tr("path-dialog-open"),
                    Purpose::SaveAs => tr.tr("path-dialog-save"),
                };
                if ui
                    .add_enabled(!self.name.trim().is_empty(), egui::Button::new(ok))
                    .clicked()
                {
                    let mut path = self.dir.join(self.name.trim());
                    if path.extension().is_none() {
                        path.set_extension(crate::model_ui::EXTENSION);
                    }
                    answer = Some(Answer::Chosen(path));
                }
                if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                    answer = Some(Answer::Cancelled);
                }
            });
        });
        answer
    }
}
