//! The strength card (plan phase 17): hold and load faces, see how the
//! part bears it, and let the program take the idle material away.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;
use egui::RichText;
use shapeit_document::commands::Part;
use shapeit_document::model::StepId;
use shapeit_document::strength::{analyse, deck, face_region, optimise, result_step};
use shapeit_topopt::{Load, Material, Optimised, Region, Stress, Study, read_dat};

use crate::ShapeItApp;
use crate::show_ui::{caption, card, title};

enum Answer {
    Stress(Stress),
    Shape(Box<Optimised>),
}

/// An answer, and the body, study and state of the model it is for.
struct Done {
    body: StepId,
    study: Study,
    revision: u64,
    result: Result<Answer, String>,
}

pub(crate) struct StrengthUi {
    pub(crate) open: bool,
    study: Option<Study>,
    force: [f64; 3],
    done: Option<Done>,
    running: Option<Receiver<Done>>,
    cancel: Arc<AtomicBool>,
    rounds: Arc<AtomicUsize>,
    /// Whether the stress is painted on the part.
    map: bool,
    /// Counts the answers, so the view tells a new one from the last.
    runs: u64,
}

impl Default for StrengthUi {
    fn default() -> Self {
        StrengthUi {
            open: false,
            study: None,
            force: [0.0, 0.0, -100.0],
            done: None,
            running: None,
            cancel: Arc::default(),
            rounds: Arc::default(),
            map: true,
            runs: 0,
        }
    }
}

enum Ask {
    Hold,
    Load,
    Keep,
    Check,
    Optimise,
    Add,
    Deck,
    Calculix,
}

const MATERIALS: [(Material, &str); 3] = [
    (Material::PLA, "PLA"),
    (Material::ALUMINIUM, "Al"),
    (Material::STEEL, "Steel"),
];

fn stress_lines(tr: &shapeit_i18n::Localizer, ui: &mut egui::Ui, s: &Stress) {
    ui.label(tr.tr_args(
        "strength-answer",
        &[
            ("deflection", &format!("{:.3}", s.deflection)),
            ("stress", &format!("{:.1}", s.stress)),
            ("safety", &format!("{:.1}", s.safety.min(999.0))),
            ("volume", &format!("{:.1}", s.volume / 1000.0)),
        ],
    ));
}

/// The bar that says which colour is how much stress.
fn scale(ui: &mut egui::Ui, palette: &shapeit_ui_kit::Palette, peak: f64) {
    let width = ui.available_width().min(260.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::hover());
    let steps = 48_u8;
    for i in 0..steps {
        let t = f32::from(i) / f32::from(steps);
        let left = rect.left() + rect.width() * t;
        let part = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2(rect.width() / f32::from(steps) + 0.5, rect.height()),
        );
        ui.painter()
            .rect_filled(part, 0.0, shapeit_ui_kit::heat_colour(t));
    }
    ui.horizontal(|ui| {
        caption(ui, palette, "0".to_owned());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            caption(ui, palette, format!("{peak:.1} MPa"));
        });
    });
}

impl ShapeItApp {
    /// Puts the stress of the answer on screen onto its body, while that
    /// answer still holds.
    pub(crate) fn show_heat(&mut self) {
        let revision = self.workspace.editor.revision();
        let state = &self.strength;
        self.workspace.heat = state
            .done
            .as_ref()
            .filter(|d| {
                state.map && d.revision == revision && state.study.as_ref() == Some(&d.study)
            })
            .and_then(|d| match &d.result {
                Ok(Answer::Stress(s)) => Some(crate::document::Heat {
                    body: d.body,
                    field: s.field.clone(),
                    peak: s.stress,
                    run: state.runs,
                }),
                _ => None,
            });
    }

    /// The body studied: that of the picked faces, the selected one, or
    /// the only one.
    fn studied_body(&self) -> Option<StepId> {
        let bodies = &self.workspace.built.bodies;
        self.workspace
            .parts
            .first()
            .map(|p| p.0)
            .or_else(|| self.workspace.selection.first().copied())
            .or_else(|| (bodies.len() == 1).then(|| bodies.keys().copied().next())?)
    }

