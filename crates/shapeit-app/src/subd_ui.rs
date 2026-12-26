//! Smooth bodies (plan phase 16): the card that edits the cage of a
//! subdivision body, and the cage drawn over the view.

use eframe::egui;
use serde_json::{Value, json};
use shapeit_document::commands::body_id;
use shapeit_document::model::StepId;
use shapeit_document::subd::cage_of;
use shapeit_render::glam::{DVec2, DVec3};
use shapeit_subd::Cage;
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
    /// The point or edge of the cage taken with the mouse.
    pub(crate) picked: Option<Grip>,
    nudge: [f64; 3],
    /// Where the drag of a grip began.
    grabbed: egui::Pos2,
}

/// A part of the cage the mouse can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grip {
    Point(u32),
    Edge(u32, u32),
}

impl Grip {
    fn points(self) -> Vec<u32> {
        match self {
            Grip::Point(a) => vec![a],
            Grip::Edge(a, b) => vec![a, b],
        }
    }

    /// Where it is: the point, or the middle of the edge.
    fn at(self, cage: &Cage) -> Option<[f64; 3]> {
        let points = self.points();
        let mut sum = [0.0; 3];
        for i in &points {
            let p = cage.points.get(*i as usize)?;
            for k in 0..3 {
                sum[k] += p[k] / points.len() as f64;
            }
        }
        Some(sum)
    }

