//! The theme editor (plan §2.9): a copy of a theme whose colours are
//! changed with a live preview and a contrast check, saved to the `themes`
//! folder of the settings, exported to a file or imported from one.

use eframe::egui;
use shapeit_i18n::{Language, Localizer};
use shapeit_ui_kit::{
    Palette, ThemeColors, ThemeSpec, ViewportColors, contrast_problems, parse_hex, to_hex, user,
};

/// What the editor asks the window to do.
pub enum EditorAction {
    /// Keep editing; the preview shows the draft.
    None,
    Save(Box<ThemeSpec>),
    Delete(String),
    Cancel,
}

pub struct ThemeEditor {
    pub draft: ThemeSpec,
    /// The id of the user theme being changed; `None` for a new theme.
    pub editing: Option<String>,
    name: String,
    /// Shown under the buttons after an export or a failed one.
    status: Option<String>,
}

/// Fluent key of a colour token's label.
fn token_key(token: &str) -> &'static str {
    match token {
        "surface" => "theme-color-surface",
        "surface_sunken" => "theme-color-surface-sunken",
        "surface_raised" => "theme-color-surface-raised",
        "border" => "theme-color-border",
        "text" => "theme-color-text",
        "text_muted" => "theme-color-text-muted",
        "danger" => "theme-color-danger",
        "warning" => "theme-color-warning",
        "success" => "theme-color-success",
        "diff_added" => "theme-color-diff-added",
        "diff_removed" => "theme-color-diff-removed",
        "diff_changed" => "theme-color-diff-changed",
        "accent" => "theme-color-accent",
        "on_accent" => "theme-color-on-accent",
        "background_top" => "theme-color-background-top",
        "background_bottom" => "theme-color-background-bottom",
        "grid_minor" => "theme-color-grid-minor",
        "grid_major" => "theme-color-grid-major",
        "axis_x" => "theme-color-axis-x",
        "axis_y" => "theme-color-axis-y",
        "axis_z" => "theme-color-axis-z",
        "edges" => "theme-color-edges",
        "faces" => "theme-color-faces",
        _ => "theme-color-surface",
    }
}

