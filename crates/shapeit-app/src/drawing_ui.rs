//! The drawing window (plan phase 11): what the sheet holds on the left,
//! the sheet itself on the right, the remarks of the ЕСКД check under the
//! options, and export to PDF, DXF and SVG.

use std::path::Path;

use eframe::egui;
use egui::{RichText, pos2, vec2};
use shapeit_document::commands::Part;
use shapeit_drawing::sheet::{Format, scale_name};
use shapeit_drawing::{
    Detail, Dim, Finding, Form, Layer, Mark, MarkKind, Note, Prim, Sheet, Spec, Standard, View,
    check, dxf, pdf, pdf_pages, svg,
};

use crate::ShapeItApp;
use crate::show_ui::{caption, title};

/// Each sheet with the scale of its views.
type Sheets = Vec<(Sheet, f64)>;

pub(crate) struct DrawingUi {
    pub spec: Spec,
    /// The sheets as drawn, each with its scale, and what they were drawn
    /// from.
    shown: Option<(Spec, u64, Sheets)>,
    /// The sheet looked at.
    pub page: usize,
    note: String,
    extra: Extra,
}

fn view_key(view: View) -> &'static str {
    match view {
        View::Front => "drawing-view-front",
        View::Top => "drawing-view-top",
        View::Left => "drawing-view-left",
        View::Isometric => "drawing-view-isometric",
    }
}

fn finding_key(code: &str) -> &'static str {
    match code {
        "scale" => "drawing-check-scale",
        "name" => "drawing-check-name",
        "designation" => "drawing-check-designation",
        "material" => "drawing-check-material",
        "author" => "drawing-check-author",
        "front" => "drawing-check-front",
        "dimensions" => "drawing-check-dimensions",
        _ => "drawing-check-tolerances",
    }
}

/// The paper with its lines, as large as `area` allows.
fn paint(ui: &egui::Ui, area: egui::Rect, sheet: &Sheet) {
    let scale =
        (f64::from(area.width()) / sheet.width).min(f64::from(area.height()) / sheet.height) as f32;
    let size = vec2(sheet.width as f32, sheet.height as f32) * scale;
    let paper = egui::Rect::from_center_size(area.center(), size);
    let painter = ui.painter_at(area);
    painter.rect_filled(paper, 2.0, shapeit_ui_kit::PAPER);
    let at = |p: [f64; 2]| {
        pos2(
            paper.left() + p[0] as f32 * scale,
            paper.bottom() - p[1] as f32 * scale,
        )
    };
    for item in &sheet.items {
        let colour = match item.layer {
            Layer::Hidden | Layer::Centre => shapeit_ui_kit::PENCIL,
            _ => shapeit_ui_kit::INK,
        };
        let width = (item.layer.width() as f32 * scale).clamp(0.6, 3.0);
        let stroke = egui::Stroke::new(width, colour);
        match item.prim {
            Prim::Line { a, b } => {
                let line = [at(a), at(b)];
                if item.layer == Layer::Hidden {
                    painter.extend(egui::Shape::dashed_line(
                        &line,
                        stroke,
                        4.0 * scale,
                        1.5 * scale,
                    ));
                } else {
                    painter.line_segment(line, stroke);
                }
            }
            Prim::Circle { centre, radius } => {
                painter.circle_stroke(at(centre), radius as f32 * scale, stroke);
            }
        }
    }
}

/// Back and forth over a set of sheets.
fn turn_pages(ui: &mut egui::Ui, tr: &shapeit_i18n::Localizer, page: &mut usize, count: usize) {
    ui.horizontal(|ui| {
        let back = egui::Button::new(tr.tr("drawing-page-back"));
        if ui.add_enabled(*page > 0, back).clicked() {
            *page -= 1;
        }
        ui.label(tr.tr_args(
            "drawing-page",
            &[
                ("n", &(*page + 1).to_string()),
                ("count", &count.to_string()),
            ],
        ));
        let next = egui::Button::new(tr.tr("drawing-page-next"));
        if ui.add_enabled(*page + 1 < count, next).clicked() {
            *page += 1;
        }
    });
}

fn field(ui: &mut egui::Ui, label: String, value: &mut String) {
    // Named after its label, not its place: the findings above come and go
    // with what is typed, and a field that moved would drop the keyboard.
    let id = label.clone();
    let name = ui.label(label).id;
    ui.add(
        egui::TextEdit::singleline(value)
            .id_salt(id)
            .desired_width(f32::INFINITY)
            .char_limit(120),
    )
    .labelled_by(name);
}

