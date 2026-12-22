//! Lessons in the window (plan Д-2): the list in Help ▸ Lessons and on the
//! start card, the lesson card at the right of the view, the menu item a
//! step lights up, and what the camera did for the steps that ask for it.

use eframe::egui;
use shapeit_learn::{Facts, Lesson};
use shapeit_render::camera::Camera;

use crate::ShapeItApp;

/// The lesson under way.
pub struct Running {
    pub index: usize,
    pub step: usize,
    /// Steps of the document before the lesson began; only later ones count.
    pub before: usize,
    /// What was done in the window since the step began.
    pub events: Vec<String>,
    camera: Option<Camera>,
    /// Passed to the end: the card says so until closed.
    pub finished: bool,
}

impl ShapeItApp {
    /// The lessons, read the first time they are needed.
    pub(crate) fn lessons(&mut self) -> &[Lesson] {
        if self.lesson_list.is_none() {
            self.lesson_list = Some(match &self.assets {
                Some(root) => shapeit_learn::load(root).unwrap_or_default(),
                None => Vec::new(),
            });
        }
        self.lesson_list.as_deref().unwrap_or_default()
    }

    /// Starts lesson `index` at the step it was left at (or the first).
    pub(crate) fn start_lesson(&mut self, index: usize, again: bool) {
        let Some(lesson) = self.lessons().get(index).cloned() else {
            return;
        };
        let saved = self
            .settings
            .lessons
            .get(&lesson.id)
            .cloned()
            .unwrap_or_default();
        let step = if again || saved.step >= lesson.steps.len() {
            0
        } else {
            saved.step
        };
        // A lesson begun anew counts only what is made from now on; one
        // taken up again counts the whole document, which may hold what its
        // earlier steps made.
        let before = if step == 0 {
            self.workspace.document().steps.len()
        } else {
            0
        };
        self.lesson = Some(Running {
            index,
            step,
            before,
            events: Vec::new(),
            camera: None,
            finished: false,
        });
        self.lessons_open = false;
    }

    /// The command the current step lights up.
    pub(crate) fn lesson_highlight(&self) -> Option<String> {
        let running = self.lesson.as_ref().filter(|r| !r.finished)?;
        let lesson = self.lesson_list.as_ref()?.get(running.index)?;
        lesson.steps.get(running.step)?.highlight.clone()
    }

    /// Turns, zooms and pans of the camera since the last frame.
    fn camera_events(&mut self) {
        let now = self.viewport.camera;
        let view = std::mem::take(&mut self.viewport.view_chosen);
        let Some(running) = &mut self.lesson else {
            return;
        };
        if view {
            running.events.push("view".to_owned());
        }
        if let Some(was) = running.camera {
            let moved = |a: f64, b: f64| (a - b).abs() > 1e-6 * (1.0 + a.abs());
            if moved(was.yaw, now.yaw) || moved(was.pitch, now.pitch) {
                running.events.push("orbit".to_owned());
            }
            if moved(was.distance, now.distance) {
                running.events.push("zoom".to_owned());
            }
            if (was.target - now.target).length() > 1e-6 * (1.0 + now.distance) {
                running.events.push("pan".to_owned());
            }
        }
        running.camera = Some(now);
    }

    /// Checks the current step and moves on when it is done.
    fn check_lesson(&mut self) {
        self.camera_events();
        if self.workspace.busy() {
            return;
        }
        let Some(running) = &self.lesson else {
            return;
        };
        if running.finished {
            return;
        }
        let Some(lesson) = self.lesson_list.as_ref().and_then(|l| l.get(running.index)) else {
            return;
        };
        let Some(step) = lesson.steps.get(running.step) else {
            return;
        };
        let volume = self.workspace.built.mass.values().map(|m| m.volume).sum();
        let met = step.done.met(&Facts {
            document: self.workspace.document(),
            before: running.before.min(self.workspace.document().steps.len()),
            volume,
            events: &running.events,
        });
        if !met {
            return;
        }
        let (id, count) = (lesson.id.clone(), lesson.steps.len());
        let Some(running) = &mut self.lesson else {
            return;
        };
        running.step += 1;
        running.events.clear();
        running.finished = running.step >= count;
        let progress = self.settings.lessons.entry(id).or_default();
        if running.finished {
            progress.step = 0;
            progress.passed = true;
        } else {
            progress.step = running.step;
        }
        self.save_settings();
    }

