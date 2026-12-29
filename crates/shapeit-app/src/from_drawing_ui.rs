//! The check before a part is made from a drawing (plan phase 12): the
//! sheet with its views on one side, what will be built on the other, and
//! between them what was read and what was assumed. Nothing is written
//! until "Create the part".

use std::path::Path;

use eframe::egui;
use egui::{RichText, pos2, vec2};
use shapeit_document::Document;
use shapeit_document::regen::Model;
use shapeit_drawing::View;
use shapeit_io::Element;
use shapeit_reconstruct::{Fact, Failed, Options, Part, Reading, Refusal, build, read_file};

use crate::ShapeItApp;
use crate::show_ui::title;

/// A part with the lines of its preview, or why there is none.
type Proposal = Result<(Part, Vec<[[f64; 2]; 2]>), Refusal>;

pub(crate) struct FromDrawingUi {
    reading: Reading,
    front: usize,
    depth: f64,
    /// The proposal for the choices above, with the lines of its preview.
    proposed: Option<(usize, f64, Proposal)>,
}

fn refused_key(r: Refusal) -> &'static str {
    match r {
        Refusal::Assembly => "from-refused-assembly",
        Refusal::Section => "from-refused-section",
        Refusal::Break => "from-refused-break",
        Refusal::NoViews => "from-refused-no-views",
        Refusal::Open => "from-refused-open",
    }
}

fn fact_key(code: &str) -> &'static str {
    match code {
        "scale" => "from-fact-scale",
        "width" => "from-fact-width",
        "height" => "from-fact-height",
        "depth" => "from-fact-depth",
        "thickness" => "from-fact-thickness",
        "hole" => "from-fact-hole",
        "thread" => "from-fact-thread",
        _ => "from-fact-turned",
    }
}

/// The body the part would be, as lines of its isometric view.
fn preview(part: &Part) -> Vec<[[f64; 2]; 2]> {
    let mut document = Document::default();
    part.apply(&mut document);
    let mut model = Model::new();
    model.rebuild_all(&document);
    let solids = shapeit_document::drawing::solids(&model.bodies());
    let view = shapeit_drawing::project(&solids, View::Isometric, None);
    let mut lines = view.visible;
    for (c, r) in view.circles {
        let at = |k: u32| {
            let a = f64::from(k) / 48.0 * std::f64::consts::TAU;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        };
        lines.extend((0..48).map(|k| [at(k), at(k + 1)]));
    }
    lines
}

/// Lines fitted into `area`, y up.
fn paint(painter: &egui::Painter, area: egui::Rect, lines: &[([[f64; 2]; 2], egui::Color32)]) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in lines.iter().flat_map(|(l, _)| l) {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if lines.is_empty() {
        return;
    }
    let size = [(hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6)];
    let inner = area.shrink(16.0);
    let k = (f64::from(inner.width()) / size[0]).min(f64::from(inner.height()) / size[1]);
    let at = |p: [f64; 2]| {
        let x = (p[0] - (lo[0] + hi[0]) / 2.0) * k;
        let y = (p[1] - (lo[1] + hi[1]) / 2.0) * k;
        pos2(area.center().x + x as f32, area.center().y - y as f32)
    };
    for ([a, b], colour) in lines {
        painter.line_segment([at(*a), at(*b)], egui::Stroke::new(1.5, *colour));
    }
}

