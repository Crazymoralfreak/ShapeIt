//! The window of ShapeIt.
//!
//! eframe draws with wgpu and repaints only on input or animation, so an
//! idle window does not wake the processor (MY-82, rule 24).

use eframe::egui;
use shapeit_i18n::{Language, Localizer};
use shapeit_ui_kit::ThemeChoice;

/// Opens the window and returns when it is closed.
pub fn run(language: Language) -> eframe::Result {
    let tr = Localizer::new(language);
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
            let app = ShapeItApp::new(tr);
            shapeit_ui_kit::apply(&cc.egui_ctx, app.theme);
            Ok(Box::new(app))
        }),
    )
}

struct ShapeItApp {
    tr: Localizer,
    theme: ThemeChoice,
}

impl ShapeItApp {
    fn new(tr: Localizer) -> Self {
        Self {
            tr,
            theme: ThemeChoice::System,
        }
    }

    fn settings_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(self.tr.tr("settings-theme"));
            let mut theme = self.theme;
            for choice in ThemeChoice::ALL {
                ui.selectable_value(&mut theme, choice, self.tr.tr(choice.label_key()));
            }
            if theme != self.theme {
                self.theme = theme;
                shapeit_ui_kit::apply(ui.ctx(), theme);
            }

            ui.separator();
            ui.label(self.tr.tr("settings-language"));
            let mut language = self.tr.language();
            for option in Language::ALL {
                ui.selectable_value(&mut language, option, option.native_name());
            }
            if language != self.tr.language() {
                self.tr = Localizer::new(language);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title(self.tr.tr("app-title")));
            }
        });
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
        egui::Panel::top("settings").show(ui, |ui| self.settings_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| self.start_screen(ui));
    }
}
