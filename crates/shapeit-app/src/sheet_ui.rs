//! Sheet metal in the window (phase 8, Д-7): the commands that start the
//! sheet cards, the flat pattern window with its bend table and making
//! rules, and the nesting window that lays flat parts out on stock sheets.

use eframe::egui;
use egui::{Color32, RichText, Stroke, pos2, vec2};
use shapeit_document::{Operation, StepId};
use shapeit_sheetmetal::flat::Flat;
use shapeit_sheetmetal::nest::{Layout, Stock};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::feature_card::{FeatureCard, Kind};

/// The flat pattern window of a sheet body.
#[derive(Clone, Debug)]
pub struct FlatWindow {
    pub body: StepId,
}

/// The nesting window: the stock and how many of each sheet body.
#[derive(Clone, Debug)]
pub struct NestWindow {
    pub width: String,
    pub height: String,
    pub gap: String,
    /// 0: as drawn, 1: by 90°, 2: by 45°.
    pub turns: usize,
    pub grain: bool,
    pub counts: Vec<(StepId, String)>,
    pub sheet: usize,
}

#[derive(Default)]
pub struct SheetUi {
    pub flat: Option<FlatWindow>,
    pub nest: Option<NestWindow>,
}

impl ShapeItApp {
    /// The sheet body selected, or the only one, or the one a selected
    /// part is on.
    fn sheet_body(&mut self) -> Option<StepId> {
        let document = self.workspace.document();
        let is_sheet = |id: &StepId| shapeit_document::sheet::is_sheet(document, *id);
        let picked = self
            .workspace
            .selection
            .iter()
            .copied()
            .find(is_sheet)
            .or_else(|| self.workspace.parts.iter().map(|(b, _)| *b).find(is_sheet))
            .or_else(|| {
                let all: Vec<StepId> = self
                    .workspace
                    .built
                    .meshes
                    .keys()
                    .copied()
                    .filter(is_sheet)
                    .collect();
                (all.len() == 1).then(|| all[0])
            });
        if picked.is_none() {
            self.notices.push(self.tr.tr("sheet-needs-sheet"));
        }
        picked
    }

