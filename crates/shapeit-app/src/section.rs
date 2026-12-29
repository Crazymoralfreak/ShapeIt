//! Looking inside: a plane that cuts the bodies open, and showing only what
//! is picked, or everything else seen through.

use std::collections::BTreeSet;

use eframe::egui;
use shapeit_commands::CommandId;
use shapeit_document::StepId;
use shapeit_render::glam::{DVec2, DVec3};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::picking::View;

/// The cutting plane: what lies where `point · normal > offset` is not
/// shown and not picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub normal: DVec3,
    pub offset: f64,
}

impl Cut {
    pub fn hides(&self, point: DVec3) -> bool {
        point.dot(self.normal) > self.offset + 1e-9
    }

    /// Across `axis` (0 X, 1 Y, 2 Z) through `middle`.
    pub fn across(axis: usize, middle: DVec3) -> Self {
        let normal = [DVec3::X, DVec3::Y, DVec3::Z][axis.min(2)];
        Self {
            normal,
            offset: middle.dot(normal),
        }
    }

    /// The same plane keeping the other side.
    pub fn flipped(self) -> Self {
        Self {
            normal: -self.normal,
            offset: -self.offset,
        }
    }

    /// The plane turned so that the side it leaves out is the one toward
    /// the eye: the cut faces whoever looks.
    pub fn toward(self, eye: DVec3, middle: DVec3) -> Self {
        if (eye - middle).dot(self.normal) < 0.0 {
            self.flipped()
        } else {
            self
        }
    }

    /// The axis the plane stands across, if it is one of the three.
    pub fn axis(&self) -> Option<usize> {
        let a = self.normal.abs().to_array();
        (0..3).find(|&i| a[i] > 1.0 - 1e-9)
    }

    /// Where the plane stands along its axis, as typed by a person: the
    /// coordinate itself, whichever side is kept.
    pub fn position(&self) -> f64 {
        match self.axis() {
            Some(i) => self.offset / self.normal[i],
            None => self.offset,
        }
    }

    pub fn moved_to(self, position: f64) -> Self {
        let sign = self.axis().map_or(1.0, |i| self.normal[i]);
        Self {
            offset: position * sign,
            ..self
        }
    }
}

/// Some bodies singled out: the others are hidden, or seen through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Isolation {
    pub keep: BTreeSet<StepId>,
    pub ghost: bool,
    /// The singled out are seen through themselves: to look at what is
    /// inside them.
    pub glass: bool,
}

/// The length of the arrow that carries the plane, in points.
const ARROW: f32 = 70.0;

fn axis_key(axis: usize) -> &'static str {
    match axis {
        0 => "section-x",
        1 => "section-y",
        _ => "section-z",
    }
}

/// The way a face's triangles look, all of them together.
fn face_normal(mesh: &shapeit_core::Mesh, face: usize) -> Option<DVec3> {
    mesh.face_members(face)
        .into_iter()
        .filter_map(|m| mesh.faces.get(m))
        .flat_map(|&(start, end)| start..end)
        .filter_map(|t| {
            let c = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
            let p = [0, 1, 2].map(|i| DVec3::from(mesh.positions[c[i] as usize].map(f64::from)));
            Some((p[1] - p[0]).cross(p[2] - p[0]))
        })
        .sum::<DVec3>()
        .try_normalize()
}

impl ShapeItApp {
    /// Turns the view to face the picked face.
    pub(crate) fn look_at_face(&mut self) {
        let normal = self.workspace.parts.first().and_then(|&(body, part)| {
            let shapeit_document::commands::Part::Face(k) = part else {
                return None;
            };
            face_normal(self.workspace.built.meshes.get(&body)?, k)
        });
        match normal {
            Some(n) => self.viewport.look_along(n.to_array()),
            None => self.notices.push(self.tr.tr("normal-to-nothing")),
        }
    }