    fn commands(self) -> &'static str {
        match self {
            Grip::Point(_) => "subd.move_point",
            Grip::Edge(..) => "subd.move_edge",
        }
    }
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
            picked: None,
            nudge: [0.0, 0.0, 10.0],
            grabbed: egui::Pos2::ZERO,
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

    /// Takes the points and edges of the cage with the mouse: a click picks
    /// one, a drag moves it across the view. Returns the cage as it would be
    /// while dragging, and the command to run once it is let go.
    fn grip_cage(
        &mut self,
        ctx: &egui::Context,
        viewport: egui::Rect,
    ) -> Option<(Cage, Option<(&'static str, Value)>)> {
        let id = self.smooth_body()?;
        let cage = cage_of(self.workspace.document(), id)?.clone();
        let view = View {
            camera: &self.viewport.camera,
            width: f64::from(viewport.width()),
            height: f64::from(viewport.height()),
        };
        let screen = |p: [f64; 3]| {
            let s = view.project(DVec3::from(p))?;
            Some(viewport.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        // Points come after edges, so a point wins where they are close.
        let grips = cage
            .edges()
            .into_iter()
            .map(|(a, b)| Grip::Edge(a, b))
            .chain((0..cage.points.len() as u32).map(Grip::Point));
        let mut shown = cage.clone();
        let mut ask = None;
        let mirror = self.subd.mirror;
        for (n, grip) in grips.enumerate() {
            let Some(at) = grip.at(&cage) else { continue };
            let Some(place) = screen(at) else { continue };
            if !viewport.shrink(8.0).contains(place) {
                continue;
            }
            let name = match grip {
                Grip::Point(a) => self
                    .tr
                    .tr_args("subd-point", &[("n", &(a + 1).to_string())]),
                Grip::Edge(a, b) => self.tr.tr_args(
                    "subd-edge",
                    &[("a", &(a + 1).to_string()), ("b", &(b + 1).to_string())],
                ),
            };
            let area = egui::Area::new(egui::Id::unique(("subd-grip", n)))
                .order(egui::Order::Background)
                .fixed_pos(place - egui::vec2(7.0, 7.0))
                .constrain(false);
            let response = area
                .show(ctx, |ui| {
                    let (_, response) = ui
                        .allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click_and_drag());
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    response
                })
                .inner;
            if response.hovered() || response.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            if response.clicked() || response.drag_started() {
                self.subd.picked = Some(grip);
            }
            if response.drag_started() {
                self.subd.grabbed = ctx.input(|i| i.pointer.press_origin()).unwrap_or(place);
            }
            if !(response.dragged() || response.drag_stopped()) {
                continue;
            }
            let Some(pointer) = response.interact_pointer_pos() else {
                continue;
            };
            let drag = pointer - self.subd.grabbed;
            // Across the plane that faces the eye through the grip.
            let centre = (place + drag) - viewport.center();
            let (origin, way) = view.ray_of(DVec2::new(f64::from(centre.x), f64::from(centre.y)));
            let facing = view.ray_of(DVec2::ZERO).1;
            let along = way.dot(facing);
            if along.abs() < 1e-9 {
                continue;
            }
            let hit = origin + way * ((DVec3::from(at) - origin).dot(facing) / along);
            let offset = (hit - DVec3::from(at)).to_array();
            let mut moved = cage.clone();
            if moved.move_points(&grip.points(), offset, mirror).is_ok() {
                shown = moved;
            }
            if response.drag_stopped() && drag.length() > 2.0 {
                let args = json!({
                    "body": body_id(id), "at": at, "offset": offset, "mirror": mirror
                });
                ask = Some((grip.commands(), args));
            }
        }
        Some((shown, ask))
    }

    /// The edges of the cage over the view, the sharp ones heavier.
    fn draw_cage(&self, ctx: &egui::Context, viewport: egui::Rect, palette: &Palette, cage: &Cage) {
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
                    let edge = Grip::Edge(*a.min(&b), *a.max(&b));
                    let stroke = if self.subd.picked == Some(edge) {
                        egui::Stroke::new(3.5, palette.success)
                    } else {
                        stroke
                    };
                    painter.line_segment([p, q], stroke);
                    if self.subd.picked == Some(Grip::Point(*a)) {
                        painter.circle_filled(p, 6.0, palette.success);
                    } else {
                        painter.circle_filled(p, 3.5, palette.accent);
                    }
                }
            }
        }
    }

    pub(crate) fn subd_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.subd.open {
            return;
        }
        let palette = self.palette(ctx);
        if let Some((cage, moved)) = self.grip_cage(ctx, viewport) {
            self.draw_cage(ctx, viewport, &palette, &cage);
            if let Some((name, args)) = moved {
                self.subd_step(name, args);
            }
        }
        let body = self.smooth_body();
        // A grip of another or a changed cage is let go.
        let taken = body
            .and_then(|b| cage_of(self.workspace.document(), b))
            .zip(self.subd.picked)
            .and_then(|(cage, grip)| {
                let there = match grip {
                    Grip::Point(a) => (a as usize) < cage.points.len(),
                    Grip::Edge(a, b) => cage.edges().contains(&(a, b)),
                };
                there.then(|| grip.at(cage)).flatten().map(|at| (grip, at))
            });
        if taken.is_none() {
            self.subd.picked = None;
        }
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
            if let (Some(body), Some((grip, at))) = (body, taken) {
                ui.separator();
                ui.checkbox(&mut ui_state.mirror, tr.tr("subd-mirror"));
                let mirror = ui_state.mirror;
                let on = |mut args: Value| {
                    args["body"] = json!(body_id(body));
                    args["at"] = json!(at);
                    args["mirror"] = json!(mirror);
                    args
                };
                numbers(ui, tr.tr("subd-offset"), &mut ui_state.nudge);
                let text = match grip {
                    Grip::Point(_) => tr.tr("subd-move-point"),
                    Grip::Edge(..) => tr.tr("subd-move-edge"),
                };
                if ui.button(text).clicked() {
                    ask = Some((grip.commands(), on(json!({"offset": ui_state.nudge}))));
                }
                if matches!(grip, Grip::Edge(..)) {
                    ui.horizontal(|ui| {
                        for (sharp, text) in [
                            (true, tr.tr("subd-edge-sharp")),
                            (false, tr.tr("subd-edge-smooth")),
                        ] {
                            if ui.button(text).clicked() {
                                ask = Some(("subd.crease_edge", on(json!({"sharp": sharp}))));
                            }
                        }
                    });
                }
                if faces.is_empty() {
                    return;
                }
            }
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
            if taken.is_none() {
                ui.checkbox(&mut ui_state.mirror, tr.tr("subd-mirror"));
            }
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