    fn open_sheet_card(&mut self, kind: Kind, sketch: StepId, regions: Vec<[f64; 2]>) {
        self.feature = Some(
            FeatureCard::new(kind, sketch, regions, None)
                .with_units(self.workspace.document().units),
        );
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    /// The sketch being edited (with its regions) or the last sketch.
    fn sheet_sketch(&mut self) -> Option<(StepId, Vec<[f64; 2]>)> {
        if let Some(mode) = self.sketch.take() {
            return Some((mode.step, mode.regions.clone()));
        }
        let last = self
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .find(|s| matches!(s.operation, Operation::Sketch { .. }) && !s.suppressed)
            .map(|s| s.id);
        if last.is_none() {
            self.notices.push(self.tr.tr("feature-needs-sketch"));
        }
        last.map(|s| (s, Vec::new()))
    }

    pub(crate) fn start_sheet(&mut self, id: shapeit_commands::CommandId) {
        use shapeit_commands::CommandId;
        if id == CommandId::FlatPattern {
            if let Some(body) = self.sheet_body() {
                self.sheet.flat = Some(FlatWindow { body });
            }
            return;
        }
        if id == CommandId::Nesting {
            self.open_nesting();
            return;
        }
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        match id {
            CommandId::SheetBase => {
                if let Some((sketch, regions)) = self.sheet_sketch() {
                    self.open_sheet_card(Kind::SheetBase, sketch, regions);
                }
            }
            CommandId::Flange | CommandId::Hem => {
                let hem = id == CommandId::Hem;
                let edge = self.workspace.parts.iter().find_map(|(b, p)| match p {
                    shapeit_document::commands::Part::Edge(k) => Some((*b, *k)),
                    _ => None,
                });
                let Some((body, k)) = edge else {
                    self.notices.push(self.tr.tr("sheet-needs-edge"));
                    return;
                };
                if !shapeit_document::sheet::is_sheet(self.workspace.document(), body) {
                    self.notices.push(self.tr.tr("sheet-needs-sheet"));
                    return;
                }
                let Some(at) = self
                    .workspace
                    .built
                    .meshes
                    .get(&body)
                    .and_then(|m| crate::picking::edge_middle(m, k))
                else {
                    return;
                };
                self.open_sheet_card(Kind::Flange { body, at, hem }, StepId(0), Vec::new());
            }
            CommandId::Fold => {
                let Some(body) = self.sheet_body() else {
                    return;
                };
                // The fold line: the first line of the sketch being edited
                // or of the last sketch.
                let Some((sketch, _)) = self.sheet_sketch() else {
                    return;
                };
                let line = match self.workspace.document().step(sketch).map(|s| &s.operation) {
                    Some(Operation::Sketch { sketch: drawn }) => {
                        drawn.curves.iter().find_map(|c| match c.geometry {
                            shapeit_sketch::Geometry::Line { a, b } if !c.construction => Some((
                                drawn.plane.to_world(drawn.at(a)),
                                drawn.plane.to_world(drawn.at(b)),
                            )),
                            _ => None,
                        })
                    }
                    _ => None,
                };
                let Some((from, to)) = line else {
                    self.notices.push(self.tr.tr("sheet-needs-line"));
                    return;
                };
                self.open_sheet_card(Kind::Fold { body, from, to }, sketch, Vec::new());
            }
            CommandId::SheetCut => {
                let Some(body) = self.sheet_body() else {
                    return;
                };
                if let Some((sketch, regions)) = self.sheet_sketch() {
                    self.open_sheet_card(Kind::SheetCut { body }, sketch, regions);
                }
            }
            _ => {}
        }
    }

    fn body_name(&self, body: StepId) -> String {
        self.workspace
            .document()
            .looks
            .get(&body)
            .map(|l| l.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.tr.tr_args("sheet-body", &[("n", &body.0.to_string())]))
    }

    fn open_nesting(&mut self) {
        let document = self.workspace.document();
        let counts: Vec<(StepId, String)> = self
            .workspace
            .built
            .meshes
            .keys()
            .copied()
            .filter(|b| shapeit_document::sheet::is_sheet(document, *b))
            .map(|b| (b, "1".to_owned()))
            .collect();
        if counts.is_empty() {
            self.notices.push(self.tr.tr("sheet-needs-sheet"));
            return;
        }
        self.sheet.nest = Some(NestWindow {
            width: "1250".into(),
            height: "2500".into(),
            gap: "5".into(),
            turns: 1,
            grain: false,
            counts,
            sheet: 0,
        });
    }

    fn save_bytes(&mut self, name: &str, ext: &str, bytes: &[u8]) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter(ext.to_uppercase(), &[ext])
            .set_file_name(format!("{name}.{ext}"));
        if let Some(dir) = self.workspace.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(mut path) = dialog.save_file() {
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            match std::fs::write(&path, bytes) {
                Ok(()) => self.notices.push(
                    self.tr.tr_args(
                        "sheet-saved",
                        &[(
                            "file",
                            &path
                                .file_name()
                                .map(|f| f.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        )],
                    ),
                ),
                Err(e) => self.notices.push(
                    self.tr
                        .tr_args("sheet-save-failed", &[("why", &e.to_string())]),
                ),
            }
        }
    }

    /// The flat pattern window.
    pub(crate) fn flat_window(&mut self, ctx: &egui::Context) {
        let Some(win) = self.sheet.flat.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let document = self.workspace.document();
        let units = document.units;
        let decimals = usize::from(self.settings.decimals.min(6));
        let flat = shapeit_document::sheet::flat_of(document, win.body);
        let name = self.body_name(win.body);
        let tr = &self.tr;
        let sizes = crate::units::Sizes {
            units,
            decimals,
            tr,
        };
        let mut open = true;
        let mut export: Option<&'static str> = None;
        let mut nest = false;
        egui::Window::new(tr.tr_args("sheet-flat-title", &[("name", &name)]))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(480.0);
                let (sheet, flat, findings) = match &flat {
                    Ok(x) => x,
                    Err(why) => {
                        ui.colored_label(palette.danger, why);
                        return;
                    }
                };
                let size = flat.size();
                ui.label(
                    RichText::new(tr.tr_args(
                        "sheet-flat-summary",
                        &[
                            ("width", &sizes.length(size[0])),
                            ("height", &sizes.length(size[1])),
                            ("thickness", &sizes.length(sheet.gauge.thickness)),
                            (
                                "k",
                                &crate::units::fixed(
                                    sheet.gauge.k_factor,
                                    2,
                                    tr.language() == shapeit_i18n::Language::Russian,
                                ),
                            ),
                        ],
                    ))
                    .color(palette.text_muted),
                );
                ui.add_space(6.0);
                draw_flat(ui, &palette, flat, 480.0, 280.0);
                ui.horizontal(|ui| {
                    legend(ui, &palette, palette.accent, &tr.tr("sheet-bend-up"));
                    legend(ui, &palette, palette.warning, &tr.tr("sheet-bend-down"));
                });
                ui.add_space(8.0);
                if flat.table.is_empty() {
                    ui.label(RichText::new(tr.tr("sheet-no-bends")).color(palette.text_muted));
                } else {
                    egui::Frame::new()
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0, palette.border))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::Grid::new("bend-table")
                                .num_columns(6)
                                .spacing(vec2(14.0, 4.0))
                                .striped(true)
                                .show(ui, |ui| {
                                    for key in (0..6).map(column_key) {
                                        ui.label(RichText::new(tr.tr(key)).strong().size(12.0));
                                    }
                                    ui.end_row();
                                    for row in &flat.table {
                                        ui.label(row.number.to_string());
                                        ui.label(sizes.angle(row.angle));
                                        ui.label(sizes.length(row.radius));
                                        let color = if row.up {
                                            palette.accent
                                        } else {
                                            palette.warning
                                        };
                                        let key = direction_key(row.up);
                                        ui.label(RichText::new(tr.tr(key)).color(color));
                                        ui.label(sizes.length(row.length));
                                        ui.label(sizes.length(row.allowance));
                                        ui.end_row();
                                    }
                                });
                        });
                }
                ui.add_space(6.0);
                if findings.is_empty() {
                    ui.label(
                        RichText::new(format!("✓ {}", tr.tr("sheet-rules-ok")))
                            .color(palette.success),
                    );
                } else {
                    for f in findings {
                        ui.label(
                            RichText::new(format!("⚠ {}", finding_words(tr, f, &sizes)))
                                .color(palette.warning),
                        );
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(tr.tr("sheet-export-dxf")).clicked() {
                        export = Some("dxf");
                    }
                    if ui.button(tr.tr("sheet-export-svg")).clicked() {
                        export = Some("svg");
                    }
                    if ui.button(tr.tr("cmd-nesting")).clicked() {
                        nest = true;
                    }
                });
            });
        if !open {
            self.sheet.flat = None;
        }
        if let (Some(ext), Ok((_, flat, _))) = (export, &flat) {
            let bytes = if ext == "dxf" { flat.dxf() } else { flat.svg() };
            self.save_bytes(&name, ext, &bytes);
        }
        if nest {
            // One window at a time in the middle of the view.
            self.sheet.flat = None;
            self.open_nesting();
        }
    }

    /// The nesting window.
    pub(crate) fn nest_window(&mut self, ctx: &egui::Context) {
        let Some(mut win) = self.sheet.nest.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let document = self.workspace.document();
        let units = document.units;
        let mm = |text: &str| {
            shapeit_numbers::evaluate_plain(text)
                .ok()
                .map(|v| v * units.millimetres())
        };
        let stock = match (mm(&win.width), mm(&win.height), mm(&win.gap)) {
            (Some(width), Some(height), Some(gap)) => Some(Stock {
                width,
                height,
                gap,
                step: [0.0, 90.0, 45.0][win.turns.min(2)],
                grain: win.grain,
            }),
            _ => None,
        };
        let names: Vec<String> = win.counts.iter().map(|(b, _)| self.body_name(*b)).collect();
        let mut parts = Vec::new();
        let mut missing = Vec::new();
        for ((body, count), name) in win.counts.iter().zip(&names) {
            let count = count.trim().parse::<usize>().unwrap_or(0);
            if count == 0 {
                continue;
            }
            match shapeit_document::sheet::flat_of(document, *body)
                .ok()
                .and_then(|(_, f, _)| f.nest_part(name, count))
            {
                Some(p) => parts.push(p),
                None => missing.push(name.clone()),
            }
        }
        let layout: Result<Layout, String> = match &stock {
            None => Err(self.tr.tr("sheet-nest-bad-stock")),
            Some(stock) => shapeit_sheetmetal::nest::nest(&parts, stock).map_err(|e| e.detail),
        };
        let tr = &self.tr;
        let unit = crate::units::unit_name(tr, units);
        let mut open = true;
        let mut export = false;
        egui::Window::new(tr.tr("cmd-nesting"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.horizontal(|ui| {
                    for (key, text) in [
                        (stock_key(0), &mut win.width),
                        (stock_key(1), &mut win.height),
                        (stock_key(2), &mut win.gap),
                    ] {
                        ui.vertical(|ui| {
                            let label = ui.label(
                                RichText::new(tr.tr(key))
                                    .size(12.0)
                                    .color(palette.text_muted),
                            );
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(text).desired_width(70.0))
                                    .labelled_by(label.id);
                                ui.label(&unit);
                            });
                        });
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr.tr("sheet-nest-turns"));
                    for (i, key) in (0..3).map(turn_key).enumerate() {
                        if chip(ui, &palette, &tr.tr(key), win.turns == i).clicked() {
                            win.turns = i;
                        }
                    }
                });
                ui.checkbox(&mut win.grain, tr.tr("sheet-nest-grain"));
                ui.add_space(6.0);
                egui::Grid::new("nest-counts")
                    .num_columns(2)
                    .spacing(vec2(12.0, 4.0))
                    .show(ui, |ui| {
                        for ((_, count), name) in win.counts.iter_mut().zip(&names) {
                            let label = ui.label(name);
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(count).desired_width(48.0))
                                    .labelled_by(label.id);
                                ui.label(
                                    RichText::new(tr.tr("sheet-nest-pieces"))
                                        .color(palette.text_muted),
                                );
                            });
                            ui.end_row();
                        }
                    });
                for name in &missing {
                    ui.colored_label(
                        palette.warning,
                        tr.tr_args("sheet-nest-skipped", &[("name", name)]),
                    );
                }
                ui.add_space(6.0);
                match &layout {
                    Err(why) => {
                        ui.colored_label(palette.danger, why);
                    }
                    Ok(layout) => {
                        win.sheet = win.sheet.min(layout.sheets.saturating_sub(1));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr.tr_args(
                                    "sheet-nest-summary",
                                    &[
                                        ("sheets", &layout.sheets.to_string()),
                                        ("usage", &format!("{:.0}", layout.usage * 100.0)),
                                    ],
                                ))
                                .strong(),
                            );
                            if layout.sheets > 1 {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add_enabled(
                                                win.sheet + 1 < layout.sheets,
                                                egui::Button::new("›"),
                                            )
                                            .clicked()
                                        {
                                            win.sheet += 1;
                                        }
                                        ui.label(format!("{} / {}", win.sheet + 1, layout.sheets));
                                        if ui
                                            .add_enabled(win.sheet > 0, egui::Button::new("‹"))
                                            .clicked()
                                        {
                                            win.sheet -= 1;
                                        }
                                    },
                                );
                            }
                        });
                        if let Some(stock) = &stock {
                            draw_sheet(ui, &palette, layout, stock, win.sheet, 520.0, 300.0);
                        }
                        if ui.button(tr.tr("sheet-export-dxf")).clicked() {
                            export = true;
                        }
                    }
                }
            });
        self.sheet.nest = open.then_some(win);
        if export && let (Ok(layout), Some(stock)) = (&layout, &stock) {
            let bytes = layout.dxf(stock);
            self.save_bytes(&self.tr.tr("sheet-nest-file"), "dxf", &bytes);
        }
    }
}