    /// The middle of what is shown, where a new plane goes through.
    fn middle(&self) -> DVec3 {
        self.workspace
            .bounds()
            .map_or(DVec3::ZERO, |(lo, hi)| (lo + hi) / 2.0)
    }

    /// Cuts the view open, or closes it again. A picked face gives the
    /// plane; otherwise it stands across Y through the middle.
    pub(crate) fn toggle_section(&mut self) {
        self.workspace.section = match self.workspace.section {
            Some(_) => None,
            None => Some(
                self.picked_face_plane()
                    .unwrap_or_else(|| self.cut_across(1)),
            ),
        };
    }

    fn cut_across(&self, axis: usize) -> Cut {
        let middle = self.middle();
        Cut::across(axis, middle).toward(self.viewport.camera.eye(), middle)
    }

    fn picked_face_plane(&self) -> Option<Cut> {
        let &(body, shapeit_document::commands::Part::Face(k)) = self.workspace.parts.first()?
        else {
            return None;
        };
        let mesh = self.workspace.built.meshes.get(&body)?;
        let at = DVec3::from(crate::picking::face_point(mesh, k)?);
        let normal = face_normal(mesh, k)?;
        Some(Cut {
            normal,
            offset: at.dot(normal) - 1e-3,
        })
    }

    /// Shows the picked bodies alone (`ghost`: the others seen through), or
    /// everything again.
    pub(crate) fn isolate(&mut self, ghost: bool) {
        if self
            .workspace
            .isolation
            .as_ref()
            .is_some_and(|i| i.ghost == ghost)
        {
            self.workspace.isolation = None;
            return;
        }
        let keep: BTreeSet<StepId> = match &self.workspace.isolation {
            // From one way of showing to the other: the same bodies.
            Some(now) => now.keep.clone(),
            None => (self.workspace.selection.iter().copied())
                .chain(self.workspace.parts.iter().map(|(b, _)| *b))
                .collect(),
        };
        if keep.is_empty() {
            self.notices.push(self.tr.tr("isolate-nothing"));
            return;
        }
        self.workspace.isolation = Some(Isolation {
            keep,
            ghost,
            glass: false,
        });
    }

