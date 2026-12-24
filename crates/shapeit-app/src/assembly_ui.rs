//! The assembly card (plan phase 13): mating two picked faces, the bill of
//! materials, the instruction and exploded view, gaps and pipe runs.

use std::sync::mpsc;

use std::path::Path;

use eframe::egui;
use egui::RichText;
use serde_json::json;
use shapeit_core::mate::MateKind;
use shapeit_document::assembly::{BomLine, bill, gaps_within};
use shapeit_document::commands::{Part, body_id, command};
use shapeit_document::model::StepId;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

use crate::show_ui::{caption, card, title};

/// Parts closer than this are listed by the gap check, mm.
const NEAR: f64 = 1.0;

/// Pairs of parts and the gap between them, at a state of the model.
type Gaps = (u64, Vec<(StepId, StepId, f64)>);

/// A clearance check under way: the state of the model it was asked at and
/// where its answer arrives.
type GapsJob = (u64, mpsc::Receiver<Vec<(StepId, StepId, f64)>>);

pub(crate) struct AssemblyUi {
    pub(crate) open: bool,
    pub(crate) kind: MateKind,
    pub(crate) value: f64,
    pub(crate) flip: bool,
    pub(crate) points: String,
    pub(crate) diameter: f64,
    pub(crate) wall: f64,
    pub(crate) bend: f64,
    /// The bill of the model at a revision.
    bom: Option<(u64, Vec<BomLine>)>,
    gaps: Option<Gaps>,
    /// Many touching parts take seconds, so the window does not wait.
    job: Option<GapsJob>,
}

impl Default for AssemblyUi {
    fn default() -> Self {
        AssemblyUi {
            open: false,
            kind: MateKind::Coincident,
            value: 0.0,
            flip: false,
            points: "0 0 0; 100 0 0; 100 60 0".to_owned(),
            diameter: 10.0,
            wall: 1.0,
            bend: 15.0,
            bom: None,
            gaps: None,
            job: None,
        }
    }
}

fn kind_key(kind: MateKind) -> &'static str {
    match kind {
        MateKind::Coincident => "assembly-kind-coincident",
        MateKind::Concentric => "assembly-kind-concentric",
        MateKind::Parallel => "assembly-kind-parallel",
        MateKind::Perpendicular => "assembly-kind-perpendicular",
        MateKind::Tangent => "assembly-kind-tangent",
        MateKind::Distance => "assembly-kind-distance",
        MateKind::Angle => "assembly-kind-angle",
    }
}

/// "0 0 0; 100 0 0" as points; `None` when it does not read.
pub(crate) fn read_points(text: &str) -> Option<Vec<[f64; 3]>> {
    text.split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let n: Vec<f64> = p
                .split_whitespace()
                .map(|v| v.replace(',', ".").parse().ok())
                .collect::<Option<_>>()?;
            <[f64; 3]>::try_from(n).ok()
        })
        .collect()
}

enum Ask {
    Mate,
    Route,
    Table(&'static str),
    Instruction,
    Exploded,
    Gaps,
    Insert,
    Screw(bool),
}

impl ShapeItApp {
    /// The picked faces, as body and a point on the face.
    pub(crate) fn picked_faces(&self) -> Vec<(StepId, [f64; 3])> {
        self.workspace
            .parts
            .iter()
            .filter_map(|(body, part)| {
                let Part::Face(face) = part else { return None };
                let mesh = self.workspace.built.meshes.get(body)?;
                let (start, end) = *mesh.faces.get(*face)?;
                let triangle = (start + end) as usize / 2;
                let corners = [0, 1, 2].map(|k| {
                    let i = *mesh.indices.get(triangle * 3 + k).unwrap_or(&0) as usize;
                    mesh.positions.get(i).copied().unwrap_or_default()
                });
                let centre = [0, 1, 2]
                    .map(|i| f64::from(corners[0][i] + corners[1][i] + corners[2][i]) / 3.0);
                Some((*body, centre))
            })
            .collect()
    }