fn tokens(c: &mut ThemeColors) -> [(&'static str, &mut String); 12] {
    [
        ("surface", &mut c.surface),
        ("surface_sunken", &mut c.surface_sunken),
        ("surface_raised", &mut c.surface_raised),
        ("border", &mut c.border),
        ("text", &mut c.text),
        ("text_muted", &mut c.text_muted),
        ("danger", &mut c.danger),
        ("warning", &mut c.warning),
        ("success", &mut c.success),
        ("diff_added", &mut c.diff_added),
        ("diff_removed", &mut c.diff_removed),
        ("diff_changed", &mut c.diff_changed),
    ]
}

fn viewport_tokens(v: &mut ViewportColors) -> [(&'static str, &mut String); 9] {
    [
        ("background_top", &mut v.background_top),
        ("background_bottom", &mut v.background_bottom),
        ("grid_minor", &mut v.grid_minor),
        ("grid_major", &mut v.grid_major),
        ("axis_x", &mut v.axis_x),
        ("axis_y", &mut v.axis_y),
        ("axis_z", &mut v.axis_z),
        ("edges", &mut v.edges),
        ("faces", &mut v.faces),
    ]
}

/// One row of the editor: the token's name and its colour button.
fn colour_row(ui: &mut egui::Ui, tr: &Localizer, token: &str, value: &mut String) {
    let label = ui.label(tr.tr(token_key(token))).id;
    let mut color = parse_hex(value).unwrap_or_default();
    if egui::color_picker::color_edit_button_srgba(
        ui,
        &mut color,
        egui::color_picker::Alpha::Opaque,
    )
    .labelled_by(label)
    .changed()
    {
        *value = to_hex(color);
    }
    ui.end_row();
}

impl ThemeEditor {
    /// Starts from `base`: a user theme is edited in place, a built-in one
    /// is copied into a new user theme.
    pub fn new(base: &ThemeSpec, tr: &Localizer, user_themes: &[ThemeSpec]) -> Self {
        let mut draft = base.clone();
        let dark = draft.dark;
        draft
            .viewport
            .get_or_insert_with(|| ViewportColors::fallback(dark));
        let editing = draft.id.starts_with(user::PREFIX).then(|| draft.id.clone());
        let name = if editing.is_some() {
            match tr.language() {
                Language::Russian => draft.name_ru.clone(),
                Language::English => draft.name_en.clone(),
            }
        } else {
            tr.tr("theme-editor-new-name")
        };
        if editing.is_none() {
            draft.id = user::new_id(&name, user_themes);
            draft.high_contrast = false;
        }
        Self {
            draft,
            editing,
            name,
            status: None,
        }
    }

    fn sync_names(&mut self) {
        self.draft.name_en = self.name.clone();
        self.draft.name_ru = self.name.clone();
    }

    pub fn show(&mut self, ctx: &egui::Context, tr: &Localizer, accent_id: &str) -> EditorAction {
        let mut action = EditorAction::None;
        let mut open = true;
        egui::Window::new(tr.tr("theme-editor-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                // The buttons stay at the top; the colours scroll under them.
                ui.horizontal(|ui| {
                    let valid = !self.name.trim().is_empty();
                    if ui
                        .add_enabled(valid, egui::Button::new(tr.tr("theme-editor-save")))
                        .clicked()
                    {
                        self.sync_names();
                        action = EditorAction::Save(Box::new(self.draft.clone()));
                    }
                    if ui.button(tr.tr("theme-editor-cancel")).clicked() {
                        action = EditorAction::Cancel;
                    }
                    if ui.button(tr.tr("theme-editor-export")).clicked() {
                        self.sync_names();
                        self.status = Some(self.export(tr));
                    }
                    if let Some(id) = &self.editing
                        && ui.button(tr.tr("theme-editor-delete")).clicked()
                    {
                        action = EditorAction::Delete(id.clone());
                    }
                });
                if let Some(status) = &self.status {
                    ui.weak(status);
                }
                ui.separator();
                let room = (ui.ctx().content_rect().height() - 210.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .show(ui, |ui| {
                        egui::Grid::new("theme-editor-grid")
                            .num_columns(2)
                            .spacing([16.0, 8.0])
                            .show(ui, |ui| {
                                let label = ui.label(tr.tr("theme-editor-name")).id;
                                if ui
                                    .text_edit_singleline(&mut self.name)
                                    .labelled_by(label)
                                    .changed()
                                {
                                    self.sync_names();
                                }
                                ui.end_row();
                                ui.label("");
                                ui.checkbox(&mut self.draft.dark, tr.tr("theme-editor-dark"));
                                ui.end_row();
                                for (token, value) in tokens(&mut self.draft.colors) {
                                    colour_row(ui, tr, token, value);
                                }
                            });
                        egui::CollapsingHeader::new(tr.tr("theme-editor-viewport"))
                            .id_salt("theme-editor-viewport")
                            .show(ui, |ui| {
                                egui::Grid::new("theme-editor-viewport-grid")
                                    .num_columns(2)
                                    .spacing([16.0, 8.0])
                                    .show(ui, |ui| {
                                        let dark = self.draft.dark;
                                        let viewport = self
                                            .draft
                                            .viewport
                                            .get_or_insert_with(|| ViewportColors::fallback(dark));
                                        for (token, value) in viewport_tokens(viewport) {
                                            colour_row(ui, tr, token, value);
                                        }
                                    });
                            });

                        ui.separator();
                        match Palette::resolve(&self.draft, accent_id) {
                            Some(palette) => {
                                let problems = contrast_problems(&palette);
                                if problems.is_empty() {
                                    ui.label(tr.tr("theme-editor-contrast-ok"));
                                } else {
                                    ui.colored_label(
                                        ui.visuals().warn_fg_color,
                                        tr.tr("theme-editor-contrast-low"),
                                    );
                                    for p in problems.iter().take(6) {
                                        ui.label(tr.tr_args(
                                            "theme-editor-contrast-pair",
                                            &[
                                                ("fg", &tr.tr(token_key(p.foreground))),
                                                ("bg", &tr.tr(token_key(p.background))),
                                                ("ratio", &format!("{:.1}", p.ratio)),
                                                ("min", &format!("{:.1}", p.minimum)),
                                            ],
                                        ));
                                    }
                                    if problems.len() > 6 {
                                        ui.label(tr.tr_args(
                                            "theme-editor-contrast-more",
                                            &[("count", &(problems.len() - 6).to_string())],
                                        ));
                                    }
                                }
                            }
                            None => {
                                ui.colored_label(
                                    ui.visuals().error_fg_color,
                                    tr.tr("theme-editor-invalid"),
                                );
                            }
                        }
                    });
            });
        if !open {
            action = EditorAction::Cancel;
        }
        action
    }

    fn export(&self, tr: &Localizer) -> String {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr.tr("theme-file-filter"), &["toml"])
            .set_file_name(format!("{}.toml", self.draft.id))
            .save_file()
        else {
            return String::new();
        };
        match std::fs::write(&path, user::to_toml(&self.draft)) {
            Ok(()) => tr.tr_args("theme-exported", &[("path", &path.display().to_string())]),
            Err(e) => tr.tr_args("theme-export-failed", &[("reason", &e.to_string())]),
        }
    }
}

/// Asks for a theme file and reads it. `None` when the user cancels.
pub fn import(tr: &Localizer) -> Option<Result<ThemeSpec, String>> {
    let path = rfd::FileDialog::new()
        .add_filter(tr.tr("theme-file-filter"), &["toml"])
        .pick_file()?;
    Some(
        std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| user::parse(&text).map_err(|e| e.to_string())),
    )
}
