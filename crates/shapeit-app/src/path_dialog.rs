//! A file dialog drawn by ShapeIt itself, for `shapeit serve`: a process
//! without a window has no system dialog, and the browser must not get one
//! on the server's desktop. It lists folders and the files of its purpose,
//! and asks before a file is written over.

use std::path::{Path, PathBuf};

use eframe::egui;
use shapeit_i18n::Localizer;

/// What the chosen path is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Open,
    SaveAs,
    /// Any file ShapeIt can bring in.
    Import,
    /// A file of this extension.
    Export(&'static str),
}

impl Purpose {
    fn saves(self) -> bool {
        matches!(self, Purpose::SaveAs | Purpose::Export(_))
    }

    /// Whether a file of this extension is listed.
    fn shows(self, extension: &str) -> bool {
        let extension = extension.to_ascii_lowercase();
        match self {
            Purpose::Open | Purpose::SaveAs => extension == crate::model_ui::EXTENSION,
            Purpose::Import => shapeit_io::Format::ALL
                .iter()
                .any(|f| f.extensions().contains(&extension.as_str())),
            Purpose::Export(wanted) => extension == wanted,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Purpose::Export(e) => e,
            _ => crate::model_ui::EXTENSION,
        }
    }
}

pub struct PathDialog {
    pub purpose: Purpose,
    dir: PathBuf,
    /// The file name typed or picked.
    name: String,
    entries: Vec<(String, bool)>,
    /// A file that is there already, waiting for "replace it?".
    replace: Option<PathBuf>,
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
            replace: None,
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
                        let purpose = self.purpose;
                        let shown = !name.starts_with('.')
                            && (folder
                                || Path::new(&name)
                                    .extension()
                                    .is_some_and(|x| purpose.shows(&x.to_string_lossy())));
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
            Purpose::Import => tr.tr("cmd-import"),
            Purpose::Export(_) => tr.tr("cmd-export"),
        };
        if let Some(path) = self.replace.clone() {
            egui::Modal::new(egui::Id::unique("path-dialog-replace")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.heading(tr.tr("path-dialog-replace-title"));
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(tr.tr_args("path-dialog-replace-text", &[("name", &name)]));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(tr.tr("path-dialog-replace")).clicked() {
                        answer = Some(Answer::Chosen(path.clone()));
                    }
                    if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                        self.replace = None;
                    }
                });
            });
            return answer;
        }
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
            let mut chosen: Option<PathBuf> = None;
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
                            chosen = Some(self.dir.join(name));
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
                    Purpose::Open | Purpose::Import => tr.tr("path-dialog-open"),
                    Purpose::SaveAs | Purpose::Export(_) => tr.tr("path-dialog-save"),
                };
                if ui
                    .add_enabled(!self.name.trim().is_empty(), egui::Button::new(ok))
                    .clicked()
                {
                    let mut path = self.dir.join(self.name.trim());
                    if path.extension().is_none() {
                        path.set_extension(self.purpose.extension());
                    }
                    chosen = Some(path);
                }
                if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                    answer = Some(Answer::Cancelled);
                }
            });
            if let Some(path) = chosen {
                if self.purpose.saves() && path.exists() {
                    self.replace = Some(path);
                } else {
                    answer = Some(Answer::Chosen(path));
                }
            }
        });
        answer
    }
}