    fn picked_regions(&self) -> Vec<Region> {
        self.workspace
            .parts
            .iter()
            .filter_map(|(body, part)| {
                let Part::Face(face) = part else { return None };
                face_region(self.workspace.built.bodies.get(body)?, *face)
            })
            .collect()
    }

    fn mark_faces(&mut self, ask: &Ask) {
        let regions = self.picked_regions();
        if regions.is_empty() {
            self.notices.push(self.tr.tr("strength-pick"));
            return;
        }
        let force = self.strength.force;
        let Some(study) = &mut self.strength.study else {
            return;
        };
        match ask {
            Ask::Hold => study.fixed.extend(regions),
            Ask::Keep => study.keep.extend(regions),
            _ => {
                // One force, shared by the picked faces.
                let n = regions.len() as f64;
                study.loads.extend(regions.into_iter().map(|at| Load {
                    at,
                    force: force.map(|f| f / n),
                }));
            }
        }
        self.workspace.parts.clear();
    }

    /// Starts a check or an optimisation in the background.
    pub(crate) fn run_strength(&mut self, ctx: &egui::Context, shape: bool) {
        let (Some(body), Some(study)) = (self.studied_body(), self.strength.study.clone()) else {
            self.notices.push(self.tr.tr("strength-needs-body"));
            return;
        };
        let kept = self.workspace.document().study.as_ref();
        if kept != Some(&study) && !self.workspace.read_only {
            let study = study.clone();
            let label = self.tr.tr("strength-title");
            self.workspace.change(&label, |d| d.study = Some(study));
        }
        let bodies = self.workspace.built.bodies.clone();
        let revision = self.workspace.editor.revision();
        let (send, receive) = channel();
        let ctx = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let rounds = Arc::new(AtomicUsize::new(0));
        self.strength.cancel = cancel.clone();
        self.strength.rounds = rounds.clone();
        std::thread::spawn(move || {
            let result = if shape {
                optimise(&bodies, body, &study, &mut |n| {
                    rounds.store(n, Ordering::Relaxed);
                    ctx.request_repaint();
                    !cancel.load(Ordering::Relaxed)
                })
                .map(|made| Answer::Shape(Box::new(made)))
            } else {
                analyse(&bodies, body, &study).map(Answer::Stress)
            };
            // Nobody waits any more when the window has closed.
            let _ = send.send(Done {
                body,
                study,
                revision,
                result,
            });
            ctx.request_repaint();
        });
        self.strength.running = Some(receive);
        self.strength.runs += 1;
    }

    /// The optimised shape as a new body; the studied one is hidden.
    pub(crate) fn add_optimised(&mut self) {
        if self.refuse_read_only() {
            return;
        }
        let Some(done) = &self.strength.done else {
            return;
        };
        let Ok(Answer::Shape(made)) = &done.result else {
            return;
        };
        let body = done.body;
        match result_step(made, &self.tr.tr("strength-result-name")) {
            Ok(operation) => {
                let label = self.tr.tr("strength-title");
                self.workspace.change(&label, |d| {
                    d.push(operation);
                });
                self.workspace.editor.look_mut(body).hidden = true;
                self.workspace.parts.clear();
                self.workspace.selection.clear();
                self.strength.done = None;
            }
            Err(why) => {
                let text = self.tr.tr_args("make-failed-why", &[("why", &why)]);
                self.notices.push(text);
            }
        }
    }

    pub(crate) fn save_deck(&mut self, path: &Path) {
        let (Some(body), Some(study)) = (self.studied_body(), self.strength.study.clone()) else {
            return;
        };
        let written = deck(&self.workspace.built.bodies, body, &study)
            .and_then(|text| std::fs::write(path, text).map_err(|e| e.to_string()));
        let message = match written {
            Ok(()) => self
                .tr
                .tr_args("assembly-written", &[("file", &path.display().to_string())]),
            Err(why) => self.tr.tr_args("make-failed-why", &[("why", &why)]),
        };
        self.notices.push(message);
    }

