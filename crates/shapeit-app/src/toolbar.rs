//! Plan Д-41: the toolbar under the menu. Its icons are drawn here from the
//! palette's tokens, so they stay sharp at any scale and keep their
//! contrast in every theme; there are no image files.

use eframe::egui;
use egui::{Color32, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2};
use shapeit_commands::CommandId;
use shapeit_ui_kit::Palette;

/// A place on the tool rail: one command, or several behind one button.
pub enum Entry {
    One(CommandId),
    /// The picture of the first stands for them all.
    Many {
        icon: CommandId,
        /// Its name, and the short one under the picture.
        name_key: &'static str,
        short_key: &'static str,
        commands: &'static [CommandId],
    },
}

use Entry::{Many, One};

/// The rail, in groups divided by a line.
pub const RAIL: &[&[Entry]] = &[
    &[
        One(CommandId::NewSketch),
        Many {
            icon: CommandId::AddBox,
            name_key: "tools-shapes",
            short_key: "tb-shapes",
            commands: &[
                CommandId::AddBox,
                CommandId::AddCylinder,
                CommandId::AddSphere,
                CommandId::AddCone,
                CommandId::AddTorus,
                CommandId::ConstructionPlane,
                CommandId::Parts,
                CommandId::Frame,
                CommandId::Script,
            ],
        },
    ],
    &[
        One(CommandId::PushPull),
        One(CommandId::Fillet),
        One(CommandId::Chamfer),
        One(CommandId::Hole),
        One(CommandId::Thread),
        Many {
            icon: CommandId::Shell,
            name_key: "tools-faces",
            short_key: "tb-faces",
            commands: &[CommandId::Shell, CommandId::Draft],
        },
    ],
    &[
        One(CommandId::MoveBody),
        One(CommandId::ViewElements),
        One(CommandId::RotateBody),
        One(CommandId::Scale),
        Many {
            icon: CommandId::Union,
            name_key: "tools-boolean",
            short_key: "tb-boolean",
            commands: &[CommandId::Union, CommandId::Subtract, CommandId::Intersect],
        },
        Many {
            icon: CommandId::Pattern,
            name_key: "tools-repeat",
            short_key: "tb-repeat",
            commands: &[CommandId::Mirror, CommandId::Pattern],
        },
    ],
    &[
        Many {
            icon: CommandId::SheetBase,
            name_key: "tools-sheet",
            short_key: "tb-sheet",
            commands: &[
                CommandId::SheetBase,
                CommandId::Flange,
                CommandId::Fold,
                CommandId::FlatPattern,
            ],
        },
        Many {
            icon: CommandId::SlicerExport,
            name_key: "menu-print",
            short_key: "tb-print",
            commands: &[
                CommandId::PrintOrientation,
                CommandId::PrintEstimate,
                CommandId::Lattice,
                CommandId::Relief,
                CommandId::Mold,
                CommandId::SlicerExport,
                CommandId::SendToPrinter,
            ],
        },
        Many {
            icon: CommandId::Material,
            name_key: "tools-look",
            short_key: "tb-look",
            commands: &[
                CommandId::Material,
                CommandId::ViewRealistic,
                CommandId::ViewXray,
                CommandId::Environment,
                CommandId::Drawing,
            ],
        },
    ],
    &[One(CommandId::ViewFrame), One(CommandId::ViewIsometric)],
];

