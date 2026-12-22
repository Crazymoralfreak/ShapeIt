//! The machining card (plan phase 15): what to cut and with what, the
//! toolpaths seen from above, G-code and the route card.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;
use egui::{RichText, pos2, vec2};
use shapeit_cam::{Job, ManualStep, MoveKind, Operation, Origin, Post, Tool, ToolKind, Warning};
use shapeit_document::cam::{Machined, machine, route, route_grid, route_sheets};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::show_ui::{caption, card, title};

/// What the card lets a person choose; a job is made of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub(crate) face: bool,
    pub(crate) pocket: bool,
    pub(crate) drill: bool,
    pub(crate) contour: bool,
    pub(crate) engrave: bool,
    pub(crate) tabs: u32,
    pub(crate) depth: f64,
    /// Diameters of the facing and contour mill, the pocket mill and the
    /// drill.
    pub(crate) mill: f64,
    pub(crate) small: f64,
    pub(crate) bit: f64,
}

const MILL: u32 = 1;
const SMALL: u32 = 2;
const DRILL: u32 = 3;
const ENGRAVER: u32 = 4;

impl Choice {
    fn of(job: &Job) -> Choice {
        let has = |test: fn(&Operation) -> bool| job.operations.iter().any(test);
        let diameter = |n: u32, or: f64| job.tool(n).map_or(or, |t| t.diameter);
        Choice {
            face: has(|o| matches!(o, Operation::Face { .. })),
            pocket: has(|o| matches!(o, Operation::Pocket { .. })),
            drill: has(|o| matches!(o, Operation::Drill { .. })),
            contour: has(|o| matches!(o, Operation::Contour { .. })),
            engrave: has(|o| matches!(o, Operation::Engrave { .. })),
            tabs: job
                .operations
                .iter()
                .find_map(|o| match o {
                    Operation::Contour { tabs, .. } => Some(*tabs),
                    _ => None,
                })
                .unwrap_or(4),
            depth: job
                .operations
                .iter()
                .find_map(|o| match o {
                    Operation::Engrave { depth, .. } => Some(*depth),
                    _ => None,
                })
                .unwrap_or(0.3),
            mill: diameter(MILL, 6.0),
            small: diameter(SMALL, 3.0),
            bit: diameter(DRILL, 5.0),
        }
    }

    /// `job` with the operations and tools chosen here; what the card does
    /// not show stays as it was.
    fn applied(&self, job: &Job) -> Job {
        let mut out = job.clone();
        for (number, kind, diameter) in [
            (MILL, ToolKind::EndMill, self.mill),
            (SMALL, ToolKind::EndMill, self.small),
            (DRILL, ToolKind::Drill, self.bit),
            (ENGRAVER, ToolKind::Engraver, 0.4),
        ] {
            let old = out.tools.iter().position(|t| t.number == number);
            match old {
                Some(i) if (out.tools[i].diameter - diameter).abs() < 1e-9 => {}
                Some(i) => out.tools[i] = Tool::new(number, kind, diameter),
                None => out.tools.push(Tool::new(number, kind, diameter)),
            }
        }
        // Holes and pockets while the block is still whole and held; the
        // outline last.
        out.operations = [
            (self.face, Operation::Face { tool: MILL }),
            (
                self.engrave,
                Operation::Engrave {
                    tool: ENGRAVER,
                    lines: Vec::new(),
                    depth: self.depth,
                },
            ),
            (self.drill, Operation::Drill { tool: DRILL }),
            (self.pocket, Operation::Pocket { tool: SMALL }),
            (
                self.contour,
                Operation::Contour {
                    tool: MILL,
                    tabs: self.tabs,
                },
            ),
        ]
        .into_iter()
        .filter_map(|(on, o)| on.then_some(o))
        .collect();
        out
    }
}

/// What was computed, and for which job and state of the model.
struct Done {
    job: Job,
    revision: u64,
    result: Result<Machined, String>,
}

#[derive(Default)]
pub(crate) struct MachiningUi {
    pub(crate) open: bool,
    /// The job being edited; taken from the document when the card opens.
    job: Option<Job>,
    done: Option<Done>,
    running: Option<Receiver<Done>>,
}