    /// The card of the cutting plane and the arrow that carries it, and the
    /// way back from showing only some bodies.
    pub(crate) fn view_cards(
        &mut self,
        ctx: &egui::Context,
        view_rect: egui::Rect,
        palette: &Palette,
    ) {
        // The way out of X-rays stands over the view while they are on.
        if self.workspace.xray {
            let text = self.tr.tr("xray-off");
            egui::Area::new(egui::Id::unique("xray-back"))
                .fixed_pos(view_rect.center_top() + egui::vec2(-60.0, 40.0))
                .show(ctx, |ui| {
                    if ui.button(text).clicked() {
                        self.workspace.xray = false;
                    }
                });
        }
        if self.workspace.isolation.is_some() {
            let text = self.tr.tr("isolate-show-all");
            egui::Area::new(egui::Id::unique("isolation-back"))
                .fixed_pos(view_rect.center_top() + egui::vec2(-70.0, 8.0))
                .show(ctx, |ui| {
                    if ui.button(text).clicked() {
                        self.workspace.isolation = None;
                    }
                });
        }
        let Some(mut cut) = self.workspace.section else {
            return;
        };
        self.section_arrow(ctx, view_rect, palette, &mut cut);
        let mut open = true;
        let mut draw = false;
        egui::Area::new(egui::Id::unique("section-card"))
            .fixed_pos(view_rect.left_top() + egui::vec2(12.0, 12.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(self.tr.tr("section-title"));
                        for axis in 0..3 {
                            let text = self.tr.tr(axis_key(axis));
                            if ui
                                .selectable_label(cut.axis() == Some(axis), text)
                                .clicked()
                            {
                                cut = self.cut_across(axis);
                            }
                        }
                        let mut position = cut.position();
                        let drag = ui.add(egui::DragValue::new(&mut position).speed(0.5));
                        let label = self.tr.tr("section-position");
                        drag.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::SpinButton, true, label.clone())
                        });
                        if drag.changed() {
                            cut = cut.moved_to(position);
                        }
                        if ui.button(self.tr.tr("section-flip")).clicked() {
                            cut = cut.flipped();
                        }
                        draw = ui.button(self.tr.tr("section-sketch")).clicked();
                        if ui.button(self.tr.tr("section-off")).clicked() {
                            open = false;
                        }
                    });
                });
            });
        self.workspace.section = open.then_some(cut);
        if !open {
            self.run_command(ctx, CommandId::Cancel);
        }
        if draw {
            let normal = cut.normal.to_array();
            let origin = (cut.normal * cut.offset).to_array();
            self.start_closed = true;
            self.viewport.placing = None;
            self.open_sketch(&serde_json::json!({ "origin": origin, "normal": normal }));
        }
    }

    /// An arrow from the middle of the plane along its normal; dragging it
    /// carries the plane.
    fn section_arrow(
        &mut self,
        ctx: &egui::Context,
        view_rect: egui::Rect,
        palette: &Palette,
        cut: &mut Cut,
    ) {
        let camera = self.viewport.camera;
        let view = View {
            camera: &camera,
            width: f64::from(view_rect.width()),
            height: f64::from(view_rect.height()),
        };
        let middle = self.middle();
        let base = middle + cut.normal * (cut.offset - middle.dot(cut.normal));
        let screen = |p: DVec3| {
            view.project(p)
                .map(|s| view_rect.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        let (Some(from), Some(ahead)) = (screen(base), screen(base + cut.normal)) else {
            return;
        };
        // Points on screen for a millimetre along the normal.
        let per_mm = ahead - from;
        let direction = if per_mm.length() > 1e-3 {
            per_mm.normalized()
        } else {
            egui::vec2(0.0, -1.0)
        };
        let tip = from + direction * ARROW;
        if !view_rect.contains(tip) {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("section-arrow"),
        ));
        painter.line_segment([from, tip], egui::Stroke::new(3.0, palette.accent));
        let side = egui::vec2(-direction.y, direction.x) * 6.0;
        painter.add(egui::Shape::convex_polygon(
            vec![tip + direction * 12.0, tip + side, tip - side],
            palette.accent,
            egui::Stroke::NONE,
        ));
        let label = self.tr.tr("section-arrow");
        egui::Area::new(egui::Id::unique("section-grip"))
            .fixed_pos(tip - egui::vec2(12.0, 12.0))
            .show(ctx, |ui| {
                let (_, response) =
                    ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::drag());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone())
                });
                if response.hovered() || response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                let delta = response.drag_delta();
                let length = per_mm.length_sq();
                if delta != egui::Vec2::ZERO && length > 1e-6 {
                    let d = DVec2::new(f64::from(delta.x), f64::from(delta.y));
                    let s = DVec2::new(f64::from(per_mm.x), f64::from(per_mm.y));
                    cut.offset += d.dot(s) / f64::from(length);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plane_keeps_one_side_and_can_be_turned_and_moved() {
        let cut = Cut::across(2, DVec3::new(1.0, 2.0, 5.0));
        assert!(cut.hides(DVec3::new(0.0, 0.0, 6.0)));
        assert!(!cut.hides(DVec3::new(0.0, 0.0, 4.0)));
        let back = cut.flipped();
        assert!(back.hides(DVec3::new(0.0, 0.0, 4.0)));
        assert_eq!(back.position(), 5.0);
        assert_eq!(back.moved_to(7.0).position(), 7.0);
        assert!(!back.moved_to(7.0).hides(DVec3::new(0.0, 0.0, 8.0)));
        assert_eq!(back.axis(), Some(2));
        // Seen from below, the lower side is the one left out.
        let below = cut.toward(DVec3::new(0.0, 0.0, -50.0), DVec3::new(0.0, 0.0, 5.0));
        assert_eq!(below, cut.flipped());
    }
}