    /// Runs a document command as one change; a step that would fail is
    /// not written, and why is the error.
    pub(crate) fn checked_step(
        &mut self,
        name: &str,
        args: &serde_json::Value,
        label: &str,
    ) -> Result<(), String> {
        if self.refuse_read_only() {
            return Ok(());
        }
        let made = command(self.workspace.document(), name, args).map_err(|e| e.message)?;
        // Tried on a copy first: a mate that cannot hold leaves no step.
        let mut trial = self.workspace.document().clone();
        let id = put(&mut trial, made.replaces, made.operation.clone());
        let mut model = shapeit_document::regen::Model::new();
        model.rebuild_all(&trial);
        let error = model
            .states()
            .iter()
            .find(|s| s.step == id)
            .and_then(|s| s.error.as_ref().map(|e| e.detail.clone()));
        if let Some(why) = error {
            return Err(why);
        }
        self.workspace.change(label, |d| {
            put(d, made.replaces, made.operation);
        });
        Ok(())
    }

    fn assembly_step(&mut self, name: &str, args: serde_json::Value) {
        let label = self.tr.tr("assembly-title");
        if let Err(why) = self.checked_step(name, &args, &label) {
            let text = self.tr.tr_args("assembly-mate-failed", &[("why", &why)]);
            self.notices.push(text);
        }
    }

    fn mate_picked(&mut self) {
        let faces = self.picked_faces();
        let [(moving, at), (to, to_at)] = faces.as_slice() else {
            return;
        };
        let a = &self.assembly;
        let args = json!({
            "bodies": [body_id(*moving)],
            "mates": [{
                "kind": a.kind.name(), "at": at, "to": body_id(*to), "to_at": to_at,
                "value": a.value, "flip": a.flip,
            }],
        });
        self.assembly_step("assembly.mate", args);
        self.workspace.parts.clear();
    }

    fn lay_route(&mut self) {
        let a = &self.assembly;
        let Some(points) = read_points(&a.points) else {
            self.notices.push(self.tr.tr("assembly-route-bad"));
            return;
        };
        let args = json!({
            "points": points, "diameter": a.diameter, "wall": a.wall, "bend": a.bend,
        });
        self.assembly_step("assembly.route", args);
    }

    /// The bill with bodies and materials named as the interface names them.
    fn named_bill(&self) -> Vec<BomLine> {
        let document = self.workspace.document();
        let mut lines = bill(document, &self.workspace.built.bodies);
        for line in &mut lines {
            let first = line.bodies[0];
            if line.name == body_id(first) {
                line.name = crate::objects_ui::name(&self.tr, document, first);
            }
            line.material = crate::show_ui::material_name(&self.tr, document.material_of(first));
        }
        lines
    }

    fn bom_grid(&self, lines: &[BomLine]) -> shapeit_table::Grid {
        let mut grid = vec![
            ["#", "name", "count", "material", "mass_g"]
                .map(str::to_owned)
                .to_vec(),
        ];
        grid.extend(lines.iter().map(|l| {
            vec![
                l.position.to_string(),
                l.name.clone(),
                l.count.to_string(),
                l.material.clone(),
                format!("{:.1}", l.mass_g),
            ]
        }));
        grid
    }

