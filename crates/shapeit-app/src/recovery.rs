//! Autosave while there are unsaved changes, and the card that offers what
//! a crashed run left (plan phase 5). Event-driven: the timer starts with a
//! change and asks for one repaint when it is due; nothing polls.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use shapeit_document::autosave::{Autosave, Orphan, orphans};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::sidebar::card;

/// How long after the last change the copy is written.
pub const DELAY: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct Recovery {
    saver: Option<Autosave>,
    /// The editor revision the copy on disk is of.
    written: u64,
    /// The revision seen changing, and when.
    pending: Option<(u64, Instant)>,
    /// Copies crashed runs left, offered at start.
    pub orphans: Vec<Orphan>,
    /// The orphan whose deletion waits for a second click.
    confirm_discard: Option<usize>,
    pub hidden: bool,
    /// Asked for from the menu: the put-off copies are listed too.
    show_all: bool,
    /// `DELAY`, or less in tests.
    pub delay: Option<Duration>,
}

impl ShapeItApp {
    fn autosave_dir(&self) -> Option<std::path::PathBuf> {
        self.paths.as_ref().map(|p| p.data.join("autosave"))
    }

    /// Looks for what a crashed run left; called once at start. A copy
    /// that says what its file already says is dropped, and only the newest
    /// copy of a file is offered.
    pub(crate) fn find_orphans(&mut self) {
        let Some(dir) = self.autosave_dir() else {
            return;
        };
        let mut seen = std::collections::HashSet::new();
        let mut found = orphans(&dir);
        found.retain_mut(|orphan| {
            if orphan.is_saved_already() {
                orphan.discard();
                return false;
            }
            if let Some(file) = &orphan.meta.original
                && !seen.insert(file.clone())
            {
                orphan.postpone();
            }
            true
        });
        self.recovery.hidden = found.iter().all(|o| o.meta.postponed);
        self.recovery.show_all = false;
        self.recovery.orphans = found;
    }

    /// Shows the card with every copy kept, the put-off ones too.
    pub(crate) fn show_recovery(&mut self) {
        if let Some(dir) = self.autosave_dir() {
            self.recovery.orphans = orphans(&dir);
        }
        if self.recovery.orphans.is_empty() {
            self.notices.push(self.tr.tr("recover-nothing"));
        }
        self.recovery.hidden = false;
        self.recovery.show_all = true;
    }

    /// Writes the copy when it is due; called every frame.
    pub(crate) fn autosave(&mut self, ctx: &egui::Context) {
        // A card's preview is not work to recover.
        if self.feature.as_ref().is_some_and(|c| c.step.is_some()) {
            return;
        }
        let Some(dir) = self.autosave_dir() else {
            return;
        };
        let editor = &self.workspace.editor;
        let revision = editor.revision();
        if !editor.is_dirty() {
            // Saved, or never changed: no copy is needed.
            if let Some(saver) = &self.recovery.saver
                && self.recovery.written != 0
            {
                saver.clear();
                self.recovery.written = 0;
            }
            self.recovery.pending = None;
            return;
        }
        if revision == self.recovery.written {
            return;
        }
        let since = match self.recovery.pending {
            Some((seen, at)) if seen == revision => at,
            _ => {
                let now = Instant::now();
                self.recovery.pending = Some((revision, now));
                now
            }
        };
        let elapsed = since.elapsed();
        let delay = self.recovery.delay.unwrap_or(DELAY);
        if elapsed < delay {
            ctx.request_repaint_after(delay - elapsed);
            return;
        }
        self.write_autosave(&dir);
    }

    fn write_autosave(&mut self, dir: &std::path::Path) {
        if self.recovery.saver.is_none() {
            match Autosave::start(dir) {
                Ok(saver) => self.recovery.saver = Some(saver),
                Err(e) => {
                    eprintln!("autosave: {e}");
                    return;
                }
            }
        }
        let title = self
            .workspace
            .name()
            .unwrap_or_else(|| self.tr.tr("untitled"));
        if let Some(saver) = &self.recovery.saver {
            match saver.write(
                self.workspace.document(),
                self.workspace.path.as_deref(),
                &title,
            ) {
                Ok(()) => self.recovery.written = self.workspace.editor.revision(),
                Err(e) => eprintln!("autosave: {e}"),
            }
        }
        self.recovery.pending = None;
    }