/// What is being typed for the next mark.
pub(crate) struct Extra {
    text: String,
    value: f64,
    kind: usize,
}

impl Default for Extra {
    fn default() -> Self {
        Extra {
            text: String::new(),
            value: 3.2,
            kind: 0,
        }
    }
}

const STANDARDS: [(Standard, &str); 3] = [
    (Standard::Eskd, "ЕСКД"),
    (Standard::Iso, "ISO"),
    (Standard::Asme, "ASME"),
];

fn mark_key(kind: usize) -> &'static str {
    match kind {
        0 => "drawing-mark-thread",
        1 => "drawing-mark-weld",
        2 => "drawing-mark-roughness",
        3 => "drawing-mark-datum",
        4 => "drawing-mark-flatness",
        _ => "drawing-mark-perpendicularity",
    }
}

/// Standard, flat pattern, dimensions, marks and detail views; points come
/// from what is picked in the model.
fn annotations(
    ui: &mut egui::Ui,
    tr: &shapeit_i18n::Localizer,
    spec: &mut Spec,
    extra: &mut Extra,
    picks: &[[f64; 3]],
) {
    ui.horizontal(|ui| {
        ui.label(tr.tr("drawing-standard"));
        for (standard, name) in STANDARDS {
            ui.selectable_value(&mut spec.standard, standard, name);
        }
    });
    ui.checkbox(&mut spec.flat_pattern, tr.tr("drawing-flat"));
    ui.label(RichText::new(tr.tr("drawing-additions")).strong());
    ui.horizontal(|ui| {
        let label = ui.label(tr.tr("drawing-mark-text")).id;
        ui.add(
            egui::TextEdit::singleline(&mut extra.text)
                .id_salt("drawing-mark-text")
                .desired_width(80.0),
        )
        .labelled_by(label);
        let label = ui.label(tr.tr("drawing-mark-value")).id;
        ui.add(
            egui::DragValue::new(&mut extra.value)
                .range(0.0..=1000.0)
                .speed(0.1),
        )
        .labelled_by(label);
    });
    let two = picks.len() >= 2;
    ui.horizontal(|ui| {
        let button = egui::Button::new(tr.tr("drawing-dim-add"));
        if ui.add_enabled(two, button).clicked()
            && let [a, b, ..] = picks
        {
            spec.dims.push(Dim {
                view: View::Front,
                a: *a,
                b: *b,
                offset: 10.0,
                tolerance: extra.text.clone(),
            });
        }
        let button = egui::Button::new(tr.tr("drawing-detail-add"));
        if ui.add_enabled(!picks.is_empty(), button).clicked()
            && let [at, ..] = picks
        {
            spec.details.push(Detail {
                view: View::Front,
                at: *at,
                radius: extra.value.max(1.0),
                scale: 4.0,
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        for kind in 0..6 {
            ui.selectable_value(&mut extra.kind, kind, tr.tr(mark_key(kind)));
        }
    });
    let button = egui::Button::new(tr.tr("drawing-mark-add"));
    if ui.add_enabled(!picks.is_empty(), button).clicked()
        && let [at, ..] = picks
    {
        let text = extra.text.trim().to_owned();
        let or = |fallback: &str| {
            if text.is_empty() {
                fallback.to_owned()
            } else {
                text.clone()
            }
        };
        let what = match extra.kind {
            0 => MarkKind::Thread { size: or("M6") },
            1 => MarkKind::Weld {
                leg: extra.value,
                around: false,
            },
            2 => MarkKind::Roughness { ra: extra.value },
            3 => MarkKind::Datum { letter: or("А") },
            4 => MarkKind::Tolerance {
                form: Form::Flatness,
                value: extra.value,
                datum: String::new(),
            },
            _ => MarkKind::Tolerance {
                form: Form::Perpendicularity,
                value: extra.value,
                datum: or("А"),
            },
        };
        spec.marks.push(Mark {
            view: View::Front,
            at: *at,
            what,
        });
    }
    if picks.is_empty() {
        ui.label(RichText::new(tr.tr("drawing-pick-hint")).small().weak());
    }
    let count = spec.dims.len() + spec.marks.len() + spec.details.len();
    if count > 0 {
        ui.horizontal(|ui| {
            ui.label(tr.tr_args("drawing-added", &[("n", &count.to_string())]));
            if ui.button(tr.tr("drawing-added-remove")).clicked()
                && spec.marks.pop().is_none()
                && spec.dims.pop().is_none()
            {
                spec.details.pop();
            }
        });
    }
}

impl ShapeItApp {
    /// The points of what is picked in the model: the ends of an edge, the
    /// middle of a face, a corner.
    fn picked_points(&self) -> Vec<[f64; 3]> {
        let wide = |p: [f32; 3]| p.map(f64::from);
        let mut out = Vec::new();
        for (body, part) in &self.workspace.parts {
            let Some(mesh) = self.workspace.built.meshes.get(body) else {
                continue;
            };
            match *part {
                Part::Face(k) => out.extend(crate::picking::face_point(mesh, k)),
                Part::Edge(k) => {
                    if let Some(line) = mesh.edges.get(k) {
                        out.extend(line.first().map(|p| wide(*p)));
                        out.extend(line.last().map(|p| wide(*p)));
                    }
                }
                Part::Vertex(k) => out.extend(mesh.corners().get(k).map(|p| wide(*p))),
                Part::Body => {}
            }
        }
        out
    }

    pub(crate) fn open_drawing(&mut self) {
        if self.workspace.built.bodies.is_empty() {
            self.notices.push(self.tr.tr("drawing-needs-bodies"));
            return;
        }
        let spec = self
            .workspace
            .document()
            .drawing
            .clone()
            .unwrap_or_default();
        self.drawing = Some(DrawingUi {
            spec,
            shown: None,
            page: 0,
            note: String::new(),
            extra: Extra::default(),
        });
    }

    /// Keeps the settings of the sheet with the document.
    fn keep_drawing(&mut self, spec: &Spec) {
        let kept = self.workspace.document().drawing.clone();
        let untouched = kept.is_none() && *spec == Spec::default();
        if kept.as_ref() != Some(spec) && !untouched && !self.workspace.read_only {
            let spec = spec.clone();
            self.workspace
                .change(&self.tr.tr("cmd-drawing"), |d| d.drawing = Some(spec));
        }
    }

    /// The parts of a sheet are called as the window calls them.
    pub(crate) fn sheet_names(&self) -> shapeit_document::drawing::Names<'_> {
        let document = self.workspace.document();
        shapeit_document::drawing::Names {
            part: Box::new(move |id| crate::objects_ui::name(&self.tr, document, id)),
            material: Box::new(move |id| {
                let material = document.material_of(id);
                if material.id == shapeit_materials::DEFAULT {
                    String::new()
                } else {
                    crate::show_ui::material_name(&self.tr, material)
                }
            }),
        }
    }

    /// Writes the sheet by the extension of `path`.
    pub(crate) fn export_drawing(&mut self, path: &Path) {
        let Some(spec) = self.drawing.as_ref().map(|d| d.spec.clone()) else {
            return;
        };
        let sheets: Vec<Sheet> = shapeit_document::drawing::pages(
            self.workspace.document(),
            &self.workspace.built.bodies,
            &spec,
            &self.sheet_names(),
        )
        .into_iter()
        .map(|(sheet, _)| sheet)
        .collect();
        let kind = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        // A PDF holds every sheet; DXF and SVG hold one each, so a set of
        // them is numbered files.
        let written = match kind.as_deref() {
            Some(kind @ ("dxf" | "svg")) => {
                let draw = if kind == "dxf" { dxf } else { svg };
                match sheets.as_slice() {
                    [only] => std::fs::write(path, draw(only)),
                    many => many.iter().enumerate().try_for_each(|(i, sheet)| {
                        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sheet");
                        let name = format!("{stem}-{:02}.{kind}", i + 1);
                        std::fs::write(path.with_file_name(name), draw(sheet))
                    }),
                }
            }
            _ => match sheets.as_slice() {
                [only] => std::fs::write(path, pdf(only)),
                many => std::fs::write(path, pdf_pages(many)),
            },
        };
        match written {
            Ok(()) => {
                self.keep_drawing(&spec);
                let file = path.display().to_string();
                self.notices
                    .push(self.tr.tr_args("show-saved", &[("file", &file)]));
            }
            Err(e) => self.notices.push(
                self.tr
                    .tr_args("make-failed-why", &[("why", &e.to_string())]),
            ),
        }
    }

    fn ask_drawing_path(&mut self, extension: &str) {
        let name = self.drawing.as_ref().map(|d| d.spec.title.name.clone());
        let name = name.filter(|n| !n.trim().is_empty());
        let file = format!(
            "{}.{extension}",
            name.unwrap_or_else(|| self.tr.tr("drawing-file-name"))
        );
        // The system dialog asks before writing over a file.
        let picked = rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(file)
            .save_file();
        if let Some(path) = picked {
            self.export_drawing(&path);
        }
    }

    pub(crate) fn drawing_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.drawing.take() else {
            return;
        };
        let revision = self.workspace.editor.revision();
        let fresh = window
            .shown
            .as_ref()
            .is_some_and(|(spec, r, _)| *spec == window.spec && *r == revision);
        // Projecting a large model takes seconds: while a title or a size is
        // being typed the sheet waits, or every letter would stall the field.
        if !fresh && (window.shown.is_none() || !ctx.text_edit_focused()) {
            let sheets = shapeit_document::drawing::pages(
                self.workspace.document(),
                &self.workspace.built.bodies,
                &window.spec,
                &self.sheet_names(),
            );
            window.shown = Some((window.spec.clone(), revision, sheets));
        }
        let Some((_, _, sheets)) = &window.shown else {
            return;
        };
        window.page = window.page.min(sheets.len().saturating_sub(1));
        let page = &mut window.page;
        let Some((sheet, scale)) = sheets.get(*page) else {
            return;
        };
        let findings: Vec<Finding> = check(&window.spec, *scale);
        let spec = &mut window.spec;
        let note = &mut window.note;
        let palette = self.palette(ctx);
        let picked = self.picked_face().map(|(_, at)| at);
        let picks = self.picked_points();
        let extra = &mut window.extra;
        let mut close = false;
        let mut export = None;
        let screen = ctx.content_rect();
        let size = screen.size() - vec2(48.0, 48.0);
        egui::Area::new(egui::Id::unique("drawing-window"))
            .fixed_pos(screen.min + vec2(24.0, 24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(size - vec2(28.0, 28.0));
                        ui.set_max_size(size - vec2(28.0, 28.0));
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(280.0, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(280.0);
                                    title(ui, self.tr.tr("tb-drawing"));
                                    ui.horizontal(|ui| {
                                        for kind in ["pdf", "dxf", "svg"] {
                                            let text = RichText::new(kind.to_uppercase())
                                                .color(palette.on_accent);
                                            let button =
                                                egui::Button::new(text).fill(palette.accent);
                                            if ui.add(button).clicked() {
                                                export = Some(kind);
                                            }
                                        }
                                        close = ui.button(self.tr.tr("show-done")).clicked();
                                    });
                                    ui.separator();
                                    egui::ScrollArea::vertical()
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                for f in Format::ALL {
                                                    ui.selectable_value(
                                                        &mut spec.format,
                                                        f,
                                                        f.name(),
                                                    );
                                                }
                                            });
                                            let mut auto = spec.scale.is_none();
                                            let text = format!(
                                                "{} ({})",
                                                self.tr.tr("drawing-scale-auto"),
                                                scale_name(*scale)
                                            );
                                            if ui.checkbox(&mut auto, text).changed() {
                                                spec.scale = (!auto).then_some(*scale);
                                            }
                                            if let Some(value) = &mut spec.scale {
                                                let name = ui.label(self.tr.tr("drawing-scale")).id;
                                                ui.add(
                                                    egui::DragValue::new(value)
                                                        .range(0.01..=100.0)
                                                        .speed(0.05),
                                                )
                                                .labelled_by(name);
                                            }
                                            ui.horizontal_wrapped(|ui| {
                                                for view in [
                                                    View::Front,
                                                    View::Top,
                                                    View::Left,
                                                    View::Isometric,
                                                ] {
                                                    let mut on = spec.views.contains(&view);
                                                    let text = self.tr.tr(view_key(view));
                                                    if ui.checkbox(&mut on, text).changed() {
                                                        spec.views.retain(|v| *v != view);
                                                        if on {
                                                            spec.views.push(view);
                                                        }
                                                    }
                                                }
                                            });
                                            ui.checkbox(
                                                &mut spec.hidden,
                                                self.tr.tr("drawing-hidden"),
                                            );
                                            ui.checkbox(
                                                &mut spec.section,
                                                self.tr.tr("drawing-section"),
                                            );
                                            ui.checkbox(
                                                &mut spec.dimensions,
                                                self.tr.tr("drawing-dimensions"),
                                            );
                                            ui.checkbox(
                                                &mut spec.parts_list,
                                                self.tr.tr("drawing-parts-list"),
                                            );
                                            ui.checkbox(
                                                &mut spec.per_part,
                                                self.tr.tr("drawing-per-part"),
                                            );
                                            if let Some(z) = spec.plan_at {
                                                let mut plan = true;
                                                let text = self.tr.tr_args(
                                                    "drawing-plan",
                                                    &[("z", &format!("{z:.0}"))],
                                                );
                                                if ui.checkbox(&mut plan, text).changed() {
                                                    spec.plan_at = None;
                                                }
                                            }
                                            let name = ui.label(self.tr.tr("drawing-explode")).id;
                                            ui.add(
                                                egui::DragValue::new(&mut spec.explode)
                                                    .range(0.0..=10.0)
                                                    .speed(0.05),
                                            )
                                            .labelled_by(name);
                                            if !findings.is_empty() {
                                                ui.separator();
                                                ui.label(
                                                    RichText::new(self.tr.tr("drawing-check"))
                                                        .strong(),
                                                );
                                                for f in &findings {
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.colored_label(
                                                            palette.warning,
                                                            f.standard,
                                                        );
                                                        ui.label(self.tr.tr(finding_key(f.code)));
                                                        if f.fixable
                                                            && ui
                                                                .small_button(
                                                                    self.tr.tr("drawing-fix"),
                                                                )
                                                                .clicked()
                                                        {
                                                            shapeit_drawing::check::fix(
                                                                spec, f.code,
                                                            );
                                                        }
                                                    });
                                                }
                                            }
                                            ui.separator();
                                            let t = &mut spec.title;
                                            field(ui, self.tr.tr("drawing-name"), &mut t.name);
                                            field(
                                                ui,
                                                self.tr.tr("drawing-designation"),
                                                &mut t.designation,
                                            );
                                            field(
                                                ui,
                                                self.tr.tr("drawing-material"),
                                                &mut t.material,
                                            );
                                            field(ui, self.tr.tr("drawing-author"), &mut t.author);
                                            field(
                                                ui,
                                                self.tr.tr("drawing-checker"),
                                                &mut t.checker,
                                            );
                                            field(
                                                ui,
                                                self.tr.tr("drawing-organisation"),
                                                &mut t.organisation,
                                            );
                                            field(ui, self.tr.tr("drawing-date"), &mut t.date);
                                            let name =
                                                ui.label(self.tr.tr("drawing-requirements")).id;
                                            let mut text = spec.requirements.join("\n");
                                            let edit = egui::TextEdit::multiline(&mut text)
                                                .id_salt("drawing-requirements")
                                                .desired_width(f32::INFINITY)
                                                .desired_rows(2)
                                                .char_limit(600);
                                            if ui.add(edit).labelled_by(name).changed() {
                                                spec.requirements = if text.is_empty() {
                                                    Vec::new()
                                                } else {
                                                    text.split('\n').map(str::to_owned).collect()
                                                };
                                            }
                                            ui.separator();
                                            annotations(ui, &self.tr, spec, extra, &picks);
                                            ui.separator();
                                            field(ui, self.tr.tr("drawing-note"), note);
                                            let ready = picked.is_some() && !note.trim().is_empty();
                                            let add =
                                                egui::Button::new(self.tr.tr("drawing-note-add"));
                                            if ui.add_enabled(ready, add).clicked()
                                                && let Some(at) = picked
                                            {
                                                spec.notes.push(Note {
                                                    at,
                                                    text: std::mem::take(note),
                                                });
                                            }
                                            if picked.is_none() {
                                                caption(
                                                    ui,
                                                    &palette,
                                                    self.tr.tr("drawing-note-hint"),
                                                );
                                            }
                                            let mut removed = None;
                                            for (i, n) in spec.notes.iter().enumerate() {
                                                ui.horizontal(|ui| {
                                                    ui.label(&n.text);
                                                    let name = self.tr.tr("toast-close");
                                                    if crate::icons::button(
                                                        ui,
                                                        crate::icons::Icon::Close,
                                                        &name,
                                                    )
                                                    .clicked()
                                                    {
                                                        removed = Some(i);
                                                    }
                                                });
                                            }
                                            if let Some(i) = removed {
                                                spec.notes.remove(i);
                                            }
                                        });
                                },
                            );
                            ui.vertical(|ui| {
                                if sheets.len() > 1 {
                                    turn_pages(ui, &self.tr, page, sheets.len());
                                }
                                let (area, _) = ui
                                    .allocate_exact_size(ui.available_size(), egui::Sense::hover());
                                paint(ui, area, sheet);
                            });
                        });
                    });
            });
        let spec = window.spec.clone();
        if !close {
            self.drawing = Some(window);
        }
        if let Some(kind) = export {
            self.ask_drawing_path(kind);
        }
        if close {
            self.keep_drawing(&spec);
        }
    }
}