    /// Writes the bill as `csv` or `xlsx`, or the instruction as `pdf`.
    pub(crate) fn export_assembly(&mut self, path: &Path) {
        let document = self.workspace.document();
        let bodies = &self.workspace.built.bodies;
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let bytes = match extension {
            "pdf" => {
                let spec = document.drawing.clone().unwrap_or_default();
                let pages = shapeit_document::drawing::instruction_named(
                    document,
                    bodies,
                    &spec,
                    &self.sheet_names(),
                );
                Ok(shapeit_drawing::pdf_pages(&pages))
            }
            "xlsx" => shapeit_table::write_xlsx(&self.bom_grid(&self.named_bill()))
                .map_err(|e| e.to_string()),
            _ => {
                let grid = self.bom_grid(&self.named_bill());
                let comma = self.tr.language() == shapeit_i18n::Language::Russian;
                Ok(shapeit_table::write_csv(&grid, comma).into_bytes())
            }
        };
        let file = path.display().to_string();
        let message = match bytes.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string())) {
            Ok(()) => self.tr.tr_args("assembly-written", &[("file", &file)]),
            Err(why) => self.tr.tr_args("make-failed-why", &[("why", &why)]),
        };
        self.notices.push(message);
    }

    fn ask_assembly_path(&mut self, extension: &str) {
        // The system dialog asks before writing over a file.
        let picked = rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(format!("assembly.{extension}"))
            .save_file();
        if let Some(path) = picked {
            self.export_assembly(&path);
        }
    }

    pub(crate) fn assembly_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.assembly.open {
            return;
        }
        if let Some((asked, receive)) = &self.assembly.job {
            match receive.try_recv() {
                Ok(found) => {
                    self.assembly.gaps = Some((*asked, found));
                    self.assembly.job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.assembly.job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let palette = self.palette(ctx);
        // The model is rebuilt after the document changes, so the key is
        // what was built, not the document's revision.
        let revision = self.workspace.built.mass.iter().fold(
            self.workspace.editor.revision(),
            |key, (id, m)| {
                key.wrapping_mul(31)
                    .wrapping_add(id.0)
                    .wrapping_add(m.volume.to_bits())
            },
        );
        if self
            .assembly
            .bom
            .as_ref()
            .is_none_or(|(r, _)| *r != revision)
        {
            let lines = self.named_bill();
            self.assembly.bom = Some((revision, lines));
        }
        let ask = self.assembly_contents(ctx, viewport, &palette, revision);
        match ask {
            Some(Ask::Mate) => self.mate_picked(),
            Some(Ask::Route) => self.lay_route(),
            Some(Ask::Table(extension)) => self.ask_assembly_path(extension),
            Some(Ask::Instruction) => self.ask_assembly_path("pdf"),
            Some(Ask::Exploded) => {
                let mut spec = self
                    .workspace
                    .document()
                    .drawing
                    .clone()
                    .unwrap_or_default();
                spec.parts_list = true;
                spec.explode = 1.0;
                spec.views = vec![shapeit_drawing::View::Isometric];
                let label = self.tr.tr("assembly-exploded");
                self.workspace.change(&label, |d| d.drawing = Some(spec));
                self.open_drawing();
            }
            Some(Ask::Gaps) => {
                let list: Vec<_> = self
                    .workspace
                    .built
                    .bodies
                    .iter()
                    .map(|(id, body)| (*id, body.clone()))
                    .collect();
                let (send, receive) = mpsc::channel();
                let waker = ctx.clone();
                std::thread::spawn(move || {
                    let shapes: Vec<_> = list.iter().map(|(_, body)| body).collect();
                    let found = gaps_within(&shapes, NEAR)
                        .into_iter()
                        .filter(|&(_, _, apart)| apart < NEAR)
                        .map(|(i, j, apart)| (list[i].0, list[j].0, apart))
                        .collect();
                    // The window may be gone by now.
                    let _ = send.send(found);
                    waker.request_repaint();
                });
                self.assembly.gaps = None;
                self.assembly.job = Some((revision, receive));
            }
            Some(Ask::Insert) => self.ask_part_file(),
            Some(Ask::Screw(socket)) => self.screw_in(socket),
            None => {}
        }
    }

    /// Asks for another document to take parts from.
    fn ask_part_file(&mut self) {
        let dialog = rfd::FileDialog::new().add_filter("ShapeIt", &["shapeit"]);
        if let Some(path) = dialog.pick_file() {
            self.insert_parts(&path);
        }
    }

    /// A screw into the round hole whose wall is picked, with its mates.
    pub(crate) fn screw_in(&mut self, socket: bool) {
        let Some(&(body, at)) = self.picked_faces().first() else {
            return;
        };
        if self.refuse_read_only() {
            return;
        }
        let made = shapeit_document::assembly::fastener(
            &self.workspace.built.bodies,
            body,
            at,
            socket,
            None,
        );
        match made {
            Ok(screw) => {
                let label = self.tr.tr("assembly-screw");
                self.workspace.change(&label, |d| {
                    let id = d.push(screw.part.clone());
                    d.push(screw.mate(id));
                });
                let text = self.tr.tr_args(
                    "assembly-screw-done",
                    &[("size", screw.size), ("length", &screw.length.to_string())],
                );
                self.notices.push(text);
            }
            Err(e) => {
                let text = self
                    .tr
                    .tr_args("assembly-mate-failed", &[("why", &e.message)]);
                self.notices.push(text);
            }
        }
    }

    fn assembly_contents(
        &mut self,
        ctx: &egui::Context,
        viewport: egui::Rect,
        palette: &Palette,
        revision: u64,
    ) -> Option<Ask> {
        let faces = self.picked_faces();
        let two = matches!(faces.as_slice(), [a, b] if a.0 != b.0);
        let tr = &self.tr;
        let a = &mut self.assembly;
        let mut ask = None;
        // The names the list of objects shows.
        let name = |id: StepId, document: &shapeit_document::Document| {
            crate::objects_ui::name(tr, document, id)
        };
        let document = self.workspace.document();
        card(ctx, "assembly", viewport, 320.0, palette, |ui| {
            ui.horizontal(|ui| {
                title(ui, tr.tr("assembly-title"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr.tr("show-done")).clicked() {
                        a.open = false;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .max_height(viewport.height() - 90.0)
                .show(ui, |ui| {
                    let heading = ui.label(RichText::new(tr.tr("assembly-mate")).strong()).id;
                    if two {
                        egui::ComboBox::from_id_salt("mate-kind")
                            .selected_text(tr.tr(kind_key(a.kind)))
                            .show_ui(ui, |ui| {
                                for kind in MateKind::ALL {
                                    ui.selectable_value(&mut a.kind, kind, tr.tr(kind_key(kind)));
                                }
                            })
                            .response
                            .labelled_by(heading);
                        if matches!(a.kind, MateKind::Distance | MateKind::Angle) {
                            let label = ui.label(tr.tr("assembly-value")).id;
                            ui.add(egui::DragValue::new(&mut a.value).speed(0.5))
                                .labelled_by(label);
                        }
                        if matches!(a.kind, MateKind::Coincident | MateKind::Distance) {
                            ui.checkbox(&mut a.flip, tr.tr("assembly-flip"));
                        }
                        let text =
                            RichText::new(tr.tr("assembly-mate-do")).color(palette.on_accent);
                        if ui
                            .add(egui::Button::new(text).fill(palette.accent))
                            .clicked()
                        {
                            ask = Some(Ask::Mate);
                        }
                    } else {
                        caption(ui, palette, tr.tr("assembly-mate-hint"));
                    }
                    ui.separator();
                    if ui.button(tr.tr("assembly-insert")).clicked() {
                        ask = Some(Ask::Insert);
                    }
                    if faces.len() == 1 {
                        ui.horizontal(|ui| {
                            ui.label(tr.tr("assembly-screw"));
                            if ui.button(tr.tr("assembly-screw-socket")).clicked() {
                                ask = Some(Ask::Screw(true));
                            }
                            if ui.button(tr.tr("assembly-screw-hex")).clicked() {
                                ask = Some(Ask::Screw(false));
                            }
                        });
                    } else {
                        caption(ui, palette, tr.tr("assembly-screw-hint"));
                    }
                    ui.separator();
                    ui.label(RichText::new(tr.tr("assembly-bill")).strong());
                    let lines = a
                        .bom
                        .as_ref()
                        .map(|(_, l)| l.as_slice())
                        .unwrap_or_default();
                    if lines.is_empty() {
                        caption(ui, palette, tr.tr("assembly-empty"));
                    }
                    for line in lines {
                        ui.label(tr.tr_args(
                            "assembly-bill-line",
                            &[
                                ("position", &line.position.to_string()),
                                ("name", &line.name),
                                ("count", &line.count.to_string()),
                                ("mass", &format!("{:.1}", line.mass_g)),
                            ],
                        ));
                    }
                    let any = !lines.is_empty();
                    ui.add_enabled_ui(any, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(tr.tr("assembly-csv")).clicked() {
                                ask = Some(Ask::Table("csv"));
                            }
                            if ui.button(tr.tr("assembly-xlsx")).clicked() {
                                ask = Some(Ask::Table("xlsx"));
                            }
                        });
                        if ui.button(tr.tr("assembly-instruction")).clicked() {
                            ask = Some(Ask::Instruction);
                        }
                        if ui.button(tr.tr("assembly-exploded")).clicked() {
                            ask = Some(Ask::Exploded);
                        }
                        if ui.button(tr.tr("assembly-gaps")).clicked() {
                            ask = Some(Ask::Gaps);
                        }
                    });
                    if a.job.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            caption(ui, palette, tr.tr("assembly-gaps-working"));
                        });
                    }
                    if let Some((r, found)) = &a.gaps
                        && *r == revision
                    {
                        if found.is_empty() {
                            caption(ui, palette, tr.tr("assembly-gaps-none"));
                        }
                        // An engine has dozens of pairs that touch.
                        egui::ScrollArea::vertical()
                            .id_salt("assembly-gaps")
                            .max_height(180.0)
                            .show(ui, |ui| {
                                for (one, two, apart) in found {
                                    ui.label(tr.tr_args(
                                        "assembly-gap-line",
                                        &[
                                            ("a", &name(*one, document)),
                                            ("b", &name(*two, document)),
                                            ("gap", &format!("{apart:.2}")),
                                        ],
                                    ));
                                }
                            });
                    }
                    ui.separator();
                    ui.collapsing(tr.tr("assembly-route"), |ui| {
                        let label = ui.label(tr.tr("assembly-route-points")).id;
                        ui.text_edit_multiline(&mut a.points).labelled_by(label);
                        for (key, value) in [
                            (tr.tr("assembly-route-diameter"), &mut a.diameter),
                            (tr.tr("assembly-route-wall"), &mut a.wall),
                            (tr.tr("assembly-route-bend"), &mut a.bend),
                        ] {
                            ui.horizontal(|ui| {
                                let label = ui.label(key).id;
                                ui.add(egui::DragValue::new(value).range(0.0..=1000.0))
                                    .labelled_by(label);
                            });
                        }
                        if let Some(points) = read_points(&a.points)
                            && let Ok(run) = shapeit_core::route::run(&points, a.bend)
                        {
                            caption(
                                ui,
                                palette,
                                tr.tr_args(
                                    "assembly-route-table",
                                    &[
                                        ("length", &format!("{:.1}", run.length)),
                                        ("bends", &run.bends.len().to_string()),
                                    ],
                                ),
                            );
                        }
                        if ui.button(tr.tr("assembly-route-do")).clicked() {
                            ask = Some(Ask::Route);
                        }
                    });
                });
        });
        ask
    }
}

/// Adds the step, or puts it in the place of the one it replaces.
fn put(
    document: &mut shapeit_document::model::Document,
    replaces: Option<StepId>,
    operation: shapeit_document::model::Operation,
) -> StepId {
    let old = replaces.and_then(|id| document.steps.iter_mut().find(|s| s.id == id));
    match old {
        Some(step) => {
            step.operation = operation;
            step.id
        }
        None => document.push(operation),
    }
}