    /// The card offering recovered work, over the view.
    pub(crate) fn recovery_card(&mut self, ctx: &egui::Context, palette: &Palette) {
        let all = self.recovery.show_all;
        if !self
            .recovery
            .orphans
            .iter()
            .any(|o| all || !o.meta.postponed)
            || self.recovery.hidden
        {
            return;
        }
        let mut open = None;
        let mut discard = None;
        let mut later = false;
        // A real dialog: nothing behind it takes a click, and it is only as
        // tall as what it offers.
        let room = (ctx.content_rect().height() - 220.0).max(120.0);
        let modal = egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(self.tr.tr("recover-title"));
            ui.add_space(4.0);
            ui.label(self.tr.tr("recover-about"));
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .show(ui, |ui| {
                    let all = self.recovery.show_all;
                    for (i, orphan) in self
                        .recovery
                        .orphans
                        .iter()
                        .enumerate()
                        .filter(|(_, o)| all || !o.meta.postponed)
                    {
                        card(palette).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let title = if orphan.meta.title.is_empty() {
                                self.tr.tr("untitled")
                            } else {
                                orphan.meta.title.clone()
                            };
                            ui.label(RichText::new(title).strong());
                            if let Some(path) = &orphan.meta.original {
                                ui.label(
                                    RichText::new(path.display().to_string())
                                        .small()
                                        .color(palette.text_muted),
                                );
                            }
                            ui.label(
                                RichText::new(self.tr.tr_args(
                                    "recover-when",
                                    &[("ago", &when(&self.tr, orphan.meta.saved))],
                                ))
                                .small()
                                .color(palette.text_muted),
                            );
                            ui.horizontal(|ui| {
                                let restore = egui::Button::new(
                                    RichText::new(self.tr.tr("recover-open"))
                                        .color(palette.on_accent),
                                )
                                .fill(palette.accent)
                                .corner_radius(6.0);
                                if ui.add(restore).clicked() {
                                    open = Some(i);
                                }
                                let asking = self.recovery.confirm_discard == Some(i);
                                let text = if asking {
                                    self.tr.tr("recover-discard-sure")
                                } else {
                                    self.tr.tr("recover-discard")
                                };
                                if ui.button(text).clicked() {
                                    discard = Some(i);
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
            if ui.button(self.tr.tr("recover-later")).clicked() {
                later = true;
            }
        });
        // Esc and a click outside put it off, they never delete.
        later |= modal.should_close();
        if later {
            self.recovery.hidden = true;
            for orphan in &mut self.recovery.orphans {
                orphan.postpone();
            }
        }
        if let Some(i) = discard {
            if self.recovery.confirm_discard == Some(i) {
                let orphan = self.recovery.orphans.remove(i);
                orphan.discard();
                self.recovery.confirm_discard = None;
            } else {
                self.recovery.confirm_discard = Some(i);
            }
        }
        if let Some(i) = open {
            self.open_orphan(i);
        }
    }

    /// Opens a recovered copy as an unsaved document, writes this run's
    /// copy of it, then lets the old copy go.
    pub(crate) fn open_orphan(&mut self, i: usize) {
        let Some(orphan) = self.recovery.orphans.get(i).cloned() else {
            return;
        };
        match orphan.load() {
            Ok(document) => {
                let name = if orphan.meta.title.is_empty() {
                    self.tr.tr("untitled")
                } else {
                    orphan.meta.title.clone()
                };
                let name = self.tr.tr_args("recover-name", &[("name", &name)]);
                self.workspace.open_copy(document, &name);
                self.workspace.editor.mark_unsaved();
                // It goes back to its own file, unless that was written
                // after the copy: then saving must not take its place.
                if let Some(file) = &orphan.meta.original
                    && written_by(file, orphan.meta.saved)
                {
                    self.workspace.path = Some(file.clone());
                }
                if let Some(dir) = self.autosave_dir() {
                    self.write_autosave(&dir);
                }
                orphan.discard();
                self.recovery.orphans.remove(i);
                self.recovery.confirm_discard = None;
            }
            Err(e) => {
                self.notices
                    .push(format!("{} {e}", self.tr.tr("recover-damaged")));
                self.recovery.orphans.remove(i);
            }
        }
    }
}

/// Whether the file at `path` is there and was last written no later than
/// `saved`, in seconds since 1970.
fn written_by(path: &std::path::Path, saved: u64) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|at| at.as_secs() <= saved)
}

/// How long ago and the date and time by the wall clock: "5 minutes ago"
/// does not say which of two copies of a long morning this is.
pub(crate) fn when(tr: &shapeit_i18n::Localizer, saved: u64) -> String {
    let at = i64::try_from(saved)
        .ok()
        .and_then(|s| chrono::DateTime::from_timestamp(s, 0));
    let Some(at) = at else {
        return ago(tr, saved);
    };
    let pattern = match tr.language() {
        shapeit_i18n::Language::Russian => "%d.%m.%Y %H:%M",
        _ => "%Y-%m-%d %H:%M",
    };
    let clock = at.with_timezone(&chrono::Local).format(pattern);
    format!("{} · {clock}", ago(tr, saved))
}

/// "5 minutes ago", roughly.
pub(crate) fn ago(tr: &shapeit_i18n::Localizer, saved: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let seconds = now.saturating_sub(saved);
    #[allow(clippy::cast_precision_loss)]
    if seconds < 60 {
        tr.tr("ago-now")
    } else if seconds < 90 * 60 {
        tr.tr_count("ago-minutes", "n", (seconds / 60).max(1) as f64)
    } else if seconds < 36 * 3600 {
        tr.tr_count("ago-hours", "n", (seconds / 3600) as f64)
    } else {
        tr.tr_count("ago-days", "n", (seconds / 86_400) as f64)
    }
}
