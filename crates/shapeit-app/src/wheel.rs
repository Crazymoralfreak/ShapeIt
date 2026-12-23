//! The wheel of the right button: the few things most often done with what
//! is picked, round the pointer; everything else is in the list under it.

use eframe::egui;
use shapeit_commands::CommandId;
use shapeit_document::commands::Part;
use shapeit_i18n::Localizer;

use crate::document::Workspace;

/// From the pointer to the middle of a button of the wheel.
pub const RADIUS: f32 = 86.0;
const BUTTON: egui::Vec2 = egui::vec2(116.0, 30.0);
/// The room the list takes beside the wheel.
const LIST: f32 = 240.0;

/// What the wheel offers for the selection, clockwise from the top.
pub fn commands(workspace: &Workspace) -> &'static [CommandId] {
    use CommandId as C;
    let face = workspace
        .parts
        .iter()
        .any(|(_, p)| matches!(p, Part::Face(_)));
    let edge = workspace
        .parts
        .iter()
        .any(|(_, p)| matches!(p, Part::Edge(_)));
    if face {
        &[
            C::PushPull,
            C::Hole,
            C::NewSketch,
            C::ViewNormalTo,
            C::ViewSection,
            C::OffsetFaces,
        ]
    } else if edge {
        &[C::Fillet, C::Chamfer, C::Measure, C::ViewFrame]
    } else if workspace.selection.len() >= 2 {
        &[
            C::Union,
            C::Subtract,
            C::Intersect,
            C::ViewIsolate,
            C::CopyObjects,
            C::Delete,
        ]
    } else if workspace.selection.len() == 1 {
        &[
            C::MoveBody,
            C::RotateBody,
            C::Scale,
            C::ViewIsolate,
            C::CopyObjects,
            C::Delete,
        ]
    } else {
        &[
            C::NewSketch,
            C::AddBox,
            C::AddCylinder,
            C::Measure,
            C::PasteObjects,
            C::ViewFrame,
        ]
    }
}

/// The middle of the wheel opened at `pointer`, kept inside `bounds`.
pub fn centre(pointer: egui::Pos2, bounds: egui::Rect) -> egui::Pos2 {
    let half = egui::vec2(RADIUS + BUTTON.x / 2.0, RADIUS + BUTTON.y / 2.0);
    let inner = egui::Rect::from_min_max(bounds.min + half, bounds.max - half);
    if inner.is_positive() {
        pointer.clamp(inner.min, inner.max)
    } else {
        pointer
    }
}

/// Where the list opens: beside the wheel, on the side with room for it.
pub fn beside(centre: egui::Pos2, bounds: egui::Rect) -> egui::Pos2 {
    let clear = RADIUS + BUTTON.x / 2.0 + 16.0;
    let x = if centre.x + clear + LIST <= bounds.right() {
        centre.x + clear
    } else {
        centre.x - clear - LIST
    };
    egui::pos2(x, centre.y - RADIUS - BUTTON.y / 2.0)
}

/// Draws the wheel round `centre`; returns what was clicked.
pub fn show(
    ctx: &egui::Context,
    tr: &Localizer,
    centre: egui::Pos2,
    offered: &[CommandId],
) -> Option<CommandId> {
    let mut chosen = None;
    for (k, &id) in offered.iter().enumerate() {
        let Some(found) = shapeit_commands::find(id) else {
            continue;
        };
        let angle =
            std::f32::consts::TAU * k as f32 / offered.len() as f32 - std::f32::consts::FRAC_PI_2;
        let at = centre + egui::vec2(angle.cos(), angle.sin()) * RADIUS;
        let text = tr.tr(found.label_key);
        egui::Area::new(egui::Id::unique(("wheel", k)))
            .order(egui::Order::Tooltip)
            .fixed_pos(at - BUTTON / 2.0)
            .show(ctx, |ui| {
                let button = egui::Button::new(egui::RichText::new(&text).small())
                    .min_size(BUTTON)
                    .wrap_mode(egui::TextWrapMode::Truncate);
                let response = ui.add_sized(BUTTON, button).on_hover_text(&text);
                let label = tr.tr_args("wheel-item", &[("name", text.as_str())]);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone())
                });
                if response.clicked() {
                    chosen = Some(id);
                }
            });
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_stays_inside_the_view() {
        let view = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let corner = centre(egui::pos2(2.0, 598.0), view);
        assert!(corner.x > RADIUS && corner.y < 600.0 - RADIUS);
        assert_eq!(centre(view.center(), view), view.center());
        // The list never covers the wheel.
        let reach = RADIUS + BUTTON.x / 2.0;
        assert!(beside(view.center(), view).x > view.center().x + reach);
        let right = centre(egui::pos2(790.0, 300.0), view);
        assert!(beside(right, view).x + LIST < right.x - reach);
    }
}