fn chip(ui: &mut egui::Ui, palette: &Palette, text: &str, on: bool) -> egui::Response {
    let (fill, color, stroke) = if on {
        (palette.accent, palette.on_accent, palette.accent)
    } else {
        (palette.surface, palette.text, palette.border)
    };
    let response = ui.add(
        egui::Button::new(RichText::new(text).color(color).size(12.5))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(12.0)
            .min_size(vec2(0.0, 24.0)),
    );
    let name = text.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &name));
    response
}

fn legend(ui: &mut egui::Ui, palette: &Palette, color: Color32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 10.0), egui::Sense::hover());
    let y = rect.center().y;
    for k in 0..3 {
        let x = rect.left() + k as f32 * 7.0;
        ui.painter()
            .line_segment([pos2(x, y), pos2(x + 4.0, y)], Stroke::new(1.5, color));
    }
    ui.label(RichText::new(text).size(12.0).color(palette.text_muted));
}

/// Draws the flat pattern fitted into `w` × `h`.
fn draw_flat(ui: &mut egui::Ui, palette: &Palette, flat: &Flat, w: f32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, palette.surface_sunken);
    let size = flat.size();
    if size[0] <= 0.0 || size[1] <= 0.0 {
        return;
    }
    let scale = ((f64::from(w) - 32.0) / size[0]).min((f64::from(h) - 32.0) / size[1]);
    let centre = [
        (flat.min[0] + flat.max[0]) / 2.0,
        (flat.min[1] + flat.max[1]) / 2.0,
    ];
    let to = |p: [f64; 2]| {
        pos2(
            rect.center().x + ((p[0] - centre[0]) * scale) as f32,
            rect.center().y - ((p[1] - centre[1]) * scale) as f32,
        )
    };
    let seg = |s: &shapeit_core::profile::Segment, stroke: Stroke| {
        let pts: Vec<egui::Pos2> = (0..=16)
            .map(|i| to(segment_point(s, f64::from(i) / 16.0)))
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    };
    if let Some(poly) = flat.outline_polygon() {
        let pts: Vec<egui::Pos2> = poly.iter().map(|p| to(*p)).collect();
        painter.add(egui::Shape::Path(egui::epaint::PathShape {
            points: pts,
            closed: true,
            fill: palette.accent.gamma_multiply(0.08),
            stroke: Stroke::NONE.into(),
        }));
    }
    let ink = Stroke::new(1.5, palette.text);
    for s in &flat.outline {
        seg(s, ink);
    }
    for c in &flat.cuts {
        for s in c {
            seg(s, ink);
        }
    }
    for (a, b, row) in &flat.bend_lines {
        let up = flat.table.get(*row).is_none_or(|r| r.up);
        let color = if up { palette.accent } else { palette.warning };
        let (pa, pb) = (to(*a), to(*b));
        let len = (pb - pa).length();
        let n = (len / 8.0).floor().max(1.0) as usize;
        for k in (0..n).step_by(2) {
            let t0 = k as f32 / n as f32;
            let t1 = ((k + 1) as f32 / n as f32).min(1.0);
            painter.line_segment(
                [pa + (pb - pa) * t0, pa + (pb - pa) * t1],
                Stroke::new(1.5, color),
            );
        }
        // The bend's number beside its middle.
        let mid = pa + (pb - pa) * 0.5;
        painter.circle_filled(mid, 8.0, color);
        painter.text(
            mid,
            egui::Align2::CENTER_CENTER,
            (row + 1).to_string(),
            egui::FontId::proportional(10.0),
            palette.on_accent,
        );
    }
}

