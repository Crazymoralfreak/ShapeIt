//! A picture made into a sketch (Д-12), and an enclosure made for a board
//! (Д-3): the two dialogs an import of a picture or a board file opens.

use eframe::egui::{self, RichText, Sense, Stroke, pos2, vec2};
use shapeit_document::{BodyLook, Operation};
use shapeit_io::trace::{Options, Traced};
use shapeit_io::{Drawing, Element};
use shapeit_library::enclosure::{BoardShape, Params};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

pub struct TraceDialog {
    pub file: String,
    bytes: Vec<u8>,
    pub options: Options,
    /// Width of the picture in mm, for the scale.
    pub width_mm: f64,
    pub auto_threshold: bool,
    traced: Option<Result<Traced, String>>,
    /// Options the trace on screen was made with.
    traced_with: Option<(Options, f64)>,
}

pub struct EnclosureDialog {
    pub file: String,
    pub board: BoardShape,
    pub params: Params,
    pub lid: bool,
    pub show_board: bool,
}

/// The drawing scaled into `rect`, y up.
pub fn paint_drawing(painter: &egui::Painter, rect: egui::Rect, drawing: &Drawing, stroke: Stroke) {
    let Some((lo, hi)) = drawing.bounds() else {
        return;
    };
    let size = [(hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9)];
    let k = ((rect.width() - 16.0) as f64 / size[0]).min((rect.height() - 16.0) as f64 / size[1]);
    let off = [
        rect.center().x as f64 - (lo[0] + size[0] / 2.0) * k,
        rect.center().y as f64 + (lo[1] + size[1] / 2.0) * k,
    ];
    let to = |p: [f64; 2]| pos2((off[0] + p[0] * k) as f32, (off[1] - p[1] * k) as f32);
    for e in &drawing.elements {
        let (points, closed) = shapeit_io::dxf::sampled(e);
        let mut pts: Vec<egui::Pos2> = points.iter().map(|&p| to(p)).collect();
        if closed && let Some(&first) = pts.first() {
            pts.push(first);
        }
        if let Element::Circle { center, radius } = e {
            painter.circle_stroke(to(*center), (*radius * k) as f32, stroke);
        } else {
            painter.add(egui::Shape::line(pts, stroke));
        }
    }
}

fn field(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    unit: &str,
) -> bool {
    ui.horizontal(|ui| {
        let l = ui.add_sized([150.0, 20.0], egui::Label::new(label));
        ui.add(
            egui::DragValue::new(value)
                .range(range)
                .speed(0.1)
                .max_decimals(2)
                .suffix(format!(" {unit}")),
        )
        .labelled_by(l.id)
        .changed()
    })
    .inner
}

impl TraceDialog {
    fn retrace(&mut self) {
        let mut options = self.options.clone();
        if self.auto_threshold {
            options.threshold = None;
        }
        let key = (options.clone(), self.width_mm);
        if self.traced_with.as_ref() == Some(&key) {
            return;
        }
        // The size comes from a first trace; the scale from the width.
        let result = shapeit_io::trace::grey(&self.bytes)
            .map_err(|e| e.0)
            .and_then(|(_, w, _, scale)| {
                let width_px = (f64::from(w) * scale).max(1.0);
                options.mm_per_px = self.width_mm / width_px;
                shapeit_io::trace::trace(&self.bytes, &options).map_err(|e| e.0)
            });
        if let (true, Ok(t)) = (self.auto_threshold, &result) {
            self.options.threshold = Some(t.threshold);
        }
        self.traced = Some(result);
        self.traced_with = Some(key);
    }
}

impl ShapeItApp {
    pub(crate) fn open_trace(&mut self, file: String, bytes: Vec<u8>) {
        let mut dialog = TraceDialog {
            file,
            bytes,
            options: Options::default(),
            width_mm: 50.0,
            auto_threshold: true,
            traced: None,
            traced_with: None,
        };
        dialog.retrace();
        if shapeit_io::trace::grey(&dialog.bytes).is_err()
            && let Some(Err(reason)) = &dialog.traced
        {
            self.notices.push(self.tr.tr_args(
                "import-failed",
                &[("file", &dialog.file), ("reason", reason)],
            ));
            return;
        }
        self.trace = Some(dialog);
    }