    /// Solves the study with the CalculiX program the user points at.
    fn run_calculix(&mut self, program: &Path) {
        let (Some(body), Some(study)) = (self.studied_body(), self.strength.study.clone()) else {
            return;
        };
        let folder = std::env::temp_dir().join(format!("shapeit-ccx-{}", std::process::id()));
        let answer = deck(&self.workspace.built.bodies, body, &study).and_then(|text| {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            std::fs::write(folder.join("job.inp"), text).map_err(|e| e.to_string())?;
            let run = std::process::Command::new(program)
                .args(["-i", "job"])
                .current_dir(&folder)
                .output()
                .map_err(|e| e.to_string())?;
            if !run.status.success() {
                return Err(format!("CalculiX: {}", run.status));
            }
            let text =
                std::fs::read_to_string(folder.join("job.dat")).map_err(|e| e.to_string())?;
            read_dat(&text)
        });
        // Only the files made here.
        let _ = std::fs::remove_dir_all(&folder);
        let message = match answer {
            Ok((deflection, stress)) => self.tr.tr_args(
                "strength-calculix-answer",
                &[
                    ("deflection", &format!("{deflection:.3}")),
                    ("stress", &format!("{stress:.1}")),
                ],
            ),
            Err(why) => self.tr.tr_args("make-failed-why", &[("why", &why)]),
        };
        self.notices.push(message);
    }

