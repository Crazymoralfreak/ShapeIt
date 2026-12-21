//! The window of ShapeIt.
//!
//! eframe draws with wgpu and repaints only on input or animation, so an
//! idle window does not wake the processor (MY-82, rule 24).

use eframe::egui;
use shapeit_commands::{COMMANDS, CommandId};
use shapeit_i18n::{Language, Localizer};
use shapeit_settings::{LoadNotice, Paths, Settings};
use shapeit_ui_kit::{SYSTEM_THEME, ThemeSpec};

/// What the window starts with.
pub struct Startup {
    /// `None` when the folders of the user are unknown: the window works,
    /// settings are not saved.
    pub paths: Option<Paths>,
    pub settings: Settings,
    pub load_notice: Option<LoadNotice>,
}

/// The language a setting selects: `ru`, `en`, or the system's.
pub fn language_of(settings: &Settings) -> Language {
    match settings.language.as_str() {
        "ru" => Language::Russian,
        "en" => Language::English,
        _ => Language::from_system(),
    }
}

/// Opens the window and returns when it is closed.
pub fn run(startup: Startup) -> eframe::Result {
    let tr = Localizer::new(language_of(&startup.settings));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr.tr("app-title"))
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "ShapeIt",
        options,
        Box::new(move |cc| {
            let app = ShapeItApp::new(tr, startup);
            app.apply_theme(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

struct ShapeItApp {
    tr: Localizer,
    paths: Option<Paths>,
    settings: Settings,
    settings_open: bool,
    /// Messages for the user, shown at the top until dismissed.
    notices: Vec<String>,
}

impl ShapeItApp {
    fn new(tr: Localizer, startup: Startup) -> Self {
        let mut notices = Vec::new();
        if let Some(LoadNotice::SetAside(path)) = &startup.load_notice {
            notices.push(tr.tr_args(
                "settings-set-aside",
                &[("path", &path.display().to_string())],
            ));
        }
        Self {
            tr,
            paths: startup.paths,
            settings: startup.settings,
            settings_open: false,
            notices,
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        shapeit_ui_kit::apply(ctx, &self.settings.theme, &self.settings.accent);
    }

    fn save_settings(&mut self) {
        let Some(paths) = &self.paths else { return };
        let file = paths.settings_file();
        if let Err(e) = shapeit_settings::save(&file, &self.settings) {
            let folder = paths.config.display().to_string();
            self.notices.push(format!(
                "{} {}",
                self.tr
                    .tr_args("settings-save-failed", &[("reason", &e.to_string())]),
                self.tr
                    .tr_args("settings-save-failed-next", &[("path", &folder)]),
            ));
        }
    }

    fn run_command(&mut self, ctx: &egui::Context, id: CommandId) {
        match id {
            CommandId::OpenSettings => self.settings_open = true,
            CommandId::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn theme_name(&self, theme: &ThemeSpec) -> String {
        match self.tr.language() {
            Language::Russian => theme.name_ru.clone(),
            Language::English => theme.name_en.clone(),
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mac = cfg!(target_os = "macos");
        let mut chosen = None;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(self.tr.tr("menu-file"), |ui| {
                for command in COMMANDS {
                    let mut button = egui::Button::new(self.tr.tr(command.label_key));
                    if let Some(s) = command.shortcut {
                        button = button.shortcut_text(s.label(mac));
                    }
                    if ui.add(button).clicked() {
                        chosen = Some(command.id);
                    }
                }
            });
        });
        if let Some(id) = chosen {
            self.run_command(ui.ctx(), id);
        }
    }

    fn notices(&mut self, ui: &mut egui::Ui) {
        let mut dismissed = None;
        for (i, text) in self.notices.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, text);
                if ui.button(self.tr.tr("notice-dismiss")).clicked() {
                    dismissed = Some(i);
                }
            });
        }
        if let Some(i) = dismissed {
            self.notices.remove(i);
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut changed = false;
        let mut language_changed = false;
        egui::Window::new(self.tr.tr("settings-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("settings-grid")
                    .num_columns(2)
                    .spacing([16.0, 12.0])
                    .show(ui, |ui| {
                        let theme_label = ui.label(self.tr.tr("settings-theme")).id;
                        let current = shapeit_ui_kit::builtin_themes()
                            .iter()
                            .find(|t| t.id == self.settings.theme)
                            .map_or_else(|| self.tr.tr("theme-system"), |t| self.theme_name(t));
                        let system_name = self.tr.tr("theme-system");
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.settings.theme,
                                        SYSTEM_THEME.to_owned(),
                                        system_name,
                                    )
                                    .changed();
                                for theme in shapeit_ui_kit::builtin_themes() {
                                    let name = self.theme_name(theme);
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.settings.theme,
                                            theme.id.clone(),
                                            name,
                                        )
                                        .changed();
                                }
                            })
                            .response
                            .labelled_by(theme_label);
                        ui.end_row();

                        ui.label(self.tr.tr("settings-accent"));
                        let fixed = shapeit_ui_kit::builtin_themes()
                            .iter()
                            .any(|t| t.id == self.settings.theme && t.high_contrast);
                        ui.add_enabled_ui(!fixed, |ui| {
                            ui.horizontal(|ui| {
                                for accent in shapeit_ui_kit::accents() {
                                    let name = match self.tr.language() {
                                        Language::Russian => &accent.name_ru,
                                        Language::English => &accent.name_en,
                                    };
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.settings.accent,
                                            accent.id.clone(),
                                            name,
                                        )
                                        .changed();
                                }
                            });
                        })
                        .response
                        .on_disabled_hover_text(self.tr.tr("settings-accent-fixed"));
                        ui.end_row();

                        ui.label(self.tr.tr("settings-language"));
                        ui.horizontal(|ui| {
                            let options = [
                                (String::new(), self.tr.tr("language-system")),
                                ("ru".to_owned(), Language::Russian.native_name().to_owned()),
                                ("en".to_owned(), Language::English.native_name().to_owned()),
                            ];
                            for (value, label) in options {
                                language_changed |= ui
                                    .selectable_value(&mut self.settings.language, value, label)
                                    .changed();
                            }
                        });
                        ui.end_row();
                    });
                if let Some(paths) = &self.paths {
                    ui.add_space(8.0);
                    ui.weak(self.tr.tr_args(
                        "settings-saved-elsewhere",
                        &[("path", &paths.settings_file().display().to_string())],
                    ));
                }
            });
        self.settings_open = open;

        if language_changed {
            self.tr = Localizer::new(language_of(&self.settings));
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.tr.tr("app-title")));
        }
        if changed {
            self.apply_theme(ctx);
        }
        if changed || language_changed {
            self.save_settings();
        }
    }

    fn start_screen(&self, ui: &mut egui::Ui) {
        ui.heading(self.tr.tr("start-heading"));
        ui.add_space(12.0);
        ui.label(self.tr.tr("start-empty"));
        ui.add_space(12.0);
        ui.add_enabled(
            false,
            egui::Button::new(self.tr.tr("start-new-document")).min_size(egui::vec2(160.0, 44.0)),
        )
        .on_disabled_hover_text(self.tr.tr("start-new-document-unavailable"));
    }
}

impl eframe::App for ShapeItApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl ShapeItApp {
    /// One frame of the whole window; separate from `eframe::App` so tests
    /// can drive it without a real window.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        for id in ctx.input(shapeit_commands::triggered) {
            self.run_command(&ctx, id);
        }
        egui::Panel::top("menu").show(ui, |ui| {
            self.menu_bar(ui);
            self.notices(ui);
        });
        egui::CentralPanel::default().show(ui, |ui| self.start_screen(ui));
        self.settings_window(&ctx);
    }
}

#[cfg(test)]
mod tests;