fn sampled(e: &Element) -> Vec<[[f64; 2]; 2]> {
    let points: Vec<[f64; 2]> = match e {
        Element::Line { a, b } => vec![*a, *b],
        Element::Circle { center, radius } => (0..=48)
            .map(|k| {
                let a = f64::from(k) / 48.0 * std::f64::consts::TAU;
                [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
            })
            .collect(),
        Element::Arc {
            center,
            radius,
            start,
            end,
        } => {
            let sweep = (end - start).rem_euclid(360.0);
            (0..=32)
                .map(|k| {
                    let a = (start + sweep * f64::from(k) / 32.0).to_radians();
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
                })
                .collect()
        }
        other => shapeit_io::dxf::sampled(other).0,
    };
    points.windows(2).map(|w| [w[0], w[1]]).collect()
}

impl ShapeItApp {
    pub(crate) fn ask_from_drawing(&mut self) {
        if self.refuse_read_only() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .add_filter(self.tr.tr("drawing-file-filter"), &["dxf", "pdf"])
            .pick_file();
        if let Some(path) = picked {
            self.open_from_drawing(&path);
        }
    }

    pub(crate) fn open_from_drawing(&mut self, path: &Path) {
        let read = std::fs::read(path)
            .map_err(|e| Failed::File(e.to_string()))
            .and_then(|bytes| read_file(&bytes));
        match read {
            Ok(reading) => {
                self.from_drawing = Some(FromDrawingUi {
                    front: reading.front,
                    reading,
                    depth: 0.0,
                    proposed: None,
                });
            }
            Err(Failed::Refused(r)) => self.notices.push(self.tr.tr(refused_key(r))),
            Err(Failed::File(why)) => self
                .notices
                .push(self.tr.tr_args("make-failed-why", &[("why", &why)])),
        }
    }

    pub(crate) fn drawing_check_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.from_drawing.take() else {
            return;
        };
        let fresh = window
            .proposed
            .as_ref()
            .is_some_and(|(f, d, _)| *f == window.front && *d == window.depth);
        if !fresh {
            let options = Options {
                front: Some(window.front),
                depth: (window.depth > 0.0).then_some(window.depth),
            };
            let made = build(&window.reading, &options).map(|part| {
                let lines = preview(&part);
                (part, lines)
            });
            window.proposed = Some((window.front, window.depth, made));
        }
        let Some((_, _, proposed)) = &window.proposed else {
            return;
        };
        let palette = self.palette(ctx);
        let views = &window.reading.views;
        let (front, depth) = (&mut window.front, &mut window.depth);
        let (mut create, mut close) = (false, false);
        let screen = ctx.content_rect();
        let size = screen.size() - vec2(76.0, 76.0);
        egui::Area::new(egui::Id::unique("from-drawing-window"))
            .fixed_pos(screen.min + vec2(24.0, 24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(size);
                        ui.set_max_size(size);
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(260.0, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(260.0);
                                    title(ui, self.tr.tr("from-title"));
                                    ui.horizontal(|ui| {
                                        let text = RichText::new(self.tr.tr("from-create"))
                                            .color(palette.on_accent);
                                        let button = egui::Button::new(text).fill(palette.accent);
                                        create = ui.add_enabled(proposed.is_ok(), button).clicked();
                                        close =
                                            ui.button(self.tr.tr("path-dialog-cancel")).clicked();
                                    });
                                    ui.separator();
                                    ui.label(self.tr.tr("from-view"));
                                    ui.horizontal_wrapped(|ui| {
                                        for i in 0..views.len() {
                                            let name = self.tr.tr_args(
                                                "from-view-number",
                                                &[("number", &(i + 1).to_string())],
                                            );
                                            ui.selectable_value(front, i, name);
                                        }
                                    });
                                    let name = ui.label(self.tr.tr("from-depth")).id;
                                    ui.add(
                                        egui::DragValue::new(depth)
                                            .range(0.0..=10_000.0)
                                            .speed(0.5),
                                    )
                                    .labelled_by(name);
                                    ui.separator();
                                    egui::ScrollArea::vertical()
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| match proposed {
                                            Err(r) => {
                                                ui.colored_label(
                                                    palette.warning,
                                                    self.tr.tr(refused_key(*r)),
                                                );
                                            }
                                            Ok((part, _)) => {
                                                let mut list =
                                                    |head: String, facts: &[Fact], colour| {
                                                        if facts.is_empty() {
                                                            return;
                                                        }
                                                        ui.label(
                                                            RichText::new(head)
                                                                .strong()
                                                                .color(colour),
                                                        );
                                                        for f in facts {
                                                            ui.label(format!(
                                                                "{} {}",
                                                                self.tr.tr(fact_key(f.code)),
                                                                f.value
                                                            ));
                                                        }
                                                        ui.add_space(6.0);
                                                    };
                                                list(
                                                    self.tr.tr("from-read"),
                                                    &part.read,
                                                    palette.success,
                                                );
                                                list(
                                                    self.tr.tr("from-assumed"),
                                                    &part.guessed,
                                                    palette.warning,
                                                );
                                            }
                                        });
                                },
                            );
                            let rest = ui.available_size();
                            let (area, _) = ui.allocate_exact_size(rest, egui::Sense::hover());
                            let (left, right) = area.split_left_right_at_fraction(0.55);
                            let painter = ui.painter_at(area);
                            painter.rect_filled(left.shrink(4.0), 6.0, shapeit_ui_kit::PAPER);
                            let mut lines = Vec::new();
                            for (i, view) in views.iter().enumerate() {
                                let colour = if i == *front {
                                    palette.accent
                                } else {
                                    shapeit_ui_kit::INK
                                };
                                for (e, _) in &view.lines {
                                    lines.extend(sampled(e).into_iter().map(|l| (l, colour)));
                                }
                            }
                            paint(&painter, left, &lines);
                            painter.rect_filled(right.shrink(4.0), 6.0, palette.surface_sunken);
                            painter.text(
                                right.left_top() + vec2(16.0, 14.0),
                                egui::Align2::LEFT_TOP,
                                self.tr.tr("from-preview"),
                                egui::FontId::proportional(13.0),
                                palette.text_muted,
                            );
                            if let Ok((_, model)) = proposed {
                                let lines: Vec<_> =
                                    model.iter().map(|l| (*l, palette.text)).collect();
                                paint(&painter, right.shrink(12.0), &lines);
                            }
                        });
                    });
            });
        if create {
            self.create_from_drawing(&window);
        } else if !close {
            self.from_drawing = Some(window);
        }
    }

    pub(crate) fn create_from_drawing(&mut self, window: &FromDrawingUi) {
        let Some((_, _, Ok((part, _)))) = &window.proposed else {
            return;
        };
        self.workspace.change(&self.tr.tr("from-title"), |d| {
            part.apply(d);
        });
        self.notices.push(self.tr.tr("from-made"));
    }
}