    pub(crate) fn strength_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if let Some(receive) = &self.strength.running
            && let Ok(done) = receive.try_recv()
        {
            self.strength.done = Some(done);
            self.strength.running = None;
        }
        if !self.strength.open {
            self.strength.study = None;
            self.workspace.heat = None;
            return;
        }
        if self.strength.study.is_none() {
            let study = self.workspace.document().study.clone();
            self.strength.study = Some(study.unwrap_or_default());
        }
        let palette = self.palette(ctx);
        let body = self.studied_body();
        let revision = self.workspace.editor.revision();
        let tr = &self.tr;
        let state = &mut self.strength;
        let Some(study) = &mut state.study else {
            return;
        };
        let mut ask = None;
        card(ctx, "strength", viewport, 320.0, &palette, |ui| {
            ui.horizontal(|ui| {
                title(ui, tr.tr("strength-title"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr.tr("show-done")).clicked() {
                        state.open = false;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .max_height(viewport.height() - 90.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr.tr("strength-material"));
                        for (material, name) in MATERIALS {
                            ui.selectable_value(&mut study.material, material, name);
                        }
                    });
                    ui.horizontal(|ui| {
                        let label = ui.label(tr.tr("strength-cell")).id;
                        ui.add(
                            egui::DragValue::new(&mut study.cell)
                                .range(0.0..=100.0)
                                .speed(0.1),
                        )
                        .labelled_by(label);
                    });
                    caption(ui, &palette, tr.tr("strength-pick"));
                    ui.horizontal(|ui| {
                        if ui.button(tr.tr("strength-hold")).clicked() {
                            ask = Some(Ask::Hold);
                        }
                        if ui.button(tr.tr("strength-keep")).clicked() {
                            ask = Some(Ask::Keep);
                        }
                    });
                    ui.horizontal(|ui| {
                        let label = ui.label(tr.tr("strength-force")).id;
                        for v in &mut state.force {
                            ui.add(egui::DragValue::new(v).speed(1.0))
                                .labelled_by(label);
                        }
                    });
                    if ui.button(tr.tr("strength-load")).clicked() {
                        ask = Some(Ask::Load);
                    }
                    ui.horizontal(|ui| {
                        ui.label(tr.tr_args(
                            "strength-marked",
                            &[
                                ("held", &study.fixed.len().to_string()),
                                ("loaded", &study.loads.len().to_string()),
                                ("kept", &study.keep.len().to_string()),
                            ],
                        ));
                        if ui.button(tr.tr("strength-clear")).clicked() {
                            study.fixed.clear();
                            study.loads.clear();
                            study.keep.clear();
                        }
                    });
                    let ready = state.running.is_none() && body.is_some();
                    ui.add_enabled_ui(ready, |ui| {
                        let text = RichText::new(tr.tr("strength-check")).color(palette.on_accent);
                        if ui
                            .add(egui::Button::new(text).fill(palette.accent))
                            .clicked()
                        {
                            ask = Some(Ask::Check);
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new(tr.tr("strength-optimise-title")).strong());
                    ui.horizontal(|ui| {
                        let label = ui.label(tr.tr("strength-fraction")).id;
                        let mut percent = study.fraction * 100.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut percent)
                                    .range(5.0..=90.0)
                                    .suffix(" %"),
                            )
                            .labelled_by(label)
                            .changed()
                        {
                            study.fraction = percent / 100.0;
                        }
                    });
                    for (value, key) in [
                        (&mut study.symmetry, tr.tr("strength-symmetry")),
                        (&mut study.extrude, tr.tr("strength-extrude")),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(key);
                            ui.selectable_value(value, None, "—");
                            for (i, name) in ["X", "Y", "Z"].iter().enumerate() {
                                ui.selectable_value(value, Some(i), *name);
                            }
                        });
                    }
                    ui.add_enabled_ui(ready, |ui| {
                        if ui.button(tr.tr("strength-optimise")).clicked() {
                            ask = Some(Ask::Optimise);
                        }
                    });

                    if state.running.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            let n = state.rounds.load(Ordering::Relaxed).to_string();
                            ui.label(tr.tr_args("strength-running", &[("n", &n)]));
                            if ui.button(tr.tr("strength-stop")).clicked() {
                                state.cancel.store(true, Ordering::Relaxed);
                            }
                        });
                    } else if let Some(done) = &state.done {
                        ui.separator();
                        if done.revision != revision || done.study != *study {
                            caption(ui, &palette, tr.tr("strength-stale"));
                        } else {
                            match &done.result {
                                Err(why) => {
                                    ui.colored_label(palette.danger, why);
                                }
                                Ok(Answer::Stress(s)) => {
                                    stress_lines(tr, ui, s);
                                    ui.checkbox(&mut state.map, tr.tr("strength-map"));
                                    if state.map {
                                        scale(ui, &palette, s.stress);
                                    }
                                    if s.safety < 1.0 {
                                        ui.colored_label(palette.danger, tr.tr("strength-breaks"));
                                    }
                                }
                                Ok(Answer::Shape(made)) => {
                                    ui.label(tr.tr("strength-before"));
                                    stress_lines(tr, ui, &made.before);
                                    ui.label(tr.tr("strength-after"));
                                    stress_lines(tr, ui, &made.after);
                                    if ui.button(tr.tr("strength-add")).clicked() {
                                        ask = Some(Ask::Add);
                                    }
                                }
                            }
                        }
                    }
                    ui.separator();
                    ui.add_enabled_ui(body.is_some(), |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(tr.tr("strength-deck")).clicked() {
                                ask = Some(Ask::Deck);
                            }
                            if ui.button(tr.tr("strength-calculix")).clicked() {
                                ask = Some(Ask::Calculix);
                            }
                        });
                    });
                    caption(ui, &palette, tr.tr("strength-estimate"));
                });
        });
        match ask {
            Some(ref a @ (Ask::Hold | Ask::Load | Ask::Keep)) => self.mark_faces(a),
            Some(Ask::Check) => self.run_strength(ctx, false),
            Some(Ask::Optimise) => self.run_strength(ctx, true),
            Some(Ask::Add) => self.add_optimised(),
            Some(Ask::Deck) => {
                let picked = rfd::FileDialog::new()
                    .add_filter("CalculiX", &["inp"])
                    .set_file_name("study.inp")
                    .save_file();
                if let Some(path) = picked {
                    self.save_deck(&path);
                }
            }
            Some(Ask::Calculix) => {
                if let Some(program) = rfd::FileDialog::new().set_title("ccx").pick_file() {
                    self.run_calculix(&program);
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
impl StrengthUi {
    pub(crate) fn busy(&self) -> bool {
        self.running.is_some()
    }
}