    /// The card of the lesson under way, at the right of the view.
    pub(crate) fn lesson_card(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        self.check_lesson();
        let Some(running) = &self.lesson else {
            return;
        };
        let Some(lesson) = self.lesson_list.as_ref().and_then(|l| l.get(running.index)) else {
            return;
        };
        let language = self.tr.language();
        let palette = self.palette(ctx);
        let (step, finished, count) = (running.step, running.finished, lesson.steps.len());
        let title = lesson.title.get(language).to_owned();
        let text = lesson
            .steps
            .get(step)
            .map(|s| s.text.get(language).to_owned())
            .unwrap_or_default();
        let (mut back, mut skip, mut close) = (false, false, false);
        let width = 300.0;
        egui::Area::new(egui::Id::unique("lesson-card"))
            .fixed_pos(rect.right_top() + egui::vec2(-width - 24.0, 110.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.label(egui::RichText::new(title).strong());
                        if finished {
                            ui.label(self.tr.tr("lesson-passed"));
                            close = ui.button(self.tr.tr("lesson-close")).clicked();
                            return;
                        }
                        ui.weak(self.tr.tr_args(
                            "lesson-step",
                            &[
                                ("step", &(step + 1).to_string()),
                                ("count", &count.to_string()),
                            ],
                        ));
                        ui.label(text);
                        ui.horizontal(|ui| {
                            back = ui
                                .add_enabled(step > 0, egui::Button::new(self.tr.tr("lesson-back")))
                                .clicked();
                            skip = ui.button(self.tr.tr("lesson-skip")).clicked();
                            close = ui.button(self.tr.tr("lesson-stop")).clicked();
                        });
                    });
            });
        if close {
            self.lesson = None;
            return;
        }
        if let Some(running) = &mut self.lesson
            && (back || skip)
        {
            running.step = if back {
                running.step.saturating_sub(1)
            } else {
                running.step + 1
            };
            running.events.clear();
            running.finished = running.step >= count;
        }
    }

    /// Help ▸ Lessons: every lesson with how far it went.
    pub(crate) fn lessons_window(&mut self, ctx: &egui::Context) {
        if !self.lessons_open {
            return;
        }
        let language = self.tr.language();
        let mut open = true;
        let mut chosen = None;
        let rows: Vec<(String, String, String, bool, usize)> = self
            .lessons()
            .iter()
            .map(|l| {
                (
                    l.id.clone(),
                    l.title.get(language).to_owned(),
                    l.about.get(language).to_owned(),
                    false,
                    l.steps.len(),
                )
            })
            .collect();
        egui::Window::new(self.tr.tr("lessons-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                if rows.is_empty() {
                    ui.weak(self.tr.tr("lessons-missing"));
                }
                for (index, (id, title, about, _, count)) in rows.iter().enumerate() {
                    let progress = self.settings.lessons.get(id).cloned().unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(title).strong())
                            .on_hover_text(about);
                        let state = if progress.step > 0 {
                            self.tr.tr_args(
                                "lessons-at",
                                &[
                                    ("step", &(progress.step + 1).to_string()),
                                    ("count", &count.to_string()),
                                ],
                            )
                        } else if progress.passed {
                            self.tr.tr("lessons-passed")
                        } else {
                            String::new()
                        };
                        ui.weak(state);
                    });
                    ui.horizontal(|ui| {
                        let go = if progress.step > 0 {
                            self.tr.tr("lessons-continue")
                        } else {
                            self.tr.tr("lessons-start")
                        };
                        if ui.button(go).clicked() {
                            chosen = Some((index, false));
                        }
                        if progress.step > 0 && ui.button(self.tr.tr("lessons-again")).clicked() {
                            chosen = Some((index, true));
                        }
                    });
                    ui.add_space(6.0);
                }
            });
        self.lessons_open = open;
        if let Some((index, again)) = chosen {
            self.start_lesson(index, again);
        }
    }
}
