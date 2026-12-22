//! Smooth bodies (plan phase 16): the card that edits the cage of a
//! subdivision body, and the cage drawn over the view.

use eframe::egui;
use serde_json::{Value, json};
use shapeit_document::commands::body_id;
use shapeit_document::model::StepId;
use shapeit_document::subd::cage_of;
use shapeit_render::glam::DVec3;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::picking::View;
use crate::show_ui::{caption, card, title};

pub(crate) struct SubdUi {
    pub(crate) open: bool,
    size: [f64; 3],
    distance: f64,
    offset: [f64; 3],
    factor: f64,
    axis: usize,
    pub(crate) mirror: bool,
}

impl Default for SubdUi {
    fn default() -> Self {
        SubdUi {
            open: false,
            size: [40.0; 3],
            distance: 15.0,
            offset: [0.0, 0.0, 10.0],
            factor: 0.7,
            axis: 0,
            mirror: false,
        }
    }
}

const AXES: [&str; 3] = ["x", "y", "z"];

impl ShapeItApp {
    /// Runs a `subd.*` command and lets go of the picked faces, which the
    /// new surface numbers anew.
    pub(crate) fn subd_step(&mut self, name: &str, args: Value) {
        let label = self.tr.tr("subd-title");
        match self.checked_step(name, &args, &label) {
            Ok(()) => self.workspace.parts.clear(),
            Err(why) => {
                let text = self.tr.tr_args("make-failed-why", &[("why", &why)]);
                self.notices.push(text);
            }
        }
    }

    /// The smooth body being edited: the one of the picked face, or the
    /// selected one.
    fn smooth_body(&self) -> Option<StepId> {
        let picked = self.workspace.parts.first().map(|p| p.0);
        picked
            .or_else(|| self.workspace.selection.first().copied())
            .filter(|id| cage_of(self.workspace.document(), *id).is_some())
    }

    /// The edges of the cage over the view, the sharp ones heavier.
    fn draw_cage(&self, ctx: &egui::Context, viewport: egui::Rect, palette: &Palette) {
        let Some(id) = self.smooth_body() else { return };
        let Some(cage) = cage_of(self.workspace.document(), id) else {
            return;
        };
        let view = View {
            camera: &self.viewport.camera,
            width: f64::from(viewport.width()),
            height: f64::from(viewport.height()),
        };
        let at = |i: u32| {
            let p = DVec3::from(*cage.points.get(i as usize)?);
            let s = view.project(p)?;
            Some(viewport.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::unique("subd-cage"),
            ))
            .with_clip_rect(viewport);
        for face in &cage.faces {
            for (k, a) in face.iter().enumerate() {
                let b = face[(k + 1) % face.len()];
                if let (Some(p), Some(q)) = (at(*a), at(b)) {
                    let sharp = cage.creases.contains(&(*a.min(&b), *a.max(&b)));
                    let stroke = if sharp {
                        egui::Stroke::new(2.0, palette.warning)
                    } else {
                        egui::Stroke::new(1.0, palette.accent)
                    };
                    painter.line_segment([p, q], stroke);
                    painter.circle_filled(p, 2.5, palette.accent);
                }
            }
        }
    }

    pub(crate) fn subd_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.subd.open {
            return;
        }
        let palette = self.palette(ctx);
        self.draw_cage(ctx, viewport, &palette);
        let body = self.smooth_body();
        let faces: Vec<[f64; 3]> = self
            .picked_faces()
            .into_iter()
            .filter(|(b, _)| Some(*b) == body)
            .map(|(_, at)| at)
            .collect();
        let tr = &self.tr;
        let ui_state = &mut self.subd;
        let mut ask: Option<(&str, Value)> = None;
        card(ctx, "subd", viewport, 300.0, &palette, |ui| {
            ui.horizontal(|ui| {
                title(ui, tr.tr("subd-title"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr.tr("show-done")).clicked() {
                        ui_state.open = false;
                    }
                });
            });
            let numbers = |ui: &mut egui::Ui, name: String, values: &mut [f64]| {
                ui.horizontal(|ui| {
                    let label = ui.label(name).id;
                    for v in values {
                        ui.add(egui::DragValue::new(v).speed(0.5))
                            .labelled_by(label);
                    }
                });
            };
            numbers(ui, tr.tr("subd-size"), &mut ui_state.size);
            ui.horizontal(|ui| {
                for (shape, key) in [
                    ("box", tr.tr("subd-box")),
                    ("cylinder", tr.tr("subd-cylinder")),
                ] {
                    if ui.button(key).clicked() {
                        ask = Some(("subd.new", json!({"shape": shape, "size": ui_state.size})));
                    }
                }
            });
            ui.separator();
            let (Some(body), Some(at)) = (body, faces.first()) else {
                caption(ui, &palette, tr.tr("subd-pick"));
                return;
            };
            let id = body_id(body);
            let on = |mut args: Value| {
                args["body"] = json!(id);
                args["at"] = json!(at);
                args
            };
            ui.checkbox(&mut ui_state.mirror, tr.tr("subd-mirror"));
            let mirror = ui_state.mirror;
            numbers(
                ui,
                tr.tr("subd-distance"),
                std::slice::from_mut(&mut ui_state.distance),
            );
            if ui.button(tr.tr("subd-extrude")).clicked() {
                let args = json!({"distance": ui_state.distance, "mirror": mirror});
                ask = Some(("subd.extrude", on(args)));
            }
            numbers(ui, tr.tr("subd-offset"), &mut ui_state.offset);
            if ui.button(tr.tr("subd-move")).clicked() {
                let args = json!({"offset": ui_state.offset, "mirror": mirror});
                ask = Some(("subd.move", on(args)));
            }
            numbers(
                ui,
                tr.tr("subd-factor"),
                std::slice::from_mut(&mut ui_state.factor),
            );
            if ui.button(tr.tr("subd-scale")).clicked() {
                let args = json!({"factor": ui_state.factor, "mirror": mirror});
                ask = Some(("subd.scale", on(args)));
            }
            ui.horizontal(|ui| {
                ui.label(tr.tr("subd-axis"));
                for (i, name) in AXES.iter().enumerate() {
                    ui.selectable_value(&mut ui_state.axis, i, name.to_uppercase());
                }
                if ui.button(tr.tr("subd-loop")).clicked() {
                    let args = json!({"axis": AXES[ui_state.axis.min(2)]});
                    ask = Some(("subd.loop", on(args)));
                }
            });
            ui.horizontal(|ui| {
                for (sharp, text) in [(true, tr.tr("subd-sharp")), (false, tr.tr("subd-smooth"))] {
                    if ui.button(text).clicked() {
                        let args = json!({"sharp": sharp, "mirror": mirror});
                        ask = Some(("subd.crease", on(args)));
                    }
                }
            });
            ui.add_enabled_ui(faces.len() == 2, |ui| {
                if ui.button(tr.tr("subd-bridge")).clicked() {
                    ask = Some(("subd.bridge", on(json!({"to": faces.get(1)}))));
                }
            });
            caption(ui, &palette, tr.tr("subd-mesh"));
        });
        if let Some((name, args)) = ask {
            self.subd_step(name, args);
        }
    }
}