    pub(crate) fn trace_window(&mut self, ctx: &egui::Context) {
        if self.trace.is_none() {
            return;
        }
        let palette: Palette = self.palette(ctx);
        let Some(dialog) = &mut self.trace else {
            return;
        };
        let tr = &self.tr;
        let units = self.workspace.document().units;
        let unit = crate::units::unit_name(tr, units);
        let mut open = true;
        let mut make = false;
        let mut cancel = false;
        egui::Window::new(tr.tr_args("trace-title", &[("file", &dialog.file)]))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(300.0, 260.0), Sense::hover());
                    ui.painter().rect_filled(rect, 8.0, palette.surface_sunken);
                    match &dialog.traced {
                        Some(Ok(t)) => paint_drawing(
                            ui.painter(),
                            rect,
                            &t.drawing,
                            Stroke::new(1.5, palette.accent),
                        ),
                        Some(Err(e)) => {
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                e,
                                egui::FontId::proportional(13.0),
                                palette.text_muted,
                            );
                        }
                        None => {}
                    }
                    ui.vertical(|ui| {
                        ui.set_width(232.0);
                        let mut changed = false;
                        ui.label(
                            RichText::new(tr.tr("trace-shape"))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.horizontal(|ui| {
                            changed |= ui
                                .selectable_value(
                                    &mut dialog.options.dark,
                                    true,
                                    tr.tr("trace-dark"),
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(
                                    &mut dialog.options.dark,
                                    false,
                                    tr.tr("trace-light"),
                                )
                                .changed();
                        });
                        changed |= ui
                            .checkbox(&mut dialog.auto_threshold, tr.tr("trace-auto"))
                            .changed();
                        ui.add_enabled_ui(!dialog.auto_threshold, |ui| {
                            let mut t = dialog.options.threshold.unwrap_or(128);
                            let label = ui.label(tr.tr("trace-threshold"));
                            if ui
                                .add(egui::Slider::new(&mut t, 1..=254))
                                .labelled_by(label.id)
                                .changed()
                            {
                                dialog.options.threshold = Some(t);
                                changed = true;
                            }
                        });
                        let mut smooth = dialog.options.smooth;
                        let label = ui.label(tr.tr("trace-smooth"));
                        if ui
                            .add(egui::Slider::new(&mut smooth, 0..=6))
                            .labelled_by(label.id)
                            .changed()
                        {
                            dialog.options.smooth = smooth;
                            changed = true;
                        }
                        let label = ui.label(tr.tr("trace-detail"));
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut dialog.options.detail, 0.2..=4.0)
                                    .logarithmic(true),
                            )
                            .labelled_by(label.id)
                            .changed();
                        ui.add_space(6.0);
                        let f = units.millimetres();
                        let mut shown = dialog.width_mm / f;
                        if field(
                            ui,
                            &tr.tr("trace-width"),
                            &mut shown,
                            0.1 / f..=10_000.0 / f,
                            &unit,
                        ) {
                            dialog.width_mm = shown * f;
                            changed = true;
                        }
                        if changed {
                            dialog.retrace();
                        }
                        if let Some(Ok(t)) = &dialog.traced {
                            let h = dialog.width_mm * f64::from(t.size[1])
                                / f64::from(t.size[0].max(1));
                            ui.label(
                                RichText::new(tr.tr_args(
                                    "trace-found",
                                    &[
                                        ("count", &t.outlines.to_string()),
                                        ("height", &crate::units::length_text(h, units)),
                                        ("unit", &unit),
                                    ],
                                ))
                                .small()
                                .color(palette.text_muted),
                            );
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let ok = matches!(dialog.traced, Some(Ok(_)));
                    let button = egui::Button::new(
                        RichText::new(tr.tr("trace-make")).color(palette.on_accent),
                    )
                    .fill(palette.accent)
                    .corner_radius(6.0);
                    if ui.add_enabled(ok, button).clicked() {
                        make = true;
                    }
                    if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if make {
            if let Some(TraceDialog {
                traced: Some(Ok(t)),
                file,
                ..
            }) = self.trace.take()
            {
                let mut sketch = t.drawing.to_sketch(shapeit_sketch::SketchPlane::xy());
                shapeit_io::trace::constrain(&mut sketch);
                let label = self.tr.tr_args("import-step", &[("file", &file)]);
                self.workspace
                    .change(&label, |d| d.push(Operation::Sketch { sketch }));
                self.frame_after_build = true;
            }
        } else if cancel || !open {
            self.trace = None;
        }
    }

    pub(crate) fn open_enclosure(&mut self, file: String, board: shapeit_io::board::Board) {
        let Some(shape) = shapeit_document::import::board_shape(&board) else {
            self.notices.push(self.tr.tr_args(
                "import-failed",
                &[("file", &file), ("reason", "no outline")],
            ));
            return;
        };
        self.enclosure = Some(EnclosureDialog {
            file,
            board: shape,
            params: Params::default(),
            lid: true,
            show_board: true,
        });
    }

    pub(crate) fn enclosure_window(&mut self, ctx: &egui::Context) {
        if self.enclosure.is_none() {
            return;
        }
        let palette = self.palette(ctx);
        let Some(dialog) = &mut self.enclosure else {
            return;
        };
        let tr = &self.tr;
        let units = self.workspace.document().units;
        let unit = crate::units::unit_name(tr, units);
        let f = units.millimetres();
        let mut open = true;
        let mut make = false;
        let mut cancel = false;
        egui::Window::new(tr.tr_args("enclosure-title", &[("file", &dialog.file)]))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                let b = &dialog.board;
                let size = [b.max[0] - b.min[0], b.max[1] - b.min[1], b.thickness];
                ui.label(
                    RichText::new(tr.tr_args(
                        "enclosure-board",
                        &[
                            (
                                "size",
                                &format!(
                                    "{} × {} × {} {unit}",
                                    crate::units::length_text(size[0], units),
                                    crate::units::length_text(size[1], units),
                                    crate::units::length_text(size[2], units)
                                ),
                            ),
                            ("holes", &b.holes.len().to_string()),
                            ("ports", &b.openings.len().to_string()),
                        ],
                    ))
                    .color(palette.text_muted),
                );
                ui.add_space(8.0);
                let p = &mut dialog.params;
                for (label, value, lo, hi) in [
                    (tr.tr("enclosure-wall"), &mut p.wall, 0.8, 20.0),
                    (tr.tr("enclosure-floor"), &mut p.floor, 0.8, 20.0),
                    (tr.tr("enclosure-clearance"), &mut p.clearance, 0.0, 50.0),
                    (tr.tr("enclosure-standoff"), &mut p.standoff, 1.0, 100.0),
                    (tr.tr("enclosure-above"), &mut p.above, 1.0, 500.0),
                    (tr.tr("enclosure-lid-thickness"), &mut p.lid, 0.8, 20.0),
                    (tr.tr("enclosure-port"), &mut p.port, 1.0, 100.0),
                ] {
                    let mut shown = *value / f;
                    if field(ui, &label, &mut shown, lo / f..=hi / f, &unit) {
                        *value = shown * f;
                    }
                }
                ui.checkbox(&mut dialog.lid, tr.tr("enclosure-lid"));
                ui.checkbox(&mut dialog.show_board, tr.tr("enclosure-show-board"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let button = egui::Button::new(
                        RichText::new(tr.tr("enclosure-make")).color(palette.on_accent),
                    )
                    .fill(palette.accent)
                    .corner_radius(6.0);
                    if ui.add(button).clicked() {
                        make = true;
                    }
                    if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if make {
            if let Some(d) = self.enclosure.take() {
                let label = self.tr.tr_args("enclosure-step", &[("file", &d.file)]);
                let names = [
                    self.tr.tr("enclosure-name-base"),
                    self.tr.tr("enclosure-name-lid"),
                    self.tr.tr("enclosure-name-board"),
                ];
                let top = d.params.board_top(&d.board);
                self.workspace.change(&label, |doc| {
                    let base = doc.push(Operation::Enclosure {
                        board: d.board.clone(),
                        params: d.params.clone(),
                        lid: false,
                    });
                    doc.looks.insert(
                        base,
                        BodyLook {
                            name: names[0].clone(),
                            ..BodyLook::default()
                        },
                    );
                    if d.lid {
                        let lid = doc.push(Operation::Enclosure {
                            board: d.board.clone(),
                            params: d.params.clone(),
                            lid: true,
                        });
                        doc.looks.insert(
                            lid,
                            BodyLook {
                                name: names[1].clone(),
                                ..BodyLook::default()
                            },
                        );
                    }
                    if d.show_board {
                        let b = &d.board;
                        let board = doc.push(Operation::Primitive {
                            primitive: shapeit_core::Primitive::Box {
                                size: [b.max[0] - b.min[0], b.max[1] - b.min[1], b.thickness],
                            },
                            at: [b.min[0], b.min[1], top - b.thickness],
                        });
                        doc.looks.insert(
                            board,
                            BodyLook {
                                name: names[2].clone(),
                                ..BodyLook::default()
                            },
                        );
                    }
                });
                self.frame_after_build = true;
            }
        } else if cancel || !open {
            self.enclosure = None;
        }
    }
}