#[cfg(test)]
impl MachiningUi {
    pub(crate) fn busy(&self) -> bool {
        self.running.is_some()
    }

    pub(crate) fn machined(&self) -> Option<&Machined> {
        self.done.as_ref().and_then(|d| d.result.as_ref().ok())
    }
}

enum Ask {
    Compute,
    Gcode,
    Card(&'static str),
}

fn warning_text(tr: &shapeit_i18n::Localizer, warning: &Warning) -> String {
    let number = |i: usize| (i + 1).to_string();
    match warning {
        Warning::Narrow { operation } => {
            tr.tr_args("machining-narrow", &[("n", &number(*operation))])
        }
        Warning::Empty { operation } => {
            tr.tr_args("machining-nothing", &[("n", &number(*operation))])
        }
        Warning::TooDeep { operation } => {
            tr.tr_args("machining-deep", &[("n", &number(*operation))])
        }
        Warning::Undercut => tr.tr("machining-undercut"),
    }
}

/// The toolpaths seen from above, over the outline of the stock.
fn preview(ui: &mut egui::Ui, palette: &Palette, job: &Job, machined: &Machined) {
    let stock = job.stock(&machined.part);
    let (w, h) = (stock.max[0] - stock.min[0], stock.max[1] - stock.min[1]);
    let width = ui.available_width();
    let scale = (f64::from(width - 8.0) / w).min(200.0 / h);
    let size = vec2(width, (h * scale) as f32 + 8.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, palette.surface_sunken);
    let left = rect.center().x - (w * scale) as f32 / 2.0;
    let at = |p: [f64; 3]| {
        pos2(
            left + ((p[0] - stock.min[0]) * scale) as f32,
            rect.bottom() - 4.0 - ((p[1] - stock.min[1]) * scale) as f32,
        )
    };
    painter.rect_stroke(
        egui::Rect::from_two_pos(at(stock.min), at(stock.max)),
        0.0,
        egui::Stroke::new(1.0, palette.border),
        egui::StrokeKind::Inside,
    );
    let colours = [
        palette.accent,
        palette.success,
        palette.warning,
        palette.diff_changed,
        palette.text,
    ];
    for path in &machined.paths {
        let colour = colours[path.operation % colours.len()];
        for pair in path.moves.windows(2) {
            if pair[1].kind == MoveKind::Cut {
                painter.line_segment(
                    [at(pair[0].to), at(pair[1].to)],
                    egui::Stroke::new(1.0, colour),
                );
            } else if pair[1].kind == MoveKind::Plunge {
                painter.circle_filled(at(pair[1].to), 2.0, colour);
            }
        }
    }
}

impl ShapeItApp {
    /// Starts computing the toolpaths of the chosen job.
    pub(crate) fn compute_machining(&mut self, ctx: &egui::Context) {
        let Some(job) = self.machining.job.clone() else {
            return;
        };
        if self.workspace.built.bodies.is_empty() {
            self.notices.push(self.tr.tr("machining-needs-bodies"));
            return;
        }
        // The job is part of the document.
        let kept = self.workspace.document().machining.as_ref();
        if kept != Some(&job) && !self.workspace.read_only {
            let job = job.clone();
            let label = self.tr.tr("machining-title");
            self.workspace.change(&label, |d| d.machining = Some(job));
        }
        let document = self.workspace.document().clone();
        let bodies = self.workspace.built.bodies.clone();
        let revision = self.workspace.editor.revision();
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = machine(&document, &bodies, &job);
            // Nobody waits any more when the window has closed.
            let _ = send.send(Done {
                job,
                revision,
                result,
            });
            ctx.request_repaint();
        });
        self.machining.running = Some(receive);
    }

    pub(crate) fn save_gcode(&mut self, path: &Path) {
        let Some(done) = &self.machining.done else {
            return;
        };
        let Ok(machined) = &done.result else { return };
        let written = std::fs::write(path, machined.gcode(&done.job));
        self.report_written(path, written.map_err(|e| e.to_string()));
    }

    pub(crate) fn save_route_card(&mut self, path: &Path) {
        let Some(done) = &self.machining.done else {
            return;
        };
        let Ok(machined) = &done.result else { return };
        let grid = || route_grid(&route(&done.job, machined));
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let bytes = match extension {
            "xlsx" => shapeit_table::write_xlsx(&grid()).map_err(|e| e.to_string()),
            "csv" => Ok(shapeit_table::write_csv(&grid(), true).into_bytes()),
            _ => Ok(shapeit_drawing::pdf_pages(&route_sheets(
                self.workspace.document(),
                &self.workspace.built.bodies,
                machined,
                &done.job,
            ))),
        };
        let written = bytes.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string()));
        self.report_written(path, written);
    }

    fn report_written(&mut self, path: &Path, written: Result<(), String>) {
        let message = match written {
            Ok(()) => self
                .tr
                .tr_args("assembly-written", &[("file", &path.display().to_string())]),
            Err(why) => self.tr.tr_args("make-failed-why", &[("why", &why)]),
        };
        self.notices.push(message);
    }

    pub(crate) fn machining_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if let Some(receive) = &self.machining.running
            && let Ok(done) = receive.try_recv()
        {
            self.machining.done = Some(done);
            self.machining.running = None;
        }
        if !self.machining.open {
            self.machining.job = None;
            return;
        }
        if self.machining.job.is_none() {
            let job = self.workspace.document().machining.clone();
            self.machining.job = Some(job.unwrap_or_default());
        }
        let palette = self.palette(ctx);
        let ask = self.machining_contents(ctx, viewport, &palette);
        let extension = match ask {
            Some(Ask::Compute) => return self.compute_machining(ctx),
            Some(Ask::Gcode) => "nc",
            Some(Ask::Card(extension)) => extension,
            None => return,
        };
        let picked = rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(format!("part.{extension}"))
            .save_file();
        if let Some(path) = picked {
            if extension == "nc" {
                self.save_gcode(&path);
            } else {
                self.save_route_card(&path);
            }
        }
    }

    fn machining_contents(
        &mut self,
        ctx: &egui::Context,
        viewport: egui::Rect,
        palette: &Palette,
    ) -> Option<Ask> {
        let revision = self.workspace.editor.revision();
        let tr = &self.tr;
        let m = &mut self.machining;
        let Some(job) = &mut m.job else { return None };
        let mut choice = Choice::of(job);
        let before = choice.clone();
        let mut ask = None;
        card(ctx, "machining", viewport, 320.0, palette, |ui| {
            ui.horizontal(|ui| {
                title(ui, tr.tr("machining-title"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr.tr("show-done")).clicked() {
                        m.open = false;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .max_height(viewport.height() - 90.0)
                .show(ui, |ui| {
                    let number = |ui: &mut egui::Ui, name: String, value: &mut f64, to: f64| {
                        ui.horizontal(|ui| {
                            let label = ui.label(name).id;
                            ui.add(egui::DragValue::new(value).range(0.0..=to).speed(0.1))
                                .labelled_by(label);
                        });
                    };
                    ui.label(RichText::new(tr.tr("machining-stock")).strong());
                    number(ui, tr.tr("machining-margin"), &mut job.margin, 200.0);
                    number(ui, tr.tr("machining-top"), &mut job.top, 100.0);

                    ui.separator();
                    ui.label(RichText::new(tr.tr("machining-cuts")).strong());
                    ui.checkbox(&mut choice.face, tr.tr("machining-face"));
                    ui.checkbox(&mut choice.pocket, tr.tr("machining-pocket"));
                    ui.checkbox(&mut choice.drill, tr.tr("machining-drill"));
                    ui.checkbox(&mut choice.contour, tr.tr("machining-contour"));
                    ui.checkbox(&mut choice.engrave, tr.tr("machining-engrave"));
                    if choice.face || choice.contour {
                        number(ui, tr.tr("machining-mill"), &mut choice.mill, 50.0);
                    }
                    if choice.pocket {
                        number(ui, tr.tr("machining-small"), &mut choice.small, 50.0);
                    }
                    if choice.drill {
                        number(ui, tr.tr("machining-bit"), &mut choice.bit, 30.0);
                    }
                    if choice.contour {
                        ui.horizontal(|ui| {
                            let label = ui.label(tr.tr("machining-tabs")).id;
                            ui.add(egui::DragValue::new(&mut choice.tabs).range(0..=20))
                                .labelled_by(label);
                        });
                    }
                    if choice.engrave {
                        number(ui, tr.tr("machining-depth"), &mut choice.depth, 20.0);
                    }

                    ui.separator();
                    let label = ui.label(RichText::new(tr.tr("machining-post")).strong()).id;
                    egui::ComboBox::from_id_salt("machining-post")
                        .selected_text(job.post.name())
                        .show_ui(ui, |ui| {
                            for post in Post::BUILT_IN {
                                let name = post.name();
                                ui.selectable_value(&mut job.post, post, name);
                            }
                        })
                        .response
                        .labelled_by(label);
                    ui.horizontal(|ui| {
                        ui.label(tr.tr("machining-zero"));
                        ui.selectable_value(
                            &mut job.origin,
                            Origin::Corner,
                            tr.tr("machining-zero-corner"),
                        );
                        ui.selectable_value(
                            &mut job.origin,
                            Origin::Centre,
                            tr.tr("machining-zero-centre"),
                        );
                    });

                    ui.collapsing(tr.tr("machining-manual"), |ui| {
                        let mut remove = None;
                        for (i, step) in job.manual.iter_mut().enumerate() {
                            let label = ui.label(tr.tr("machining-step-name")).id;
                            ui.text_edit_singleline(&mut step.name).labelled_by(label);
                            let label = ui.label(tr.tr("machining-step-content")).id;
                            ui.text_edit_multiline(&mut step.content).labelled_by(label);
                            number(ui, tr.tr("machining-step-minutes"), &mut step.minutes, 1e5);
                            if ui.button(tr.tr("machining-step-remove")).clicked() {
                                remove = Some(i);
                            }
                            ui.separator();
                        }
                        if let Some(i) = remove {
                            job.manual.remove(i);
                        }
                        if ui.button(tr.tr("machining-step-add")).clicked() {
                            job.manual.push(ManualStep {
                                name: tr.tr("machining-step-default"),
                                ..ManualStep::default()
                            });
                        }
                    });

                    ui.separator();
                    if m.running.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr.tr("machining-running"));
                        });
                        return;
                    }
                    let text = RichText::new(tr.tr("machining-compute")).color(palette.on_accent);
                    if ui
                        .add(egui::Button::new(text).fill(palette.accent))
                        .clicked()
                    {
                        ask = Some(Ask::Compute);
                    }
                    let Some(done) = &m.done else { return };
                    if done.revision != revision || done.job != *job {
                        caption(ui, palette, tr.tr("machining-stale"));
                        return;
                    }
                    let machined = match &done.result {
                        Ok(machined) => machined,
                        Err(why) => {
                            ui.colored_label(palette.danger, why);
                            return;
                        }
                    };
                    let s = &machined.simulation;
                    preview(ui, palette, job, machined);
                    ui.label(tr.tr_args(
                        "machining-result",
                        &[
                            ("minutes", &format!("{:.0}", s.minutes.ceil())),
                            ("removed", &format!("{:.1}", s.removed / 1000.0)),
                        ],
                    ));
                    for warning in &machined.warnings {
                        ui.colored_label(palette.warning, warning_text(tr, warning));
                    }
                    if s.gouged > 1.0 || s.collisions > 0 {
                        ui.colored_label(palette.danger, tr.tr("machining-gouge"));
                    }
                    caption(ui, palette, tr.tr("machining-check"));
                    ui.add_enabled_ui(!machined.paths.is_empty(), |ui| {
                        if ui.button(tr.tr("machining-gcode")).clicked() {
                            ask = Some(Ask::Gcode);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr.tr("machining-card-pdf")).clicked() {
                            ask = Some(Ask::Card("pdf"));
                        }
                        if ui.button(tr.tr("machining-card-xlsx")).clicked() {
                            ask = Some(Ask::Card("xlsx"));
                        }
                    });
                });
        });
        if choice != before {
            *job = choice.applied(job);
        }
        ask
    }
}