/// The short name under a button.
pub fn short_key(id: CommandId) -> &'static str {
    match id {
        CommandId::AddBox => "tb-box",
        CommandId::AddCylinder => "tb-cylinder",
        CommandId::AddSphere => "tb-sphere",
        CommandId::AddCone => "tb-cone",
        CommandId::AddTorus => "tb-torus",
        CommandId::NewSketch => "tb-sketch",
        CommandId::SpaceLine => "tb-space-line",
        CommandId::ConstructionPlane => "tb-plane",
        CommandId::PushPull => "tb-push-pull",
        CommandId::Fillet => "tb-fillet",
        CommandId::Chamfer => "tb-chamfer",
        CommandId::Shell => "tb-shell",
        CommandId::Hole => "tb-hole",
        CommandId::Thread => "tb-thread",
        CommandId::Draft => "tb-draft",
        CommandId::Union => "tb-union",
        CommandId::Subtract => "tb-subtract",
        CommandId::Intersect => "tb-intersect",
        CommandId::MoveBody => "tb-move",
        CommandId::RotateBody => "tb-rotate",
        CommandId::Scale => "tb-scale",
        CommandId::Mirror => "tb-mirror",
        CommandId::Copy => "tb-copy",
        CommandId::Pattern => "tb-pattern",
        CommandId::Parts => "tb-parts",
        CommandId::Frame => "tb-bars",
        CommandId::Script => "tb-script",
        CommandId::SheetBase => "tb-sheet",
        CommandId::Flange => "tb-flange",
        CommandId::Fold => "tb-fold",
        CommandId::FlatPattern => "tb-flat",
        CommandId::Undo => "tb-undo",
        CommandId::Redo => "tb-redo",
        CommandId::ViewFrame => "tb-frame",
        CommandId::Material => "tb-material",
        CommandId::ViewRealistic => "tb-realistic",
        CommandId::ViewXray => "tb-xray",
        CommandId::ViewElements => "tb-elements",
        CommandId::Environment => "tb-scene",
        CommandId::PrintOrientation => "tb-orient",
        CommandId::PrintEstimate => "tb-estimate",
        CommandId::Lattice => "tb-lattice",
        CommandId::Relief => "tb-relief",
        CommandId::Mold => "tb-mold",
        CommandId::Drawing => "tb-drawing",
        CommandId::SlicerExport => "tb-3mf",
        CommandId::SendToPrinter => "tb-send",
        _ => "tb-isometric",
    }
}

/// One button: an icon and, with `labels`, its short name under it.
/// `name` is what a screen reader hears and the tooltip's first line.
#[allow(clippy::too_many_arguments)]
pub fn button(
    ui: &mut egui::Ui,
    palette: &Palette,
    id: CommandId,
    name: &str,
    short: &str,
    tip: &str,
    enabled: bool,
    labels: bool,
    lit: bool,
) -> egui::Response {
    let size = if labels {
        Vec2::new(58.0, 46.0)
    } else {
        Vec2::splat(32.0)
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let painter = ui.painter_at(rect.expand(2.0));
    if enabled && (response.hovered() || response.has_focus()) {
        let fill = if response.is_pointer_button_down_on() {
            palette.accent.gamma_multiply(0.25)
        } else {
            palette.surface_raised
        };
        painter.rect_filled(rect, 5.0, fill);
    }
    if response.has_focus() || lit {
        painter.rect_stroke(
            rect,
            5.0,
            Stroke::new(2.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    let ink = if enabled {
        palette.text
    } else {
        palette.text_muted.gamma_multiply(0.6)
    };
    let fill = if enabled {
        palette.accent.gamma_multiply(0.45)
    } else {
        palette.text_muted.gamma_multiply(0.15)
    };
    let icon = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 4.0 + 10.0),
        Vec2::splat(20.0),
    );
    let icon = if labels {
        icon
    } else {
        Rect::from_center_size(rect.center(), Vec2::splat(20.0))
    };
    paint(&painter, id, icon, ink, fill, palette.surface);
    if labels {
        let font = egui::FontId::proportional(11.0);
        let galley = painter.layout(short.to_owned(), font, ink, rect.width() - 2.0);
        let at = pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.bottom() - 4.0 - galley.size().y,
        );
        painter.galley(at, galley, ink);
    }
    response.on_hover_text(tip)
}

/// A picture button of the top bar, named by its tooltip.
pub fn small_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    id: CommandId,
    name: &str,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let painter = ui.painter_at(rect.expand(2.0));
    if enabled && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, 7.0, palette.surface_sunken);
    }
    let ink = if enabled {
        palette.text
    } else {
        palette.text_muted.gamma_multiply(0.5)
    };
    let icon = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
    let line = Stroke::new(1.6, ink);
    match id {
        CommandId::OpenSettings => {
            let c = icon.center();
            painter.circle_stroke(c, 4.0, line);
            for k in 0..8 {
                let a = std::f32::consts::TAU * k as f32 / 8.0;
                let out = Vec2::angled(a);
                painter.line_segment([c + out * 5.5, c + out * 8.5], Stroke::new(2.2, ink));
            }
        }
        CommandId::ToggleChat => {
            painter.add(Shape::line(
                [
                    (0.05, 0.1),
                    (0.95, 0.1),
                    (0.95, 0.72),
                    (0.45, 0.72),
                    (0.2, 0.95),
                    (0.2, 0.72),
                    (0.05, 0.72),
                    (0.05, 0.1),
                ]
                .map(|(x, y)| at(icon, x, y))
                .to_vec(),
                line,
            ));
        }
        _ => paint(&painter, id, icon, ink, palette.accent, palette.surface),
    }
    response.on_hover_text(name)
}

