//! The help window: the list of articles with a search field, and the
//! article itself rendered from Markdown.

use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use shapeit_help::Lang;
use shapeit_i18n::{Language, Localizer};

pub struct HelpWindow {
    pub article: &'static str,
    query: String,
    cache: CommonMarkCache,
}

fn lang(tr: &Localizer) -> Lang {
    match tr.language() {
        Language::Russian => Lang::Ru,
        Language::English => Lang::En,
    }
}

impl HelpWindow {
    pub fn new(article: &'static str) -> Self {
        Self {
            article,
            query: String::new(),
            cache: CommonMarkCache::default(),
        }
    }

    /// Draws the window; returns `false` when it was closed.
    pub fn show(&mut self, ctx: &egui::Context, tr: &Localizer) -> bool {
        let lang = lang(tr);
        let mut open = true;
        egui::Window::new(tr.tr("help-title"))
            .open(&mut open)
            .default_size([760.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        let label = ui.label(tr.tr("help-search")).id;
                        ui.text_edit_singleline(&mut self.query).labelled_by(label);
                        ui.add_space(8.0);
                        let hits = shapeit_help::search(&self.query, lang);
                        if hits.is_empty() {
                            ui.weak(tr.tr("help-nothing-found"));
                        }
                        for article in hits {
                            if ui
                                .selectable_label(self.article == article.id, article.title(lang))
                                .clicked()
                            {
                                self.article = article.id;
                            }
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("help-article")
                        .show(ui, |ui| {
                            let text = shapeit_help::find(self.article)
                                .or_else(|| shapeit_help::find(shapeit_help::DEFAULT))
                                .map_or("", |a| a.text(lang));
                            CommonMarkViewer::new().show(ui, &mut self.cache, text);
                        });
                });
            });
        open
    }
}
