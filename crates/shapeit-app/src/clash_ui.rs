//! The card of parts that run into one another: the check runs beside the
//! window, and a pair clicked in its list is selected, flown to and has
//! what both parts fill drawn in the view.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use eframe::egui;
use shapeit_core::clash::{Clash, Clashes, clashes};
use shapeit_document::model::StepId;
use shapeit_render::glam::DVec3;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::show_ui::{caption, card, title};

/// More triangles than this are not drawn: the place is seen all the same.
const DRAWN: usize = 6000;

struct Checked {
    /// The state of the model it was checked at.
    revision: u64,
    bodies: Vec<StepId>,
    clashes: Clashes,
    /// Which of what was found is only a screw in its thread.
    joints: Vec<bool>,
}

struct Job {
    revision: u64,
    bodies: Vec<StepId>,
    answer: mpsc::Receiver<(Clashes, Vec<bool>)>,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct ClashUi {
    pub(crate) open: bool,
    checked: Option<Checked>,
    job: Option<Job>,
    /// The pair looked at, as a place in the list.
    chosen: Option<usize>,
}

impl ClashUi {
    fn close(&mut self) {
        if let Some(job) = self.job.take() {
            job.stop.store(true, Ordering::Relaxed);
        }
        self.open = false;
        self.chosen = None;
    }
}

enum Ask {
    Check,
    Look(usize),
    Close,
}

impl ShapeItApp {
    /// Tells one built model from another.
    pub(crate) fn built_key(&self) -> u64 {
        // The model is rebuilt after the document changes, so the key is
        // what was built, not the document's revision alone.
        self.workspace
            .built
            .mass
            .iter()
            .fold(self.workspace.editor.revision(), |key, (id, m)| {
                key.wrapping_mul(31)
                    .wrapping_add(id.0)
                    .wrapping_add(m.volume.to_bits())
            })
    }

    pub(crate) fn open_clashes(&mut self, ctx: &egui::Context) {
        if self.clash.open {
            self.clash.close();
            return;
        }
        // The cards share a corner of the view.
        self.assembly.open = false;
        self.building.open = false;
        self.machining.open = false;
        self.subd.open = false;
        self.strength.open = false;
        self.clash.open = true;
        let revision = self.built_key();
        if (self.clash.checked.as_ref()).is_none_or(|c| c.revision != revision) {
            self.check_clashes(ctx);
        }
    }

    /// Checks the parts that are shown.
    fn check_clashes(&mut self, ctx: &egui::Context) {
        if let Some(job) = self.clash.job.take() {
            job.stop.store(true, Ordering::Relaxed);
        }
        let looks = &self.workspace.document().looks;
        let shown: BTreeMap<StepId, _> = (self.workspace.built.bodies.iter())
            .filter(|(id, _)| {
                !looks.get(id).is_some_and(|l| l.hidden) && !self.workspace.left_out(**id)
            })
            .map(|(id, body)| (*id, body.clone()))
            .collect();
        let revision = self.built_key();
        let bodies: Vec<StepId> = shown.keys().copied().collect();
        let (send, answer) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, waker) = (stop.clone(), ctx.clone());
        let (document, order) = (self.workspace.document().clone(), bodies.clone());
        std::thread::spawn(move || {
            let list: Vec<_> = shown.values().collect();
            let found = clashes(&list, || !stopped.load(Ordering::Relaxed));
            let joints = shapeit_document::threads::joints(&document, &order, &found.found);
            // The window may be gone by now.
            let _ = send.send((found, joints));
            waker.request_repaint();
        });
        self.clash.checked = None;
        self.clash.chosen = None;
        self.clash.job = Some(Job {
            revision,
            bodies,
            answer,
            stop,
        });
    }