/// A point of the unit square `[0, 1]²` in `r`.
fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

fn ellipse(r: Rect, cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 24;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            at(r, cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn line(p: &Painter, points: Vec<Pos2>, s: Stroke) {
    p.add(Shape::line(points, s));
}

fn arrow(p: &Painter, r: Rect, from: (f32, f32), to: (f32, f32), s: Stroke) {
    let (a, b) = (at(r, from.0, from.1), at(r, to.0, to.1));
    p.line_segment([a, b], s);
    let d = (b - a).normalized() * 5.0;
    let n = Vec2::new(-d.y, d.x) * 0.7;
    line(p, vec![b - d + n, b, b - d - n], s);
}

/// The icon of command `id` in `r`, lines in `ink`, faces in `fill`,
/// cut-outs in `ground`.
#[allow(clippy::too_many_lines)]
pub fn paint(p: &Painter, id: CommandId, r: Rect, ink: Color32, fill: Color32, ground: Color32) {
    use std::f32::consts::{PI, TAU};
    let s = Stroke::new(1.5, ink);
    let thin = Stroke::new(1.0, ink);
    // No fill: the ink with nothing of it left.
    let clear = ink.gamma_multiply(0.0);
    let poly = |points: &[(f32, f32)], fill: Color32| {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| at(r, x, y)).collect();
        p.add(Shape::convex_polygon(points, fill, s));
    };
    let cube = |fill: Color32| {
        poly(&[(0.5, 0.08), (0.92, 0.3), (0.5, 0.52), (0.08, 0.3)], fill);
        poly(
            &[(0.08, 0.3), (0.5, 0.52), (0.5, 0.94), (0.08, 0.72)],
            clear,
        );
        poly(
            &[(0.5, 0.52), (0.92, 0.3), (0.92, 0.72), (0.5, 0.94)],
            clear,
        );
    };
    let circle = |cx: f32, cy: f32, radius: f32, fill: Color32, stroke: Stroke| {
        p.circle(at(r, cx, cy), radius * r.width(), fill, stroke);
    };
    match id {
        CommandId::AddBox => cube(fill),
        CommandId::ViewIsometric => {
            cube(clear);
            circle(0.5, 0.52, 0.06, ink, Stroke::NONE);
        }
        CommandId::AddCylinder => {
            p.add(Shape::convex_polygon(
                ellipse(r, 0.5, 0.25, 0.36, 0.13, 0.0, TAU),
                fill,
                s,
            ));
            line(p, vec![at(r, 0.14, 0.25), at(r, 0.14, 0.75)], s);
            line(p, vec![at(r, 0.86, 0.25), at(r, 0.86, 0.75)], s);
            line(p, ellipse(r, 0.5, 0.75, 0.36, 0.13, 0.0, PI), s);
        }
        CommandId::AddSphere => {
            circle(0.5, 0.5, 0.42, fill, s);
            line(p, ellipse(r, 0.5, 0.5, 0.42, 0.14, 0.0, PI), thin);
        }
        CommandId::AddCone => {
            poly(&[(0.5, 0.08), (0.86, 0.76), (0.14, 0.76)], fill);
            line(p, ellipse(r, 0.5, 0.76, 0.36, 0.12, 0.0, PI), s);
        }
        CommandId::AddTorus => {
            p.add(Shape::convex_polygon(
                ellipse(r, 0.5, 0.5, 0.44, 0.28, 0.0, TAU),
                fill,
                s,
            ));
            p.add(Shape::convex_polygon(
                ellipse(r, 0.5, 0.48, 0.17, 0.08, 0.0, TAU),
                ground,
                s,
            ));
        }
        CommandId::NewSketch => {
            p.rect_stroke(
                Rect::from_min_max(at(r, 0.08, 0.35), at(r, 0.62, 0.92)),
                1.0,
                thin,
                egui::StrokeKind::Middle,
            );
            p.line_segment([at(r, 0.3, 0.72), at(r, 0.88, 0.14)], Stroke::new(3.0, ink));
            poly(&[(0.3, 0.72), (0.24, 0.8), (0.33, 0.77)], ink);
        }
        CommandId::ConstructionPlane => {
            poly(&[(0.08, 0.7), (0.36, 0.3), (0.92, 0.3), (0.64, 0.7)], fill);
        }
        CommandId::Delete => {
            poly(&[(0.2, 0.3), (0.8, 0.3), (0.72, 0.92), (0.28, 0.92)], clear);
            line(p, vec![at(r, 0.1, 0.24), at(r, 0.9, 0.24)], s);
            line(
                p,
                vec![
                    at(r, 0.36, 0.22),
                    at(r, 0.4, 0.08),
                    at(r, 0.6, 0.08),
                    at(r, 0.64, 0.22),
                ],
                s,
            );
            line(p, vec![at(r, 0.42, 0.44), at(r, 0.44, 0.76)], thin);
            line(p, vec![at(r, 0.58, 0.44), at(r, 0.56, 0.76)], thin);
        }
        CommandId::OffsetFaces => {
            poly(
                &[(0.08, 0.92), (0.08, 0.52), (0.6, 0.52), (0.6, 0.92)],
                fill,
            );
            line(p, vec![at(r, 0.08, 0.14), at(r, 0.6, 0.14)], thin);
            arrow(p, r, (0.34, 0.52), (0.34, 0.14), s);
            arrow(p, r, (0.6, 0.72), (0.98, 0.72), s);
        }
        CommandId::DeleteFaces => {
            poly(
                &[(0.08, 0.34), (0.66, 0.34), (0.66, 0.92), (0.08, 0.92)],
                fill,
            );
            line(
                p,
                vec![at(r, 0.58, 0.08), at(r, 0.94, 0.44)],
                Stroke::new(2.0, ink),
            );
            line(
                p,
                vec![at(r, 0.94, 0.08), at(r, 0.58, 0.44)],
                Stroke::new(2.0, ink),
            );
        }
        CommandId::SelectSimilar => {
            circle(0.24, 0.24, 0.16, fill, s);
            circle(0.76, 0.24, 0.16, fill, s);
            circle(0.24, 0.76, 0.16, fill, s);
            circle(0.76, 0.76, 0.16, clear, thin);
        }
        CommandId::PushPull => {
            poly(&[(0.08, 0.8), (0.3, 0.6), (0.92, 0.6), (0.7, 0.8)], fill);
            arrow(p, r, (0.5, 0.7), (0.5, 0.08), s);
        }
        CommandId::Fillet => {
            let mut path = vec![at(r, 0.15, 0.92), at(r, 0.15, 0.55)];
            path.extend(ellipse(r, 0.55, 0.55, 0.4, 0.4, PI, 1.5 * PI));
            path.push(at(r, 0.92, 0.15));
            line(p, path, Stroke::new(2.0, ink));
        }
        CommandId::Chamfer => {
            line(
                p,
                vec![
                    at(r, 0.15, 0.92),
                    at(r, 0.15, 0.5),
                    at(r, 0.5, 0.15),
                    at(r, 0.92, 0.15),
                ],
                Stroke::new(2.0, ink),
            );
        }
        CommandId::Shell => {
            p.rect(
                Rect::from_min_max(at(r, 0.1, 0.1), at(r, 0.9, 0.9)),
                3.0,
                fill,
                s,
                egui::StrokeKind::Middle,
            );
            p.rect(
                Rect::from_min_max(at(r, 0.27, 0.27), at(r, 0.73, 0.73)),
                1.0,
                ground,
                s,
                egui::StrokeKind::Middle,
            );
        }
        CommandId::Thread => {
            // A rod with the slant lines of its turns.
            poly(&[(0.3, 0.08), (0.7, 0.08), (0.7, 0.92), (0.3, 0.92)], clear);
            for y in [0.3, 0.5, 0.7] {
                line(p, vec![at(r, 0.18, y), at(r, 0.82, y - 0.14)], s);
            }
        }
        CommandId::Hole => {
            p.rect(
                Rect::from_min_max(at(r, 0.08, 0.08), at(r, 0.92, 0.92)),
                2.0,
                fill,
                s,
                egui::StrokeKind::Middle,
            );
            circle(0.5, 0.5, 0.22, ground, s);
            p.line_segment([at(r, 0.5, 0.18), at(r, 0.5, 0.82)], thin);
            p.line_segment([at(r, 0.18, 0.5), at(r, 0.82, 0.5)], thin);
        }
        CommandId::Draft => {
            poly(
                &[(0.28, 0.12), (0.72, 0.12), (0.88, 0.9), (0.12, 0.9)],
                fill,
            );
            p.add(Shape::dashed_line(
                &[at(r, 0.12, 0.08), at(r, 0.12, 0.92)],
                thin,
                2.0,
                2.0,
            ));
        }
        CommandId::Union => {
            circle(0.38, 0.5, 0.3, fill, s);
            circle(0.62, 0.5, 0.3, fill, s);
        }
        CommandId::Subtract => {
            circle(0.38, 0.5, 0.3, fill, s);
            circle(0.62, 0.5, 0.3, ground, s);
        }
        CommandId::Intersect => {
            circle(0.38, 0.5, 0.3, clear, thin);
            circle(0.62, 0.5, 0.3, clear, thin);
            // The lens where both circles overlap.
            let a = (0.12f32 / 0.3).acos();
            let mut lens = ellipse(r, 0.38, 0.5, 0.3, 0.3, -a, a);
            lens.extend(ellipse(r, 0.62, 0.5, 0.3, 0.3, PI - a, PI + a));
            p.add(Shape::convex_polygon(lens, fill, s));
        }
        CommandId::MoveBody => {
            arrow(p, r, (0.5, 0.5), (0.5, 0.06), s);
            arrow(p, r, (0.5, 0.5), (0.5, 0.94), s);
            arrow(p, r, (0.5, 0.5), (0.06, 0.5), s);
            arrow(p, r, (0.5, 0.5), (0.94, 0.5), s);
        }
        CommandId::RotateBody => {
            let path = ellipse(r, 0.5, 0.5, 0.38, 0.38, -0.3 * PI, 1.35 * PI);
            let end = path[path.len() - 1];
            line(p, path, s);
            let tip = at(
                r,
                0.5 + 0.38 * (1.35 * PI).cos(),
                0.5 + 0.38 * (1.35 * PI).sin(),
            );
            line(
                p,
                vec![tip + Vec2::new(-5.0, 1.0), end, tip + Vec2::new(1.0, 5.0)],
                s,
            );
        }
        CommandId::Scale => {
            p.rect_stroke(
                Rect::from_min_max(at(r, 0.08, 0.08), at(r, 0.92, 0.92)),
                1.0,
                thin,
                egui::StrokeKind::Middle,
            );
            p.rect(
                Rect::from_min_max(at(r, 0.08, 0.55), at(r, 0.45, 0.92)),
                1.0,
                fill,
                s,
                egui::StrokeKind::Middle,
            );
            arrow(p, r, (0.42, 0.58), (0.86, 0.14), s);
        }
        CommandId::Copy => {
            for (x, y, inside) in [(0.1, 0.1, clear), (0.36, 0.36, fill)] {
                p.rect(
                    Rect::from_min_max(at(r, x, y), at(r, x + 0.54, y + 0.54)),
                    1.0,
                    inside,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
        }
        CommandId::ViewManipulator => {
            // Three axes from a knob.
            let knob = (0.38, 0.62);
            arrow(p, r, knob, (0.38, 0.06), s);
            arrow(p, r, knob, (0.94, 0.62), s);
            arrow(p, r, knob, (0.08, 0.92), s);
            p.rect(
                Rect::from_center_size(at(r, knob.0, knob.1), Vec2::splat(r.width() * 0.22)),
                1.0,
                ink,
                s,
                egui::StrokeKind::Middle,
            );
        }
        CommandId::ViewElements => {
            // A cube with one corner taken hold of.
            cube(clear);
            circle(0.5, 0.52, 0.14, ink, Stroke::NONE);
        }
        CommandId::ViewSizes => {
            line(p, vec![at(r, 0.08, 0.2), at(r, 0.08, 0.8)], s);
            line(p, vec![at(r, 0.92, 0.2), at(r, 0.92, 0.8)], s);
            arrow(p, r, (0.5, 0.5), (0.12, 0.5), s);
            arrow(p, r, (0.5, 0.5), (0.88, 0.5), s);
        }
        CommandId::ViewSection => {
            // A cube with the cutting plane through it.
            cube(clear);
            line(p, vec![at(r, 0.0, 0.72), at(r, 1.0, 0.24)], s);
        }
        CommandId::ViewIsolate => {
            // An eye.
            poly(
                &[
                    (0.04, 0.5),
                    (0.27, 0.26),
                    (0.5, 0.18),
                    (0.73, 0.26),
                    (0.96, 0.5),
                    (0.73, 0.74),
                    (0.5, 0.82),
                    (0.27, 0.74),
                ],
                clear,
            );
            p.circle(at(r, 0.5, 0.5), r.width() * 0.16, fill, s);
        }
        CommandId::Mirror => {
            poly(&[(0.42, 0.15), (0.42, 0.85), (0.08, 0.85)], fill);
            poly(&[(0.58, 0.15), (0.58, 0.85), (0.92, 0.85)], clear);
            p.add(Shape::dashed_line(
                &[at(r, 0.5, 0.04), at(r, 0.5, 0.96)],
                thin,
                2.0,
                2.0,
            ));
        }
        CommandId::Pattern => {
            for (x, y) in [(0.08, 0.08), (0.56, 0.08), (0.08, 0.56), (0.56, 0.56)] {
                p.rect(
                    Rect::from_min_max(at(r, x, y), at(r, x + 0.36, y + 0.36)),
                    1.0,
                    fill,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
        }
        CommandId::Frame => {
            // A square frame of tube with mitred corners.
            poly(
                &[(0.08, 0.08), (0.92, 0.08), (0.74, 0.26), (0.26, 0.26)],
                fill,
            );
            poly(
                &[(0.92, 0.08), (0.92, 0.92), (0.74, 0.74), (0.74, 0.26)],
                fill,
            );
            poly(
                &[(0.92, 0.92), (0.08, 0.92), (0.26, 0.74), (0.74, 0.74)],
                fill,
            );
            poly(
                &[(0.08, 0.92), (0.08, 0.08), (0.26, 0.26), (0.26, 0.74)],
                fill,
            );
        }
        CommandId::Script => {
            // Curly braces round a line of code.
            line(
                p,
                vec![
                    at(r, 0.34, 0.1),
                    at(r, 0.24, 0.14),
                    at(r, 0.24, 0.42),
                    at(r, 0.1, 0.5),
                    at(r, 0.24, 0.58),
                    at(r, 0.24, 0.86),
                    at(r, 0.34, 0.9),
                ],
                s,
            );
            line(
                p,
                vec![
                    at(r, 0.66, 0.1),
                    at(r, 0.76, 0.14),
                    at(r, 0.76, 0.42),
                    at(r, 0.9, 0.5),
                    at(r, 0.76, 0.58),
                    at(r, 0.76, 0.86),
                    at(r, 0.66, 0.9),
                ],
                s,
            );
            line(p, vec![at(r, 0.38, 0.5), at(r, 0.62, 0.5)], s);
        }
        CommandId::Parts => {
            // A hexagon nut on a washer.
            circle(0.5, 0.5, 0.44, fill, s);
            let hex: Vec<(f32, f32)> = (0..6)
                .map(|k| {
                    let a = PI / 3.0 * k as f32;
                    (0.5 + 0.3 * a.cos(), 0.5 + 0.3 * a.sin())
                })
                .collect();
            poly(&hex, fill);
            circle(0.5, 0.5, 0.13, ground, s);
        }
        CommandId::Undo | CommandId::Redo => {
            crate::icons::paint_back(p, id == CommandId::Redo, r, Stroke::new(1.8, ink));
        }
        CommandId::ViewFrame => {
            for (x, y, dx, dy) in [
                (0.06, 0.06, 1.0, 1.0),
                (0.94, 0.06, -1.0, 1.0),
                (0.06, 0.94, 1.0, -1.0),
                (0.94, 0.94, -1.0, -1.0),
            ] {
                line(
                    p,
                    vec![
                        at(r, x + 0.25 * dx, y),
                        at(r, x, y),
                        at(r, x, y + 0.25 * dy),
                    ],
                    s,
                );
            }
            p.rect(
                Rect::from_min_max(at(r, 0.32, 0.32), at(r, 0.68, 0.68)),
                1.0,
                fill,
                s,
                egui::StrokeKind::Middle,
            );
        }
        CommandId::SheetBase => {
            // A thin plate seen from above at an angle.
            poly(&[(0.08, 0.6), (0.6, 0.36), (0.92, 0.5), (0.4, 0.74)], fill);
            poly(
                &[(0.08, 0.6), (0.4, 0.74), (0.4, 0.82), (0.08, 0.68)],
                clear,
            );
            poly(
                &[(0.4, 0.74), (0.92, 0.5), (0.92, 0.58), (0.4, 0.82)],
                clear,
            );
        }
        CommandId::Flange => {
            // A plate with a leg bent up at its edge, a round bend between.
            poly(
                &[(0.08, 0.66), (0.56, 0.84), (0.56, 0.92), (0.08, 0.74)],
                fill,
            );
            poly(&[(0.64, 0.12), (0.9, 0.2), (0.9, 0.78), (0.64, 0.7)], fill);
            line(
                p,
                vec![at(r, 0.56, 0.84), at(r, 0.64, 0.82), at(r, 0.66, 0.7)],
                s,
            );
        }
        CommandId::Hem => {
            // An edge folded back flat on itself.
            line(p, vec![at(r, 0.08, 0.36), at(r, 0.74, 0.36)], s);
            line(p, ellipse(r, 0.74, 0.5, 0.14, 0.14, -PI / 2.0, PI / 2.0), s);
            line(p, vec![at(r, 0.74, 0.64), at(r, 0.3, 0.64)], s);
        }
        CommandId::Fold => {
            // Two plates meeting at a fold, the fold line dashed.
            poly(&[(0.08, 0.7), (0.5, 0.5), (0.5, 0.58), (0.08, 0.78)], fill);
            poly(&[(0.5, 0.5), (0.88, 0.16), (0.92, 0.22), (0.5, 0.58)], fill);
            for k in 0..3 {
                let y = 0.18 + 0.26 * k as f32;
                line(p, vec![at(r, 0.5, y), at(r, 0.5, y + 0.12)], thin);
            }
        }
        CommandId::FlatPattern => {
            // A cross-shaped blank with dashed bend lines.
            poly(
                &[(0.32, 0.08), (0.68, 0.08), (0.68, 0.92), (0.32, 0.92)],
                fill,
            );
            poly(
                &[(0.08, 0.32), (0.92, 0.32), (0.92, 0.68), (0.08, 0.68)],
                fill,
            );
            for (a, b) in [
                ((0.32, 0.32), (0.68, 0.32)),
                ((0.32, 0.68), (0.68, 0.68)),
                ((0.32, 0.32), (0.32, 0.68)),
                ((0.68, 0.32), (0.68, 0.68)),
            ] {
                for k in 0..3 {
                    let t0 = k as f32 / 3.0;
                    let t1 = t0 + 0.18;
                    let lerp = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    let (p0, p1) = (lerp(t0), lerp(t1));
                    line(p, vec![at(r, p0.0, p0.1), at(r, p1.0, p1.1)], thin);
                }
            }
        }
        CommandId::SheetCut => {
            poly(&[(0.08, 0.6), (0.6, 0.36), (0.92, 0.5), (0.4, 0.74)], fill);
            p.add(Shape::convex_polygon(
                ellipse(r, 0.5, 0.55, 0.12, 0.06, 0.0, TAU),
                clear,
                s,
            ));
        }
        CommandId::Nesting => {
            p.rect(
                Rect::from_min_max(at(r, 0.08, 0.14), at(r, 0.92, 0.86)),
                1.0,
                clear,
                s,
                egui::StrokeKind::Middle,
            );
            for (x, y, w, h) in [
                (0.16, 0.22, 0.3, 0.28),
                (0.52, 0.22, 0.32, 0.2),
                (0.16, 0.56, 0.22, 0.22),
                (0.44, 0.48, 0.4, 0.3),
            ] {
                p.rect(
                    Rect::from_min_max(at(r, x, y), at(r, x + w, y + h)),
                    1.0,
                    fill,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
        }
        CommandId::Material => {
            // A ball and its shine.
            circle(0.5, 0.5, 0.4, fill, s);
            p.add(Shape::line(
                ellipse(r, 0.5, 0.5, 0.26, 0.26, PI * 1.05, PI * 1.45),
                Stroke::new(2.0, ground),
            ));
            circle(0.37, 0.36, 0.06, ground, Stroke::NONE);
        }
        CommandId::ViewXray => {
            // A box with what it holds showing through.
            poly(
                &[(0.15, 0.15), (0.85, 0.15), (0.85, 0.85), (0.15, 0.85)],
                clear,
            );
            circle(0.5, 0.5, 0.18, fill, s);
        }
        CommandId::ViewRealistic => {
            // A shiny ball on a floor with its shadow.
            p.add(Shape::convex_polygon(
                ellipse(r, 0.5, 0.84, 0.36, 0.08, 0.0, TAU),
                ink.gamma_multiply(0.25),
                Stroke::NONE,
            ));
            circle(0.5, 0.46, 0.32, fill, s);
            circle(0.4, 0.36, 0.07, ground, Stroke::NONE);
        }
        CommandId::Environment => {
            // The sun: a disc and its rays.
            circle(0.5, 0.5, 0.2, fill, s);
            for k in 0..8 {
                let a = k as f32 * TAU / 8.0;
                let (c, sn) = (a.cos(), a.sin());
                p.line_segment(
                    [
                        at(r, 0.5 + 0.3 * c, 0.5 + 0.3 * sn),
                        at(r, 0.5 + 0.44 * c, 0.5 + 0.44 * sn),
                    ],
                    s,
                );
            }
        }
        CommandId::PrintOrientation => {
            // A part standing on the bed, and a turning arrow.
            line(p, vec![at(r, 0.06, 0.88), at(r, 0.94, 0.88)], s);
            poly(&[(0.3, 0.88), (0.3, 0.52), (0.62, 0.88)], fill);
            line(p, ellipse(r, 0.56, 0.44, 0.3, 0.3, -PI * 0.9, -PI * 0.1), s);
            line(
                p,
                vec![at(r, 0.74, 0.34), at(r, 0.85, 0.35), at(r, 0.86, 0.22)],
                s,
            );
        }
        CommandId::PrintEstimate => {
            // A spool.
            circle(0.5, 0.5, 0.4, fill, s);
            circle(0.5, 0.5, 0.14, clear, s);
            line(p, vec![at(r, 0.5, 0.9), at(r, 0.94, 0.9)], s);
        }
        CommandId::Lattice => {
            // Honeycomb cells.
            for (x, y) in [(0.34, 0.32), (0.66, 0.32), (0.5, 0.66)] {
                line(p, ellipse(r, x, y, 0.19, 0.19, -PI / 2.0, PI * 1.5), thin);
            }
            p.rect(
                Rect::from_min_max(at(r, 0.06, 0.06), at(r, 0.94, 0.94)),
                2.0,
                clear,
                s,
                egui::StrokeKind::Middle,
            );
        }
        CommandId::Relief => {
            // A plate with a raised wave.
            poly(
                &[(0.08, 0.66), (0.92, 0.66), (0.92, 0.84), (0.08, 0.84)],
                fill,
            );
            line(
                p,
                vec![
                    at(r, 0.14, 0.66),
                    at(r, 0.3, 0.28),
                    at(r, 0.46, 0.56),
                    at(r, 0.64, 0.18),
                    at(r, 0.86, 0.66),
                ],
                s,
            );
        }
        CommandId::Mold => {
            // Two halves apart, the hollow between them.
            poly(
                &[(0.12, 0.08), (0.88, 0.08), (0.88, 0.4), (0.12, 0.4)],
                fill,
            );
            poly(
                &[(0.12, 0.6), (0.88, 0.6), (0.88, 0.92), (0.12, 0.92)],
                fill,
            );
            line(p, ellipse(r, 0.5, 0.4, 0.18, 0.16, -PI, 0.0), s);
            line(p, ellipse(r, 0.5, 0.6, 0.18, 0.16, 0.0, PI), s);
        }
        CommandId::Drawing => {
            // A sheet with its title block.
            poly(&[(0.14, 0.1), (0.86, 0.1), (0.86, 0.9), (0.14, 0.9)], fill);
            line(
                p,
                vec![at(r, 0.42, 0.9), at(r, 0.42, 0.68), at(r, 0.86, 0.68)],
                s,
            );
            line(p, vec![at(r, 0.3, 0.3), at(r, 0.68, 0.3)], s);
            line(p, vec![at(r, 0.3, 0.46), at(r, 0.55, 0.46)], s);
        }
        CommandId::SlicerExport => {
            // Layers of a print.
            for k in 0..4 {
                let y = 0.2 + 0.2 * k as f32;
                line(p, vec![at(r, 0.16, y), at(r, 0.84, y)], s);
            }
        }
        CommandId::SendToPrinter => {
            // An arrow up from the bed.
            line(p, vec![at(r, 0.1, 0.9), at(r, 0.9, 0.9)], s);
            line(p, vec![at(r, 0.5, 0.72), at(r, 0.5, 0.12)], s);
            line(
                p,
                vec![at(r, 0.26, 0.36), at(r, 0.5, 0.12), at(r, 0.74, 0.36)],
                s,
            );
        }
        _ => circle(0.5, 0.5, 0.3, fill, s),
    }
}