fn segment_point(s: &shapeit_core::profile::Segment, t: f64) -> [f64; 2] {
    match *s {
        shapeit_core::profile::Segment::Line { a, b } => {
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }
        shapeit_core::profile::Segment::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let angle = start + sweep * t;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        }
    }
}

/// Draws one stock sheet of the layout fitted into `w` × `h`.
fn draw_sheet(
    ui: &mut egui::Ui,
    palette: &Palette,
    layout: &Layout,
    stock: &Stock,
    sheet: usize,
    w: f32,
    h: f32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, palette.surface_sunken);
    // A sheet longer the other way than the view is drawn turned.
    let turn = (stock.height > stock.width) != (h > w);
    let (sw, sh) = if turn {
        (stock.height, stock.width)
    } else {
        (stock.width, stock.height)
    };
    let scale = ((f64::from(w) - 24.0) / sw).min((f64::from(h) - 24.0) / sh);
    let origin = pos2(
        rect.center().x - (sw * scale / 2.0) as f32,
        rect.center().y + (sh * scale / 2.0) as f32,
    );
    let to = |p: [f64; 2]| {
        let (x, y) = if turn { (p[1], p[0]) } else { (p[0], p[1]) };
        pos2(origin.x + (x * scale) as f32, origin.y - (y * scale) as f32)
    };
    painter.rect(
        egui::Rect::from_two_pos(to([0.0, 0.0]), to([stock.width, stock.height])),
        2.0,
        palette.surface,
        Stroke::new(1.0, palette.border),
        egui::StrokeKind::Middle,
    );
    let colors = [
        palette.accent,
        palette.success,
        palette.warning,
        palette.diff_changed,
    ];
    for p in layout.placed.iter().filter(|p| p.sheet == sheet) {
        let color = colors[p.part % colors.len()];
        let pts: Vec<egui::Pos2> = p.outline.iter().map(|q| to(*q)).collect();
        painter.add(egui::Shape::Path(egui::epaint::PathShape {
            points: pts,
            closed: true,
            fill: color.gamma_multiply(0.25),
            stroke: Stroke::new(1.2, color).into(),
        }));
        for hole in &p.holes {
            let pts: Vec<egui::Pos2> = hole.iter().map(|q| to(*q)).collect();
            painter.add(egui::Shape::closed_line(pts, Stroke::new(1.0, color)));
        }
    }
}