    pub(crate) fn clash_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.clash.open {
            return;
        }
        // Another card has taken the corner.
        if self.assembly.open
            || self.building.open
            || self.machining.open
            || self.subd.open
            || self.strength.open
        {
            self.clash.close();
            return;
        }
        if let Some(job) = &self.clash.job {
            match job.answer.try_recv() {
                Ok((clashes, joints)) => {
                    let checked = Checked {
                        revision: job.revision,
                        bodies: job.bodies.clone(),
                        clashes,
                        joints,
                    };
                    self.clash.checked = Some(checked);
                    self.clash.job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.clash.job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let palette = self.palette(ctx);
        let fresh = (self.clash.checked.as_ref()).is_some_and(|c| c.revision == self.built_key());
        self.draw_clash(ctx, viewport, &palette, fresh);
        match self.clash_contents(ctx, viewport, &palette, fresh) {
            Some(Ask::Check) => self.check_clashes(ctx),
            Some(Ask::Look(k)) => self.look_at_clash(k),
            Some(Ask::Close) => self.clash.close(),
            None => {}
        }
    }

    fn clash_contents(
        &self,
        ctx: &egui::Context,
        viewport: egui::Rect,
        palette: &Palette,
        fresh: bool,
    ) -> Option<Ask> {
        let tr = &self.tr;
        let document = self.workspace.document();
        let mut ask = None;
        card(ctx, "clashes", viewport, 340.0, palette, |ui| {
            ui.horizontal(|ui| {
                title(ui, tr.tr("clash-title"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr.tr("show-done")).clicked() {
                        ask = Some(Ask::Close);
                    }
                });
            });
            if let Some(job) = &self.clash.job {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let count = job.bodies.len().to_string();
                    caption(
                        ui,
                        palette,
                        tr.tr_args("clash-working", &[("count", &count)]),
                    );
                });
                return;
            }
            if let Some(checked) = &self.clash.checked {
                let name = |k: usize| {
                    (checked.bodies.get(k))
                        .map(|id| crate::objects_ui::name(tr, document, *id))
                        .unwrap_or_default()
                };
                let found = &checked.clashes.found;
                if !fresh {
                    caption(ui, palette, tr.tr("clash-stale"));
                }
                let joint = |k: usize| checked.joints.get(k).copied().unwrap_or(false);
                let joints = checked.joints.iter().filter(|j| **j).count();
                let real = found.len() - joints;
                if real == 0 {
                    let count = checked.bodies.len().to_string();
                    ui.label(tr.tr_args("clash-none", &[("count", &count)]));
                } else {
                    caption(
                        ui,
                        palette,
                        tr.tr_args("clash-found", &[("count", &real.to_string())]),
                    );
                }
                let mut row = |ui: &mut egui::Ui, k: usize| {
                    let clash = &found[k];
                    let sizes = tr.tr_args(
                        "clash-sizes",
                        &[
                            ("volume", &format!("{:.1}", clash.volume)),
                            ("depth", &format!("{:.2}", clash.depth)),
                        ],
                    );
                    let text = format!("{} – {}\n{sizes}", name(clash.a), name(clash.b));
                    let row = egui::Button::selectable(self.clash.chosen == Some(k), text)
                        .wrap()
                        .min_size(egui::vec2(ui.available_width(), 0.0));
                    if ui.add_enabled(fresh, row).clicked() {
                        ask = Some(Ask::Look(k));
                    }
                };
                egui::ScrollArea::vertical()
                    .max_height((viewport.height() - 190.0).max(80.0))
                    .show(ui, |ui| {
                        for k in (0..found.len()).filter(|&k| !joint(k)) {
                            row(ui, k);
                        }
                        if joints > 0 {
                            let label =
                                tr.tr_args("clash-joints", &[("count", &joints.to_string())]);
                            ui.collapsing(label, |ui| {
                                caption(ui, palette, tr.tr("clash-joints-why"));
                                for k in (0..found.len()).filter(|&k| joint(k)) {
                                    row(ui, k);
                                }
                            });
                        }
                        for &(a, b) in &checked.clashes.unsure {
                            caption(
                                ui,
                                palette,
                                tr.tr_args("clash-unsure", &[("a", &name(a)), ("b", &name(b))]),
                            );
                        }
                    });
            }
            ui.separator();
            if ui.button(tr.tr("clash-again")).clicked() {
                ask = Some(Ask::Check);
            }
            caption(ui, palette, tr.tr("clash-shown-only"));
        });
        ask
    }

    /// Selects the two parts and flies to where they run into each other.
    fn look_at_clash(&mut self, k: usize) {
        let Some(checked) = &self.clash.checked else {
            return;
        };
        let Some(clash) = checked.clashes.found.get(k) else {
            return;
        };
        let pair = [clash.a, clash.b].map(|i| checked.bodies.get(i).copied());
        let (lo, hi) = (DVec3::from(clash.min), DVec3::from(clash.max));
        // With some of what is round the place, to tell where it is.
        let half = ((hi - lo).length() * 0.8).max(12.0) / 3f64.sqrt();
        let middle = (lo + hi) / 2.0;
        self.workspace.select(pair[0], false);
        self.workspace.select(pair[1], true);
        self.viewport.frame_all(Some((
            middle - DVec3::splat(half),
            middle + DVec3::splat(half),
        )));
        self.clash.chosen = Some(k);
    }

    /// What the chosen pair both fill, over everything that hides it.
    fn draw_clash(
        &self,
        ctx: &egui::Context,
        viewport: egui::Rect,
        palette: &Palette,
        fresh: bool,
    ) {
        let Some(clash) = self.chosen_clash().filter(|_| fresh) else {
            return;
        };
        let Some((rect, _)) = self.viewport.last else {
            return;
        };
        let project = self
            .viewport
            .camera
            .projector(f64::from(rect.width()), f64::from(rect.height()));
        let screen = |p: [f64; 3]| {
            project(DVec3::from(p)).map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::unique("clash"),
            ))
            .with_clip_rect(viewport);
        let colour = palette.danger.gamma_multiply(0.35);
        let mut mesh = egui::Mesh::default();
        for t in clash.triangles.iter().take(DRAWN) {
            let [Some(a), Some(b), Some(c)] = t.map(screen) else {
                continue;
            };
            let base = mesh.vertices.len() as u32;
            for p in [a, b, c] {
                mesh.colored_vertex(p, colour);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
        painter.add(mesh);
        // A small one would not be seen from afar: a ring points at it.
        let middle = [0, 1, 2].map(|i| (clash.min[i] + clash.max[i]) / 2.0);
        if let Some(at) = screen(middle) {
            let reach = [clash.min, clash.max]
                .into_iter()
                .filter_map(screen)
                .map(|p| p.distance(at))
                .fold(0.0_f32, f32::max);
            painter.circle_stroke(
                at,
                (reach + 8.0).max(14.0),
                egui::Stroke::new(2.0, palette.danger),
            );
        }
    }

    fn chosen_clash(&self) -> Option<&Clash> {
        (self.clash.checked.as_ref()?.clashes.found).get(self.clash.chosen?)
    }
}
