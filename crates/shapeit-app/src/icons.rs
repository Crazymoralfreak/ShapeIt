//! Small line icons for the buttons of panels and lists, drawn in the same
//! weight as the toolbar's, so that no control is a character of the font.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Six dots: what a panel is taken by.
    Grip,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Eye,
    EyeOff,
    Close,
    ArrowUp,
    ArrowDown,
    Magnet,
}

/// The lines of `icon` inside `r`.
pub fn paint(p: &Painter, icon: Icon, r: Rect, ink: Color32) {
    // Everything is drawn on a square of 24.
    let at = |x: f32, y: f32| r.min + Vec2::new(x, y) * (r.width() / 24.0);
    let stroke = Stroke::new((r.width() / 10.0).clamp(1.2, 1.8), ink);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    match icon {
        Icon::Grip => {
            for x in [9.0, 15.0] {
                for y in [6.0, 12.0, 18.0] {
                    p.circle_filled(at(x, y), r.width() / 16.0, ink);
                }
            }
        }
        Icon::ChevronLeft => path(&[(15.0, 6.0), (9.0, 12.0), (15.0, 18.0)]),
        Icon::ChevronRight => path(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
        Icon::ChevronUp => path(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)]),
        Icon::ChevronDown => path(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Icon::Eye | Icon::EyeOff => {
            // The lids, as two arcs from corner to corner.
            let lid = |up: f32| -> Vec<Pos2> {
                (0..=12)
                    .map(|k| {
                        let t = k as f32 / 12.0;
                        at(
                            2.0 + 20.0 * t,
                            12.0 - up * 7.0 * (std::f32::consts::PI * t).sin(),
                        )
                    })
                    .collect()
            };
            p.add(Shape::line(lid(1.0), stroke));
            p.add(Shape::line(lid(-1.0), stroke));
            p.circle_stroke(at(12.0, 12.0), r.width() / 8.0, stroke);
            if icon == Icon::EyeOff {
                path(&[(4.0, 4.0), (20.0, 20.0)]);
            }
        }
        Icon::Close => {
            path(&[(6.0, 6.0), (18.0, 18.0)]);
            path(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::ArrowUp => {
            path(&[(12.0, 19.0), (12.0, 5.0)]);
            path(&[(6.0, 11.0), (12.0, 5.0), (18.0, 11.0)]);
        }
        Icon::Magnet => {
            let mut bend = vec![at(5.0, 4.0)];
            bend.extend((0..=12).map(|k| {
                let a = std::f32::consts::PI * (1.0 - k as f32 / 12.0);
                at(12.0 + 7.0 * a.cos(), 13.0 + 7.0 * a.sin())
            }));
            bend.push(at(19.0, 4.0));
            p.add(Shape::line(bend, stroke));
            path(&[(3.0, 8.0), (7.5, 8.0)]);
            path(&[(16.5, 8.0), (21.0, 8.0)]);
        }
        Icon::ArrowDown => {
            path(&[(12.0, 5.0), (12.0, 19.0)]);
            path(&[(6.0, 13.0), (12.0, 19.0), (18.0, 13.0)]);
        }
    }
}

/// The turned arrow of undo (and, mirrored, of redo) inside `r`.
pub fn paint_back(p: &Painter, forward: bool, r: Rect, stroke: Stroke) {
    let at = |x: f32, y: f32| {
        let x = if forward { 24.0 - x } else { x };
        r.min + Vec2::new(x, y) * (r.width() / 24.0)
    };
    p.add(Shape::line(
        vec![at(9.0, 14.0), at(4.0, 9.0), at(9.0, 4.0)],
        stroke,
    ));
    let mut tail = vec![at(4.0, 9.0), at(14.5, 9.0)];
    tail.extend((1..=12).map(|k| {
        let a = std::f32::consts::PI * (k as f32 / 12.0 - 0.5);
        at(14.5 + 5.5 * a.cos(), 14.5 + 5.5 * a.sin())
    }));
    tail.push(at(11.0, 20.0));
    p.add(Shape::line(tail, stroke));
}

/// A small frameless button with an icon; `name` is what a screen reader
/// says and the tooltip.
pub fn button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let visuals = ui.visuals();
    let hot = response.hovered() || response.has_focus();
    if hot {
        ui.painter()
            .rect_filled(rect, 5.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let ink = if hot {
        visuals.strong_text_color()
    } else {
        visuals.weak_text_color()
    };
    paint(ui.painter(), icon, rect.shrink(3.0), ink);
    response.on_hover_text(name)
}