fn finding_words(
    tr: &shapeit_i18n::Localizer,
    f: &shapeit_sheetmetal::rules::Finding,
    sizes: &crate::units::Sizes,
) -> String {
    use shapeit_sheetmetal::rules::Finding;
    match f {
        Finding::ShortFlange {
            wall,
            length,
            limit,
        } => tr.tr_args(
            "sheet-rule-short",
            &[
                ("wall", &wall.to_string()),
                ("length", &sizes.length(*length)),
                ("limit", &sizes.length(*limit)),
            ],
        ),
        Finding::HoleNearBend {
            wall,
            bend,
            distance,
            limit,
        } => tr.tr_args(
            "sheet-rule-hole",
            &[
                ("wall", &wall.to_string()),
                ("bend", &bend.to_string()),
                ("distance", &sizes.length(*distance)),
                ("limit", &sizes.length(*limit)),
            ],
        ),
        Finding::TightBend {
            bend,
            radius,
            limit,
        } => tr.tr_args(
            "sheet-rule-tight",
            &[
                ("bend", &bend.to_string()),
                ("radius", &sizes.length(*radius)),
                ("limit", &sizes.length(*limit)),
            ],
        ),
    }
}

fn column_key(i: usize) -> &'static str {
    match i {
        0 => "sheet-col-number",
        1 => "sheet-col-angle",
        2 => "sheet-col-radius",
        3 => "sheet-col-direction",
        4 => "sheet-col-length",
        _ => "sheet-col-allowance",
    }
}

fn direction_key(up: bool) -> &'static str {
    match u8::from(up) {
        1 => "sheet-up",
        _ => "sheet-down-short",
    }
}

fn stock_key(i: usize) -> &'static str {
    match i {
        0 => "sheet-nest-width",
        1 => "sheet-nest-height",
        _ => "sheet-nest-gap",
    }
}

fn turn_key(i: usize) -> &'static str {
    match i {
        0 => "sheet-turn-none",
        1 => "sheet-turn-90",
        _ => "sheet-turn-45",
    }
}
