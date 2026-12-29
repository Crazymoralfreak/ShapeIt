//! The document in the window: commands on bodies and files, the list of
//! bodies, the properties of the selected one, the status line, and the
//! question about unsaved changes.

use std::path::PathBuf;

use eframe::egui;
use shapeit_commands::CommandId;
use shapeit_core::{Boolean, Primitive};
use shapeit_document::commands::Part;
use shapeit_document::proposal::Author;
use shapeit_document::{Document, FileError, Operation, StepId};
use shapeit_render::glam::{DMat4, DVec3};

use crate::ShapeItApp;
use crate::timeline::TimelineAction;

/// What waits for the answer about unsaved changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    New,
    Open(PathBuf),
    /// An example, by its place in the list.
    Example(usize),
    /// A template, by its number.
    Template(usize),
    Quit,
}

/// The file type in open and save dialogs.
pub(crate) const EXTENSION: &str = "shapeit";

/// Default sizes of new primitives, in millimetres.
fn default_primitive(id: CommandId) -> Option<Primitive> {
    Some(match id {
        CommandId::AddBox => Primitive::Box {
            size: [20.0, 20.0, 20.0],
        },
        CommandId::AddCylinder => Primitive::Cylinder {
            radius: 10.0,
            height: 20.0,
        },
        CommandId::AddSphere => Primitive::Sphere { radius: 10.0 },
        CommandId::AddCone => Primitive::Cone {
            radius: 10.0,
            height: 20.0,
        },
        CommandId::AddTorus => Primitive::Torus {
            major: 15.0,
            minor: 4.0,
        },
        _ => return None,
    })
}

/// Is `p` on the round wall given: as far from its axis as the wall is, up to
/// the flats it is drawn with, and between its ends.
fn on_wall(p: [f64; 3], base: [f64; 3], axis: [f64; 3], radius: f64, height: f64) -> bool {
    let from = DVec3::from(p) - DVec3::from(base);
    let axis = DVec3::from(axis).normalize_or_zero();
    let along = from.dot(axis);
    let out = (from - axis * along).length();
    (out - radius).abs() < radius * 0.15 && along > -0.01 && along < height + 0.01
}

fn label_key(primitive: &Primitive) -> &'static str {
    match primitive {
        Primitive::Box { .. } => "cmd-add-box",
        Primitive::Cylinder { .. } => "cmd-add-cylinder",
        Primitive::Sphere { .. } => "cmd-add-sphere",
        Primitive::Cone { .. } => "cmd-add-cone",
        Primitive::Torus { .. } => "cmd-add-torus",
    }
}

/// The height of the line under the view: that of a button.
const STATUS_HEIGHT: f32 = 28.0;

/// Which noted threads are in view, and for which view and shapes that was
/// found.
#[derive(Default)]
pub(crate) struct ThreadSeen {
    view: Option<shapeit_render::glam::DMat4>,
    last: Option<shapeit_render::glam::DMat4>,
    shapes: Vec<(usize, usize)>,
    seen: Vec<bool>,
}

impl ShapeItApp {
    /// Runs a command of the document. Returns `false` for other commands.
    pub(crate) fn run_document_command(&mut self, ctx: &egui::Context, id: CommandId) -> bool {
        match id {
            CommandId::New => self.ask_or(Pending::New, ctx),
            CommandId::Open => {
                if self.headless {
                    self.path_dialog = Some(crate::path_dialog::PathDialog::new(
                        crate::path_dialog::Purpose::Open,
                        self.workspace.path.as_deref(),
                        "",
                    ));
                } else if let Some(path) = rfd::FileDialog::new()
                    .add_filter("ShapeIt", &[EXTENSION])
                    .pick_file()
                {
                    self.ask_or(Pending::Open(path), ctx);
                }
            }
            CommandId::Save => {
                self.save(false, false);
            }
            CommandId::Recover => self.show_recovery(),
            CommandId::SaveAs => {
                self.save(true, false);
            }
            CommandId::Versions => {
                self.versions_ui.open = true;
            }
            CommandId::Import => self.ask_import(None),
            CommandId::TracePicture => self.ask_import(Some(shapeit_io::Holds::Picture)),
            CommandId::Enclosure => self.ask_import(Some(shapeit_io::Holds::Board)),
            CommandId::Export => self.open_export(),
            CommandId::QuickExport => self.quick_export(),
            CommandId::FitScan => self.open_fit(),
            CommandId::SheetBase
            | CommandId::Flange
            | CommandId::Hem
            | CommandId::Fold
            | CommandId::SheetCut
            | CommandId::FlatPattern
            | CommandId::Nesting => self.start_sheet(id),
            CommandId::CompareFiles => self.ask_compare(),
            CommandId::Drawing => self.open_drawing(),
            CommandId::FromDrawing => self.ask_from_drawing(),
            CommandId::Clashes => self.open_clashes(ctx),
            CommandId::Assembly => {
                self.assembly.open = !self.assembly.open;
                // The cards share a corner of the view.
                self.building.open = false;
                self.machining.open = false;
                self.subd.open = false;
                self.strength.open = false;
            }
            CommandId::Building => {
                self.building.open = !self.building.open;
                self.assembly.open = false;
                self.machining.open = false;
                self.subd.open = false;
                self.strength.open = false;
            }
            CommandId::Strength => {
                self.strength.open = !self.strength.open;
                self.assembly.open = false;
                self.building.open = false;
                self.machining.open = false;
                self.subd.open = false;
            }
            CommandId::Smooth => {
                self.subd.open = !self.subd.open;
                self.assembly.open = false;
                self.building.open = false;
                self.machining.open = false;
            }
            CommandId::Machining => {
                self.machining.open = !self.machining.open;
                self.assembly.open = false;
                self.building.open = false;
            }
            CommandId::PrintOrientation
            | CommandId::PrintEstimate
            | CommandId::Lattice
            | CommandId::Relief
            | CommandId::Mold
            | CommandId::SlicerExport
            | CommandId::SendToPrinter => self.make_command(id),
            CommandId::Material
            | CommandId::ViewRealistic
            | CommandId::Environment
            | CommandId::SaveImage
            | CommandId::Record
            | CommandId::ExportViewer
            | CommandId::ExportAr => self.show_command(id),
            CommandId::Undo => {
                self.workspace.undo();
            }
            CommandId::Redo => {
                self.workspace.redo();
            }
            CommandId::Delete if self.sketch.is_some() => self.sketch_delete(),
            // An open list is closed first, not the card it belongs to.
            CommandId::Cancel if egui::Popup::is_any_open(ctx) => {
                egui::Popup::close_all(ctx);
            }
            CommandId::Cancel if self.ruler && self.sketch.is_none() => {
                self.ruler = false;
            }
            CommandId::Cancel if self.thread_waits.is_some() => self.stop_waiting_for_thread(),
            CommandId::Cancel if self.viewport.placing.is_some() => {
                self.viewport.placing = None;
            }
            // Escape ends the line: what is drawn stays.
            CommandId::Cancel if self.viewport.path.is_some() => self.finish_path(false),
            CommandId::Cancel if self.feature.is_some() => {
                self.feature_action(crate::feature_card::CardAction::Cancel);
            }
            CommandId::Cancel if self.sketch.is_some() => self.sketch_cancel(),
            CommandId::NewSketch => self.start_sketch(),
            CommandId::SpaceLine => {
                if !self.refuse_read_only() {
                    self.viewport.placing = None;
                    self.viewport.path = Some(Vec::new());
                }
            }
            CommandId::Extrude | CommandId::Revolve => self.start_sweep(id == CommandId::Revolve),
            CommandId::Fillet | CommandId::Chamfer => self.start_fillet(id == CommandId::Chamfer),
            CommandId::Shell => self.start_shell(),
            CommandId::Hole => self.start_hole(),
            CommandId::Thread => self.start_thread(),
            CommandId::Parts => self.parts.open = !self.parts.open,
            CommandId::Frame => self.start_frame(),
            CommandId::SaveBlank => self.open_save_blank(),
            CommandId::Script => self.open_script_editor(None),
            CommandId::Sweep => self.start_along(false),
            CommandId::Loft => self.start_along(true),
            CommandId::Mirror | CommandId::Pattern => self.start_copies(id == CommandId::Pattern),
            CommandId::MoveBody | CommandId::RotateBody | CommandId::Scale
                if self.selection_is_fixed() =>
            {
                let text = self.tr.tr("object-is-fixed");
                self.notices.push(text);
            }
            CommandId::Scale | CommandId::Copy | CommandId::Split | CommandId::RotateBody => {
                self.hold_tool(id);
                self.start_body_tool(id)
            }
            CommandId::PushPull => self.start_push_pull(),
            CommandId::MoveBody => {
                self.hold_tool(id);
                self.start_move();
            }
            CommandId::SelectSimilar => {
                let meshes = &self.workspace.built.meshes;
                self.workspace.parts = crate::similar::grown(&self.workspace.parts, |body| {
                    meshes.get(&body).map(|m| &**m)
                });
            }
            CommandId::NextFace | CommandId::PreviousFace => {
                self.step_face(id == CommandId::PreviousFace)
            }
            CommandId::OffsetFaces
            | CommandId::DeleteFaces
            | CommandId::MoveHole
            | CommandId::Draft => self.start_faces(id),
            CommandId::ConstructionPlane | CommandId::ConstructionAxis => {
                self.start_datum(id == CommandId::ConstructionAxis)
            }
            CommandId::Rename => self.rename_picked(),
            CommandId::Delete => self.delete_selected(),
            CommandId::Cancel => {
                if self.workspace.busy() {
                    self.workspace.cancel();
                } else {
                    self.workspace.select(None, false);
                }
            }
            CommandId::Union => self.boolean(Boolean::Union),
            CommandId::Subtract => self.boolean(Boolean::Difference),
            CommandId::Intersect => self.boolean(Boolean::Intersection),
            _ => match default_primitive(id) {
                Some(primitive) => self.add_primitive(primitive),
                None => return false,
            },
        }
        true
    }

    /// The primitive waits for a click on the grid; choosing it again,
    /// or Enter, puts it beside the other bodies.
    fn add_primitive(&mut self, primitive: Primitive) {
        if self.refuse_read_only() {
            return;
        }
        if self.viewport.placing.as_ref() == Some(&primitive) {
            self.place(None);
            return;
        }
        if self.feature.is_some() {
            self.feature_action(crate::feature_card::CardAction::Apply);
        }
        self.viewport.placing = Some(primitive);
    }

    /// Puts the primitive being placed with its base centre at a point,
    /// standing along the normal there, or beside the other bodies.
    pub(crate) fn place(&mut self, on: Option<([f64; 3], [f64; 3])>) {
        let Some(primitive) = self.viewport.placing.take() else {
            return;
        };
        let at = match on.map(|(c, _)| c) {
            // The anchor of each kind: a box by its corner, a sphere and a
            // torus by their middle, the others by the base centre.
            Some(c) => match primitive {
                Primitive::Box { size } => [c[0] - size[0] / 2.0, c[1] - size[1] / 2.0, c[2]],
                Primitive::Sphere { radius } => [c[0], c[1], c[2] + radius],
                Primitive::Torus { minor, .. } => [c[0], c[1], c[2] + minor],
                Primitive::Cylinder { .. } | Primitive::Cone { .. } => c,
            },
            // Beside what is there, on the grid, so it is not hidden inside.
            None => match self.workspace.bounds() {
                Some((_, hi)) => [(hi.x + 10.0).round(), 0.0, 0.0],
                None => [0.0; 3],
            },
        };
        let label = self.tr.tr(label_key(&primitive));
        // Built upright, then turned about the clicked point so that its
        // base lies on the face.
        let turn = on.and_then(|(about, [x, y, z])| {
            let across = x.hypot(y);
            let degrees = across.atan2(z).to_degrees();
            let axis = if across > 1e-9 {
                [-y / across, x / across, 0.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            (degrees > 1e-6).then_some((about, axis, degrees))
        });
        let id = self.workspace.change(&label, |d| {
            let id = d.push(Operation::Primitive { primitive, at });
            if let Some((about, axis, degrees)) = turn {
                d.push(Operation::Rotate {
                    bodies: vec![id],
                    about,
                    axis,
                    degrees,
                });
            }
            id
        });
        self.workspace.select(Some(id), false);
        self.frame_after_build = true;
    }

    /// A click while drawing a line in space: the next corner, the first
    /// one again to close the line, the last one again to end it.
    pub(crate) fn path_point(&mut self, at: [f64; 3]) {
        let Some(path) = &mut self.viewport.path else {
            return;
        };
        let same = |p: &[f64; 3]| (0..3).all(|i| (p[i] - at[i]).abs() < 1e-6);
        if path.len() > 2 && path.first().is_some_and(same) {
            self.finish_path(true);
        } else if path.last().is_some_and(same) {
            self.finish_path(false);
        } else {
            path.push(at);
        }
    }

    /// Makes a sketch in space of the corners clicked, if there are two.
    pub(crate) fn finish_path(&mut self, closed: bool) {
        let Some(path) = self.viewport.path.take() else {
            return;
        };
        if path.len() < 2 {
            return;
        }
        let label = self.tr.tr("cmd-space-line");
        let made = self.workspace.change(&label, |document| {
            use shapeit_document::commands::{apply, command};
            let new = command(
                document,
                "sketch.new",
                &serde_json::json!({"plane": "space"}),
            )?;
            let step = apply(document, new);
            let line = command(
                document,
                "sketch.polyline",
                &serde_json::json!({
                    "sketch": format!("s{}", step.0), "points": path, "closed": closed
                }),
            )?;
            apply(document, line);
            Ok::<_, shapeit_document::commands::CommandError>(step)
        });
        match made {
            Ok(step) => self.workspace.select(Some(step), false),
            Err(e) => self.notices.push(e.message),
        }
    }

    fn boolean(&mut self, operation: Boolean) {
        if self.refuse_read_only() {
            return;
        }
        let selection = self.workspace.selection.clone();
        let [target, tools @ ..] = selection.as_slice() else {
            self.notices.push(self.tr.tr("boolean-needs-two"));
            return;
        };
        if tools.is_empty() {
            self.notices.push(self.tr.tr("boolean-needs-two"));
            return;
        }
        let key = match operation {
            Boolean::Union => "cmd-union",
            Boolean::Difference => "cmd-subtract",
            Boolean::Intersection => "cmd-intersect",
        };
        let label = self.tr.tr(key);
        let (target, tools) = (*target, tools.to_vec());
        let step = self.workspace.change(&label, |d| {
            d.push(Operation::Boolean {
                operation,
                target,
                tools,
                keep_tools: false,
            })
        });
        // Bodies joined into one may give up their history.
        if operation == Boolean::Union {
            self.fixing.joined = Some((step, target));
        }
        self.workspace.select(Some(target), false);
    }

    fn selection_is_fixed(&self) -> bool {
        self.workspace.selection.iter().any(|id| {
            self.workspace
                .document()
                .looks
                .get(id)
                .is_some_and(|l| l.frozen || l.pinned)
        })
    }

    fn delete_selected(&mut self) {
        let mut ids = self.workspace.selection.clone();
        if ids.is_empty() {
            ids.extend(self.objects_ui.focus);
        }
        self.delete_objects(ids);
    }

    pub(crate) fn refuse_read_only(&mut self) -> bool {
        if self.workspace.read_only {
            let text = if self.workspace.newer.is_some() {
                self.tr.tr("file-newer-read-only")
            } else {
                self.tr.tr("file-read-only")
            };
            self.notices.push(text);
        }
        self.workspace.read_only
    }

    /// Does `pending` now, or asks first if there are unsaved changes.
    pub(crate) fn ask_or(&mut self, pending: Pending, ctx: &egui::Context) {
        self.workspace.finish_saving();
        if self.workspace.editor.is_dirty() {
            self.unsaved = Some(pending);
        } else {
            self.carry_out(pending, ctx);
        }
    }

    fn carry_out(&mut self, pending: Pending, ctx: &egui::Context) {
        self.stop_waiting_for_thread();
        match pending {
            Pending::New => {
                self.workspace.clear();
                self.start_closed = true;
            }
            Pending::Open(path) => self.open_file(&path),
            Pending::Example(index) => self.open_example(index),
            Pending::Template(index) => {
                self.workspace.start_from(crate::templates::document(index));
                self.start_closed = true;
            }
            Pending::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn open_example(&mut self, index: usize) {
        let Some(Ok(examples)) = &self.examples else {
            return;
        };
        let Some(example) = examples.list.get(index) else {
            return;
        };
        let title = example.title.get(self.tr.language()).to_owned();
        match examples.document(example) {
            Ok(document) => {
                self.workspace.open_copy(document, &title);
                self.start_closed = true;
                self.frame_after_build = true;
            }
            Err(e) => self.file_error(&e),
        }
    }

    pub(crate) fn open_file(&mut self, path: &std::path::Path) {
        match self.workspace.open(path) {
            Ok(()) => {
                self.settings.remember(path);
                self.save_settings();
                self.start_closed = true;
                self.frame_after_build = true;
                if self.workspace.read_only && self.workspace.newer.is_none() {
                    self.notices.push(self.tr.tr("file-opened-read-only"));
                }
            }
            Err(e) => self.file_error(&e),
        }
    }

    pub(crate) fn file_error(&mut self, error: &FileError) {
        let message = match error {
            FileError::NewerSchema(schema) => self
                .tr
                .tr_args("file-error-newer", &[("schema", &schema.to_string())]),
            _ => self.tr.tr(error.message_key()),
        };
        self.notices.push(format!("{message} ({error})"));
    }

    /// Saves; `ask` or a new document asks where. Returns whether it saved.
    /// Saves the document. With `wait` it returns only when the file is
    /// written, for what comes after the save and would lose work.
    fn save(&mut self, ask: bool, wait: bool) -> bool {
        // An open card has a step in the document only to show it. Saving
        // confirms it, as Enter does; with something wrong in the card the
        // file must not get what was never confirmed.
        if self.feature.as_ref().is_some_and(|c| c.step.is_some()) {
            if self.feature.as_ref().is_some_and(|c| c.error.is_some()) {
                self.notices.push(self.tr.tr("save-finish-card"));
                return false;
            }
            self.feature_action(crate::feature_card::CardAction::Apply);
        }
        let path = match (&self.workspace.path, ask, self.workspace.read_only) {
            (Some(path), false, false) => path.clone(),
            _ => {
                let stem = self
                    .workspace
                    .name()
                    .unwrap_or_else(|| self.tr.tr("file-default-name"));
                let name = format!("{stem}.{EXTENSION}");
                if self.headless {
                    // Answered later in the dialog; nothing is saved now.
                    self.path_dialog = Some(crate::path_dialog::PathDialog::new(
                        crate::path_dialog::Purpose::SaveAs,
                        self.workspace.path.as_deref(),
                        &name,
                    ));
                    return false;
                }
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("ShapeIt", &[EXTENSION])
                    .set_file_name(name)
                    .save_file()
                else {
                    return false;
                };
                if path.extension().is_none() {
                    path.with_extension(EXTENSION)
                } else {
                    path
                }
            }
        };
        if wait {
            self.save_at(&path)
        } else {
            let started = self.workspace.save_behind(&path);
            self.noted_save(&path, started)
        }
    }

    pub(crate) fn save_at(&mut self, path: &std::path::Path) -> bool {
        let done = self.workspace.save_to(path);
        self.noted_save(path, done)
    }

    /// Remembers a saved file, or says why it was not saved.
    fn noted_save(
        &mut self,
        path: &std::path::Path,
        done: Result<(), shapeit_document::FileError>,
    ) -> bool {
        match done {
            Ok(()) => {
                self.settings.remember(path);
                self.save_settings();
                true
            }
            Err(e) => {
                self.file_error(&e);
                false
            }
        }
    }

    /// The file dialog of `serve`, while it is open.
    pub(crate) fn path_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.path_dialog else {
            return;
        };
        let purpose = dialog.purpose;
        let Some(answer) = dialog.show(ctx, &self.tr) else {
            return;
        };
        self.path_dialog = None;
        if let crate::path_dialog::Answer::Chosen(path) = answer {
            match purpose {
                crate::path_dialog::Purpose::Open => self.ask_or(Pending::Open(path), ctx),
                crate::path_dialog::Purpose::SaveAs => {
                    self.save_at(&path);
                }
                crate::path_dialog::Purpose::Import => self.import_path(&path),
                crate::path_dialog::Purpose::Export(_) => {
                    if let Some(card) = self.pending_export.take() {
                        self.export_to(&path, &card);
                    } else if let Some(saving) = self.show.pending.take() {
                        self.save_shown(&path, saving);
                    }
                }
            }
        }
    }

    /// Catches closing the window with unsaved changes.
    pub(crate) fn guard_close(&mut self, ctx: &egui::Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing {
            self.workspace.finish_saving();
        }
        if closing && !self.quitting && self.workspace.editor.is_dirty() && self.measuring.is_none()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.unsaved = Some(Pending::Quit);
        }
    }

    /// "Save changes?" before something that would lose them.
    pub(crate) fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.unsaved.clone() else {
            return;
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(self.tr.tr("unsaved-title"));
            ui.label(self.tr.tr("unsaved-text"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.tr.tr("unsaved-save")).clicked() {
                    answer = Some(0);
                }
                if ui.button(self.tr.tr("unsaved-discard")).clicked() {
                    answer = Some(1);
                }
                if ui.button(self.tr.tr("unsaved-cancel")).clicked() {
                    answer = Some(2);
                }
            });
        });
        match answer {
            Some(0) => {
                self.unsaved = None;
                if self.save(false, true) {
                    self.carry_out(pending, ctx);
                }
            }
            Some(1) => {
                self.unsaved = None;
                self.carry_out(pending, ctx);
            }
            Some(_) => self.unsaved = None,
            None => {}
        }
    }

    /// The list of bodies and the properties of the selected one.
    /// The selected body's name and values, or the sizes of the selected
    /// parts.
    fn selection_panel(&mut self, ui: &mut egui::Ui) {
        if let [body] = self.workspace.selection.as_slice() {
            let body = *body;
            self.properties(ui);
            if let Some(mass) = self.workspace.built.mass.get(&body) {
                let sizes = crate::units::Sizes {
                    units: self.workspace.document().units,
                    decimals: usize::from(self.settings.decimals.min(6)),
                    tr: &self.tr,
                };
                let across = [0, 1, 2].map(|i| mass.max[i] - mass.min[i]);
                ui.label(sizes.sides(&across));
                ui.label(format!("V {}", sizes.volume(mass.volume)));
            }
            let links = &self.workspace.built.links;
            if let Some(&source) = links.get(&body) {
                let name = self.object_name(source);
                ui.weak(self.tr.tr_args("properties-linked-to", &[("name", &name)]));
            }
            let copies = links.values().filter(|&&source| source == body).count();
            if copies > 0 {
                ui.weak(
                    self.tr
                        .tr_count("properties-linked-copies", "count", copies as f64),
                );
            }
        }
        let parts = self.workspace.parts.clone();
        if parts.len() > 1 {
            ui.label(
                self.tr
                    .tr_count("context-selected", "count", parts.len() as f64),
            );
        }
        // Parts of the same sizes are one line with their number.
        let mut alike: Vec<(String, usize)> = Vec::new();
        for (body, part) in parts {
            let Some(measured) = self.workspace.measure(body, part) else {
                continue;
            };
            let sizes = crate::units::Sizes {
                units: self.workspace.document().units,
                decimals: usize::from(self.settings.decimals.min(6)),
                tr: &self.tr,
            };
            let text = sizes.of(&measured).join(", ");
            match alike.iter_mut().find(|(t, _)| *t == text) {
                Some((_, n)) => *n += 1,
                None => alike.push((text, 1)),
            }
        }
        for (text, n) in alike.iter().take(8) {
            if *n > 1 {
                ui.label(format!("{n} × {text}"));
            } else {
                ui.label(text);
            }
        }
        if alike.len() > 8 {
            ui.weak("…");
        }
    }

    /// Construction planes and axes, each with a sketch button (planes)
    /// and a delete button.
    /// A construction plane or axis card, from what is selected: a flat
    /// face gives its plane and normal, a body its centre.
    pub(crate) fn start_datum(&mut self, axis: bool) {
        use crate::feature_card::{CardAction, FeatureCard, Kind};
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        if let Some((name, args)) = self.datum_from_selection(axis) {
            match shapeit_document::commands::command(self.workspace.document(), name, &args) {
                Ok(command) => {
                    let label = self.tr.tr(if axis { "cmd-axis" } else { "cmd-plane" });
                    self.workspace
                        .change(&label, |d| shapeit_document::commands::apply(d, command));
                }
                Err(e) => self.notices.push(e.message),
            }
            return;
        }
        let face = self
            .workspace
            .parts
            .iter()
            .find_map(|&(body, part)| match part {
                shapeit_document::commands::Part::Face(k) => {
                    let info = self.workspace.built.meshes.get(&body)?.face_info(k);
                    info.flat
                        .then(|| (info.centre, info.normal, format!("b{}.f{k}", body.0)))
                }
                _ => None,
            });
        let centre = face.as_ref().map(|f| f.0).or_else(|| {
            let body = self.workspace.selection.first()?;
            let m = self.workspace.built.mass.get(body)?;
            Some([0, 1, 2].map(|i| (m.min[i] + m.max[i]) / 2.0))
        });
        let flat = face.is_some();
        let kind = if axis {
            Kind::Axis {
                origin: centre.unwrap_or([0.0; 3]),
                normal: face.as_ref().map(|f| f.1),
            }
        } else {
            let mut bases: Vec<String> = ["xy", "xz", "yz"].map(String::from).to_vec();
            bases.extend(
                shapeit_document::datums::live(self.workspace.document())
                    .into_iter()
                    .filter(|(_, op)| matches!(op, Operation::Plane { .. }))
                    .map(|(id, _)| shapeit_document::datums::datum_id(id)),
            );
            Kind::Plane { bases, face }
        };
        let units = self.workspace.document().units;
        let mut card = FeatureCard::new(kind, StepId(0), Vec::new(), None).with_units(units);
        if axis {
            // Along the face's normal if one is selected, else upright.
            card.world_axis = if flat { 3 } else { 2 };
        } else if !flat {
            card.distance = crate::units::length_text(20.0, units);
        }
        self.feature = Some(card);
        self.feature_action(CardAction::Changed);
    }

    /// A selection that says by itself where the plane or axis goes: three
    /// corners or two parallel faces for a plane, two corners for an axis.
    fn datum_from_selection(&self, axis: bool) -> Option<(&'static str, serde_json::Value)> {
        use shapeit_document::commands::Part;
        let meshes = &self.workspace.built.meshes;
        let parts = &self.workspace.parts;
        let corners: Vec<[f64; 3]> = parts
            .iter()
            .filter_map(|&(body, part)| match part {
                Part::Vertex(k) => Some(meshes.get(&body)?.corners().get(k)?.map(f64::from)),
                _ => None,
            })
            .collect();
        let faces: Vec<_> = parts
            .iter()
            .filter_map(|&(body, part)| match part {
                Part::Face(k) => Some(meshes.get(&body)?.face_info(k)),
                _ => None,
            })
            .filter(|f| f.flat)
            .collect();
        match (parts.len(), corners.as_slice(), faces.as_slice()) {
            (2, [a, b], _) if axis => Some((
                "model.axis",
                serde_json::json!({ "how": "two_points", "points": [a, b] }),
            )),
            (3, [a, b, c], _) if !axis => Some((
                "model.plane",
                serde_json::json!({ "how": "three_points", "points": [a, b, c] }),
            )),
            (2, _, [a, b]) if !axis => {
                let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
                if dot(a.normal, b.normal).abs() < 0.9999 {
                    return None;
                }
                let gap = dot([0, 1, 2].map(|i| b.centre[i] - a.centre[i]), a.normal);
                let origin = [0, 1, 2].map(|i| a.centre[i] + a.normal[i] * gap / 2.0);
                Some((
                    "model.plane",
                    serde_json::json!({
                        "how": "point_normal", "origin": origin, "normal": a.normal
                    }),
                ))
            }
            _ => None,
        }
    }

    /// The document's sketches; a click opens one in sketch mode.
    /// Gives a body the name typed for it in the properties panel.
    fn take_name(&mut self) {
        let Some((body, text)) = self.naming.take() else {
            return;
        };
        let text = text.trim();
        if !text.is_empty() && text != self.object_name(body) {
            let label = self.tr.tr("body-rename");
            self.workspace
                .change(&label, |d| d.look_mut(body).name = text.to_owned());
        }
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        let [body] = self.workspace.selection.as_slice() else {
            return;
        };
        let body = *body;
        // Name.
        // What is being typed is kept from frame to frame, apart from the
        // name the body still has.
        let mut name = match &self.naming {
            Some((typing, text)) if *typing == body => text.clone(),
            _ => self.object_name(body),
        };
        ui.horizontal(|ui| {
            let label = ui.label(self.tr.tr("body-name"));
            let mut edit = egui::TextEdit::singleline(&mut name).show(ui);
            let response = edit.response.response.labelled_by(label.id);
            // Coming into the field takes the whole name: typing replaces it.
            if response.gained_focus() {
                use egui::text::{CCursor, CCursorRange};
                let all = CCursorRange::two(CCursor::new(0), CCursor::new(name.chars().count()));
                edit.state.cursor.set_char_range(Some(all));
                edit.state.store(ui.ctx(), response.id);
            }
            if response.has_focus() {
                self.naming = Some((body, name));
                self.naming_field = Some(response.id);
            } else if response.lost_focus() {
                self.naming = Some((body, name));
                self.take_name();
            }
        });
        if let Some(links) = self.links_of(body) {
            ui.label(egui::RichText::new(links).small());
        }
        if self.workspace.built.faceted.contains(&body) {
            ui.label(egui::RichText::new(self.tr.tr("body-faceted")).small())
                .on_hover_text(self.tr.tr("body-faceted-why"));
        }
        // Parameters of the step that made the body.
        let Some(Operation::Primitive { primitive, at }) = self
            .workspace
            .document()
            .step(body)
            .map(|s| s.operation.clone())
        else {
            return;
        };
        // Where the body is now: the moves after it count too.
        let (mut moved, mut held_on) = ([0.0; 3], false);
        for step in &self.workspace.document().steps {
            match &step.operation {
                Operation::Move { bodies, offset } if bodies.contains(&body) => {
                    moved = [0, 1, 2].map(|i| moved[i] + offset[i]);
                }
                Operation::Rotate { .. } => {}
                operation => {
                    let (_, changed, used) = shapeit_document::commands::effect(operation, step.id);
                    held_on |= changed.contains(&body) || used.contains(&body);
                }
            }
        }
        let was = [0, 1, 2].map(|i| at[i] + moved[i]);
        let (mut primitive, mut place) = (primitive, was);
        let mut commit = false;
        let units = self.workspace.document().units;
        let per = units.millimetres();
        let suffix = format!(" {}", crate::units::unit_name(&self.tr, units));
        let comma = self.tr.language() == shapeit_i18n::Language::Russian;
        let mut field = |ui: &mut egui::Ui, label: String, value: &mut f64, min: f64| {
            let label = ui.label(label);
            // Shown and dragged in the document's units, kept in millimetres.
            let mut shown = *value / per;
            let response = ui
                .add(
                    egui::DragValue::new(&mut shown)
                        // A typed number counts when it is finished, not
                        // digit by digit.
                        .update_while_editing(false)
                        .speed(0.5 / per)
                        .range(min / per..=1.0e6 / per)
                        .suffix(suffix.as_str())
                        // The interface's decimal separator, both ways.
                        .custom_formatter(|v, range| {
                            let decimals = (*range.end()).clamp(2, 6);
                            crate::units::fixed(v, decimals, comma)
                        })
                        .custom_parser(|text| shapeit_numbers::evaluate_plain(text).ok()),
                )
                .labelled_by(label.id);
            if response.changed() {
                *value = shown * per;
            }
            // One step of the history per edit, not per frame of a drag.
            commit |= response.drag_stopped() || (response.changed() && !response.dragged());
        };
        egui::Grid::new("primitive").num_columns(2).show(ui, |ui| {
            match &mut primitive {
                Primitive::Box { size } => {
                    for (axis, v) in ["X", "Y", "Z"].iter().zip(size.iter_mut()) {
                        field(ui, format!("{} {axis}", self.tr.tr("prop-size")), v, 0.01);
                        ui.end_row();
                    }
                }
                Primitive::Cylinder { radius, height } | Primitive::Cone { radius, height } => {
                    field(ui, self.tr.tr("prop-radius"), radius, 0.01);
                    ui.end_row();
                    field(ui, self.tr.tr("prop-height"), height, 0.01);
                    ui.end_row();
                }
                Primitive::Sphere { radius } => {
                    field(ui, self.tr.tr("prop-radius"), radius, 0.01);
                    ui.end_row();
                }
                Primitive::Torus { major, minor } => {
                    field(ui, self.tr.tr("prop-major"), major, 0.02);
                    ui.end_row();
                    field(ui, self.tr.tr("prop-minor"), minor, 0.01);
                    ui.end_row();
                }
            }
            for (axis, v) in ["X", "Y", "Z"].iter().zip(place.iter_mut()) {
                field(
                    ui,
                    format!("{} {axis}", self.tr.tr("prop-position")),
                    v,
                    -1.0e6,
                );
                ui.end_row();
            }
        });
        if commit && !self.workspace.read_only {
            let label = self.tr.tr("body-edit");
            let delta = [0, 1, 2].map(|i| place[i] - was[i]);
            // Later steps know its faces by where they are: the body is
            // then moved after them, not built elsewhere.
            // So is one with children, which go along.
            let family = self.workspace.document().family(&[body]);
            let by_move = (held_on || family.len() > 1) && delta != [0.0; 3];
            let at = if by_move {
                at
            } else {
                [0, 1, 2].map(|i| at[i] + delta[i])
            };
            self.workspace.change(&label, |d| {
                if let Some(step) = d.steps.iter_mut().find(|s| s.id == body) {
                    step.operation = Operation::Primitive { primitive, at };
                }
                if !by_move {
                    return;
                }
                if let Some(Operation::Move { bodies, offset }) =
                    d.steps.last_mut().map(|s| &mut s.operation)
                    && *bodies == family
                {
                    *offset = [0, 1, 2].map(|i| offset[i] + delta[i]);
                } else {
                    d.push(Operation::Move {
                        bodies: family,
                        offset: delta,
                    });
                }
            });
        }
    }

    /// The steps that failed, in the status line: the first with its way
    /// out, the rest in a list a click opens. A mass edit can fail dozens.
    fn failed_steps(&mut self, ui: &mut egui::Ui) {
        let errors: Vec<_> = self.workspace.built.errors.clone().into_iter().collect();
        let Some((first, error)) = errors.first() else {
            return;
        };
        let mut repair = None;
        let said = |tr: &shapeit_i18n::Localizer, error: &shapeit_core::CoreError| {
            (
                tr.tr(error.kind.message_key()),
                tr.tr(error.kind.hint_key()),
            )
        };
        let warning = ui.visuals().warn_fg_color;
        let step_failed = |tr: &shapeit_i18n::Localizer, step: &StepId| {
            tr.tr_args("status-step-failed", &[("step", &step.0.to_string())])
        };
        let (what, hint) = said(&self.tr, error);
        ui.separator();
        ui.colored_label(warning, step_failed(&self.tr, first))
            .on_hover_text(format!("{what}\n{hint}\n\n{}", error.detail));
        // The way out, next to what went wrong.
        if ui.button(self.tr.tr("status-fix-off")).clicked() {
            repair = Some(TimelineAction::Suppress(*first, true));
        }
        if ui.button(self.tr.tr("status-fix-delete")).clicked() {
            repair = Some(TimelineAction::Delete(*first));
        }
        if errors.len() > 1 {
            let count = errors.len().to_string();
            let title = self.tr.tr_args("status-errors-all", &[("count", &count)]);
            ui.menu_button(title, |ui| {
                ui.set_width(420.0);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (step, error) in &errors {
                            let (what, hint) = said(&self.tr, error);
                            ui.colored_label(warning, step_failed(&self.tr, step));
                            ui.add(egui::Label::new(format!("{what} {hint}")).wrap())
                                .on_hover_text(&error.detail);
                            ui.horizontal(|ui| {
                                if ui.button(self.tr.tr("status-fix-off")).clicked() {
                                    repair = Some(TimelineAction::Suppress(*step, true));
                                    ui.close();
                                }
                                if ui.button(self.tr.tr("status-fix-delete")).clicked() {
                                    repair = Some(TimelineAction::Delete(*step));
                                    ui.close();
                                }
                            });
                            ui.separator();
                        }
                    });
            });
        }
        ui.label(format!("{what} {hint}"));
        if let Some(action) = repair {
            self.timeline_action(action);
        }
    }

    /// The line under the viewport: rebuilding, failed steps, and the
    /// volume of the selection.
    pub(crate) fn status_line(&mut self, ui: &mut egui::Ui) {
        // One row whatever happens: text that does not fit is cut short and
        // shown whole under the pointer, so the view keeps its height.
        ui.horizontal(|ui| {
            // Empty or full, the same height: the view above must not move.
            ui.set_min_height(STATUS_HEIGHT);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            // The volume and the area keep the right end; the rest is cut
            // short before them.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.status_sizes(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    self.status_state(ui);
                });
            });
        });
    }

    fn status_sizes(&mut self, ui: &mut egui::Ui) {
        let mass: Vec<_> = self
            .workspace
            .selection
            .iter()
            .filter_map(|id| self.workspace.built.mass.get(id))
            .collect();
        if mass.is_empty() {
            return;
        }
        let sizes = crate::units::Sizes {
            units: self.workspace.document().units,
            decimals: usize::from(self.settings.decimals.min(6)),
            tr: &self.tr,
        };
        if let Some(grams) = self.selected_mass() {
            ui.label(
                self.tr
                    .tr_args("status-mass", &[("mass", &sizes.mass(grams))]),
            );
        }
        let volume: f64 = mass.iter().map(|m| m.volume).sum();
        let area: f64 = mass.iter().map(|m| m.area).sum();
        ui.label(self.tr.tr_args(
            "status-volume",
            &[
                ("volume", &sizes.volume(volume)),
                ("area", &sizes.area(area)),
            ],
        ));
    }

    fn status_state(&mut self, ui: &mut egui::Ui) {
        if !self.workspace.document().requirements.is_empty() {
            let results = self.requirement_results();
            let failed = results.iter().filter(|(_, s)| !s.passed()).count();
            let palette = self.palette(ui.ctx());
            let (text, tint) = if failed == 0 {
                (self.tr.tr("status-requirements-met"), palette.accent)
            } else {
                (
                    self.tr
                        .tr_count("status-requirements-failed", "count", failed as f64),
                    palette.warning,
                )
            };
            if ui
                .add(egui::Button::new(egui::RichText::new(text).color(tint)).frame(false))
                .clicked()
            {
                self.side_tab = crate::sidebar::SideTab::Requirements;
            }
            ui.separator();
        }
        if self.viewport.placing.is_some() {
            ui.label(self.tr.tr("status-placing"));
        }
        if let Some(what) = self.exchange.busy() {
            ui.spinner();
            ui.label(what.to_owned());
            ui.separator();
        }
        if self.workspace.busy() {
            ui.spinner();
            ui.label(self.tr.tr("status-rebuilding"));
            if ui.button(self.tr.tr("status-cancel")).clicked() {
                self.workspace.cancel();
            }
        } else if self.workspace.built.cancelled {
            ui.label(self.tr.tr("status-cancelled"));
            if ui.button(self.tr.tr("status-rebuild")).clicked() {
                self.workspace.rebuild();
            }
        }
        let sizes = crate::units::Sizes {
            units: self.workspace.document().units,
            decimals: usize::from(self.settings.decimals.min(6)),
            tr: &self.tr,
        };
        if let [(body, part)] = self.workspace.parts.as_slice() {
            let name = self.object_name(*body);
            let text = self
                .workspace
                .measure(*body, *part)
                .map(|m| sizes.of(&m).join(", "))
                .unwrap_or_default();
            let line = match part {
                Part::Edge(k) => Some(self.tr.tr_args(
                    "status-edge",
                    &[("body", &name), ("edge", &k.to_string()), ("sizes", &text)],
                )),
                Part::Vertex(k) => Some(self.tr.tr_args(
                    "status-vertex",
                    &[
                        ("body", &name),
                        ("vertex", &k.to_string()),
                        ("sizes", &text),
                    ],
                )),
                Part::Face(k) => Some(self.tr.tr_args(
                    "status-face",
                    &[("body", &name), ("face", &k.to_string()), ("sizes", &text)],
                )),
                Part::Body => None,
            };
            if let Some(line) = line {
                ui.label(line);
            }
        } else if self.workspace.parts.len() > 1 {
            ui.label(self.tr.tr_args(
                "status-parts",
                &[("count", &self.workspace.parts.len().to_string())],
            ));
            if let [(a, pa), (b, pb)] = self.workspace.parts.as_slice()
                && let (Some(ma), Some(mb)) = (
                    self.workspace.measure(*a, *pa),
                    self.workspace.measure(*b, *pb),
                )
            {
                let gap = sizes.between(&shapeit_core::measure::between(&ma, &mb));
                ui.label(self.tr.tr_args("status-gap", &[("gap", &gap)]));
            }
        }
        self.failed_steps(ui);
    }
}

impl ShapeItApp {
    /// The mass of the selected bodies in grams, when every one of them
    /// has a material: a body without one has no density to go by.
    pub(crate) fn selected_mass(&self) -> Option<f64> {
        let document = self.workspace.document();
        let mut total = 0.0;
        let mut any = false;
        for id in &self.workspace.selection {
            let volume = self.workspace.built.mass.get(id)?.volume;
            let look = document.looks.get(id)?;
            if look.material.is_empty() {
                return None;
            }
            total += document.material_of(*id).mass(volume);
            any = true;
        }
        any.then_some(total)
    }

    /// The proposal waiting for an answer: what it changes, in words and
    /// numbers, the colours of the view, and the buttons.
    pub(crate) fn proposal_bar(&mut self, ui: &mut egui::Ui, palette: &shapeit_ui_kit::Palette) {
        let Some(proposal) = &self.workspace.proposal else {
            return;
        };
        let who = match &proposal.author {
            Author::Chat => self.tr.tr("proposal-from-chat"),
            Author::Variant(name) => self
                .tr
                .tr_args("proposal-from-variant", &[("name", name.as_str())]),
            Author::External(client) => self
                .tr
                .tr_args("proposal-from-client", &[("client", client.as_str())]),
        };
        let accept_text = if matches!(proposal.author, Author::Variant(_)) {
            self.tr.tr("variant-switch-to")
        } else {
            self.tr.tr("proposal-accept")
        };
        let changes = proposal.summary();
        let stale = self.workspace.proposal_stale();
        let numbers = self.workspace.proposal_numbers();
        let busy = self.workspace.proposal_busy();
        let mut accept = false;
        let mut reject = false;
        let mut replay = false;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(who);
            if !changes.is_empty() {
                ui.label(
                    self.tr
                        .tr_args("proposal-changes", &[("list", changes.as_str())]),
                );
            }
            if busy {
                ui.spinner();
                ui.label(self.tr.tr("proposal-building"));
            }
        });
        if let Some(n) = numbers {
            let comma = self.tr.language() == shapeit_i18n::Language::Russian;
            let num = |v: f64| shapeit_numbers::format(v, 1, comma);
            let size = |s: [f64; 3]| format!("{} × {} × {}", num(s[0]), num(s[1]), num(s[2]));
            ui.horizontal_wrapped(|ui| {
                ui.label(self.tr.tr_args(
                    "proposal-volume",
                    &[
                        ("before", &num(n.volume_before)),
                        ("after", &num(n.volume_after)),
                        ("delta", &{
                            let d = n.volume_after - n.volume_before;
                            let sign = if d > 0.0 { "+" } else { "" };
                            format!("{sign}{}", num(d))
                        }),
                    ],
                ));
                ui.label(self.tr.tr_args(
                    "proposal-size",
                    &[
                        ("before", &size(n.size_before)),
                        ("after", &size(n.size_after)),
                    ],
                ));
            });
        }
        ui.horizontal_wrapped(|ui| {
            // Each swatch shows the pattern its faces have in the view too.
            let swatch = |ui: &mut egui::Ui, colour: egui::Color32, lines: u8, text: String| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 2.0, colour);
                let stroke = egui::Stroke::new(1.0, ui.visuals().extreme_bg_color);
                for k in [4.0, 9.0, 14.0] {
                    if lines >= 1 {
                        painter.line_segment(
                            [
                                rect.left_bottom() + egui::vec2(k - 4.0, 0.0),
                                rect.left_top() + egui::vec2(k, 0.0),
                            ],
                            stroke,
                        );
                    }
                    if lines >= 2 {
                        painter.line_segment(
                            [
                                rect.left_top() + egui::vec2(k - 4.0, 0.0),
                                rect.left_bottom() + egui::vec2(k, 0.0),
                            ],
                            stroke,
                        );
                    }
                }
                ui.label(text);
            };
            swatch(
                ui,
                palette.diff_added,
                0,
                self.tr.tr("proposal-legend-added"),
            );
            swatch(
                ui,
                palette.diff_changed,
                1,
                self.tr.tr("proposal-legend-changed"),
            );
            swatch(
                ui,
                palette.diff_removed,
                2,
                self.tr.tr("proposal-legend-removed"),
            );
            ui.separator();
            if stale {
                ui.colored_label(ui.visuals().warn_fg_color, self.tr.tr("proposal-stale"));
                replay = ui.button(self.tr.tr("proposal-replay")).clicked();
            } else {
                accept = ui
                    .add_enabled(!busy, egui::Button::new(accept_text.clone()))
                    .clicked();
            }
            reject = ui.button(self.tr.tr("proposal-reject")).clicked();
        });
        if accept {
            self.accept_proposal();
        } else if replay {
            if let Err(e) = self.workspace.replay_proposal() {
                self.notices.push(self.tr.tr_args(
                    "proposal-replay-failed",
                    &[
                        ("number", &(e.change + 1).to_string()),
                        ("reason", &e.error.message),
                    ],
                ));
            }
        } else if reject {
            self.workspace.reject_proposal();
        }
    }
}

impl ShapeItApp {
    /// Lets MCP clients work on this window (`shapeit mcp` finds it).
    pub(crate) fn start_bridge(&mut self, _ctx: &egui::Context) {
        let Some(paths) = &self.paths else {
            return;
        };
        if let Err(e) = self.bridge.listen(&paths.data) {
            self.notices.push(
                self.tr
                    .tr_args("mcp-bridge-failed", &[("reason", &e.to_string())]),
            );
        }
    }

    /// Shares the document with MCP clients and takes what they did.
    pub(crate) fn serve_clients(&mut self, ctx: &egui::Context) {
        self.bridge
            .publish(ctx, &self.workspace, self.settings.accept_external);
        for event in self.bridge.take_events() {
            match event {
                crate::bridge::Event::Proposal(Some(proposal)) => {
                    self.workspace.proposal = Some(*proposal);
                    self.workspace.rebuild_proposal();
                }
                crate::bridge::Event::Proposal(None) => self.workspace.reject_proposal(),
                crate::bridge::Event::Outcome(shapeit_mcp::Outcome::Accept) => {
                    if self.workspace.read_only {
                        continue;
                    }
                    let label = self.tr.tr("proposal-undo-label");
                    if self.workspace.accept_proposal(&label).is_err() {
                        self.notices.push(self.tr.tr("proposal-stale"));
                    }
                }
                crate::bridge::Event::Outcome(shapeit_mcp::Outcome::Reject) => {
                    self.workspace.reject_proposal();
                }
            }
        }
    }
}

impl ShapeItApp {
    /// Makes the open proposal one step of the document.
    pub(crate) fn accept_proposal(&mut self) {
        if self.refuse_read_only() {
            return;
        }
        let label = self.tr.tr("proposal-undo-label");
        if self.workspace.accept_proposal(&label).is_err() {
            self.notices.push(self.tr.tr("proposal-stale"));
        }
    }

    /// The chat beside the viewport.
    pub(crate) fn chat_panel(&mut self, ui: &mut egui::Ui) {
        self.chat.poll();
        let chat_proposal = self
            .workspace
            .proposal
            .as_ref()
            .is_some_and(|p| p.author == Author::Chat);
        let mut send = false;
        let local = self.local_model();
        let action = self.chat.ui(
            ui,
            &self.tr,
            &self.settings.chat,
            local.is_some(),
            chat_proposal,
            &mut send,
        );
        if send {
            let key = match self.secrets.get(&shapeit_secrets::SecretId::ChatKey) {
                Ok(key) => key,
                Err(e) => {
                    let (message, next) = e.message_keys();
                    self.notices
                        .push(format!("{} {}", self.tr.tr(message), self.tr.tr(next)));
                    None
                }
            };
            let address = self.settings.chat.address.trim().to_owned();
            let model = match local {
                Some(local) if address.is_empty() => crate::chat::Model::Local(local),
                _ => crate::chat::Model::Remote(shapeit_chat::Endpoint {
                    address,
                    model: self.settings.chat.model.trim().to_owned(),
                    key,
                }),
            };
            let host = self.bridge.chat_host();
            // The chat reads the window as it is now.
            self.bridge
                .publish(ui.ctx(), &self.workspace, self.settings.accept_external);
            self.chat.send(ui.ctx(), model, host);
        }
        match action {
            Some(crate::chat::ChatAction::OpenSettings) => self.settings_open = true,
            Some(crate::chat::ChatAction::PinSelection) => {
                for id in crate::bridge::selection_ids(&self.workspace) {
                    if !self.chat.pinned.contains(&id) {
                        self.chat.pinned.push(id);
                    }
                }
            }
            Some(crate::chat::ChatAction::Accept) => self.accept_proposal(),
            Some(crate::chat::ChatAction::Reject) => self.workspace.reject_proposal(),
            None => {}
        }
    }

    /// The local model, if its component is installed; looked for once.
    pub(crate) fn local_model(
        &mut self,
    ) -> Option<std::sync::Arc<shapeit_chat::local::LocalModel>> {
        self.local_model
            .get_or_insert_with(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|exe| shapeit_chat::local::locate(&exe))
                    .map(shapeit_chat::local::LocalModel::new)
            })
            .clone()
    }

    /// The chat model's key in the settings: saved to the keyring only.
    pub(crate) fn chat_key_row(&mut self, ui: &mut egui::Ui, label: egui::Id) {
        let saved = *self.chat_key_saved.get_or_insert_with(|| {
            matches!(
                self.secrets.get(&shapeit_secrets::SecretId::ChatKey),
                Ok(Some(_))
            )
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.chat_key)
                    .password(true)
                    .hint_text(self.tr.tr("settings-chat-key-hint"))
                    .desired_width(180.0),
            )
            .labelled_by(label);
            let mut outcome = None;
            if ui
                .add_enabled(
                    !self.chat_key.trim().is_empty(),
                    egui::Button::new(self.tr.tr("settings-chat-key-save")),
                )
                .clicked()
            {
                let key = std::mem::take(&mut self.chat_key);
                outcome = Some(
                    self.secrets
                        .set(&shapeit_secrets::SecretId::ChatKey, key.trim())
                        .map(|()| true),
                );
            }
            if saved && ui.button(self.tr.tr("settings-chat-key-remove")).clicked() {
                outcome = Some(
                    self.secrets
                        .delete(&shapeit_secrets::SecretId::ChatKey)
                        .map(|()| false),
                );
            }
            match outcome {
                Some(Ok(now)) => self.chat_key_saved = Some(now),
                Some(Err(e)) => {
                    let (message, next) = e.message_keys();
                    self.notices
                        .push(format!("{} {}", self.tr.tr(message), self.tr.tr(next)));
                }
                None => {}
            }
            let status = if self.chat_key_saved == Some(true) {
                self.tr.tr("settings-chat-key-saved")
            } else {
                self.tr.tr("settings-chat-key-none")
            };
            ui.weak(status);
        });
    }
}

/// Sketch mode: starting, the frame over the view, and its commands.
impl ShapeItApp {
    /// A new sketch on the selected flat face, or on the ground plane, and
    /// sketch mode on it.
    pub(crate) fn start_sketch(&mut self) {
        self.start_sketch_on(None);
    }

    /// A new sketch on the construction plane `datum` (`d<n>`), or else on
    /// the flat face selected, or else on XY.
    pub(crate) fn start_sketch_on(&mut self, datum: Option<String>) {
        if self.refuse_read_only() {
            return;
        }
        self.start_closed = true;
        // A body waiting for its place is given up: clicks draw now.
        self.viewport.placing = None;
        let face = self
            .workspace
            .parts
            .iter()
            .find_map(|&(body, part)| match part {
                shapeit_document::commands::Part::Face(k) => {
                    let info = self.workspace.built.meshes.get(&body)?.face_info(k);
                    info.flat.then_some((body, k, info))
                }
                _ => None,
            });
        let args = match face {
            _ if datum.is_some() => serde_json::json!({ "plane": datum }),
            Some((body, k, info)) => serde_json::json!({
                "face": format!("b{}.f{k}", body.0),
                "origin": zero_on(info.centre, info.normal),
                "normal": info.normal,
            }),
            // Looking from the front or the side, it is that plane that
            // is meant.
            None => serde_json::json!({ "plane": self.plane_in_view() }),
        };
        self.open_sketch(&args);
    }

    /// The world plane the view looks squarely at, else the ground.
    fn plane_in_view(&self) -> &'static str {
        let (_, way) = self
            .viewport
            .camera
            .ray(shapeit_render::glam::DVec2::ZERO, 1.0, 1.0);
        if way.y.abs() > 0.95 {
            "xz"
        } else if way.x.abs() > 0.95 {
            "yz"
        } else {
            "xy"
        }
    }

    /// Adds the sketch `args` describe and goes on to draw in it.
    pub(crate) fn open_sketch(&mut self, args: &serde_json::Value) {
        let command = match shapeit_document::commands::command(
            self.workspace.document(),
            "sketch.new",
            args,
        ) {
            Ok(command) => command,
            Err(e) => {
                self.notices.push(e.message);
                return;
            }
        };
        let label = self.tr.tr("cmd-sketch");
        let step = self
            .workspace
            .change(&label, |d| shapeit_document::commands::apply(d, command));
        self.edit_sketch(step);
    }

    /// Sketch mode on an existing sketch; the view turns to face it.
    pub(crate) fn edit_sketch(&mut self, step: StepId) {
        // A card left open would go on showing the sketch as it was.
        if self.feature.is_some() {
            self.feature_action(crate::feature_card::CardAction::Apply);
        }
        if let Some(sketch) = self.workspace.sketch_of(step) {
            self.workspace.selection.clear();
            self.workspace.parts.clear();
            self.face_plane(&sketch.plane);
            let mut mode = crate::sketch_mode::SketchMode::new(step);
            // An empty sketch is there to draw in, a drawn one to change.
            if !sketch.curves.is_empty() {
                mode.tool = crate::sketch_mode::Tool::Select;
            }
            self.sketch = Some(mode);
        }
    }

    /// A body clicked while a sketch is open: the sketch is done with and
    /// the face is chosen.
    fn leave_sketch_for(&mut self, at: egui::Pos2) {
        let Some((rect, _)) = self.viewport.last else {
            return;
        };
        let d = at - rect.center();
        let (origin, way) = self.viewport.camera.ray(
            shapeit_render::glam::DVec2::new(f64::from(d.x), f64::from(d.y)),
            f64::from(rect.width()),
            f64::from(rect.height()),
        );
        if let Some((_, body, face)) = self.workspace.hit(origin, way) {
            self.sketch = None;
            // The view stays where the click was aimed.
            self.before_sketch = None;
            self.pick(Some((body, Part::Face(face))), false);
        }
    }

    /// Turns the view to look straight at a sketch's plane.
    fn face_plane(&mut self, plane: &shapeit_sketch::SketchPlane) {
        use shapeit_render::camera::StandardView;
        use shapeit_sketch::PlaneSource;
        if self.before_sketch.is_none() {
            self.before_sketch = Some(self.viewport.heading());
        }
        match plane.source {
            PlaneSource::Xy => self.viewport.set_view(StandardView::Top),
            PlaneSource::Xz => self.viewport.set_view(StandardView::Front),
            PlaneSource::Yz => self.viewport.set_view(StandardView::Right),
            _ => self.viewport.look_along(plane.normal()),
        }
    }

    pub(crate) fn sketch_delete(&mut self) {
        if let Some(action) = self
            .sketch
            .as_mut()
            .and_then(crate::sketch_mode::SketchMode::delete)
        {
            self.sketch_action(action);
        }
    }

    pub(crate) fn sketch_cancel(&mut self) {
        if let Some(mode) = &mut self.sketch
            && !mode.cancel()
        {
            self.sketch = None;
        }
    }

    /// The plane of the sketch being drawn, for the grid to lie on.
    pub(crate) fn sketch_grid(&self) -> Option<shapeit_render::viewport::GridPlane> {
        use shapeit_render::glam::DVec3;
        let mode = self
            .sketch
            .as_ref()
            .filter(|_| self.settings.snap.show_grid)?;
        let plane = self.workspace.sketch_of(mode.step)?.plane;
        let at = |p| DVec3::from(plane.to_world(p));
        let zero = at([0.0, 0.0]);
        Some(shapeit_render::viewport::GridPlane {
            origin: zero.to_array(),
            u: (at([1.0, 0.0]) - zero).to_array(),
            v: (at([0.0, 1.0]) - zero).to_array(),
        })
    }

    /// Draws the sketch over the view and runs what it asks.
    pub(crate) fn sketch_frame(&mut self, ui: &mut egui::Ui, palette: &shapeit_ui_kit::Palette) {
        let Some(mode) = &mut self.sketch else {
            return;
        };
        let Some(sketch) = self.workspace.sketch_of(mode.step) else {
            // Undone, or deleted: nothing to draw on.
            self.sketch = None;
            return;
        };
        // Something chosen elsewhere (the list of objects, say) ends it.
        if !self.workspace.selection.is_empty() || !self.workspace.parts.is_empty() {
            self.sketch = None;
            return;
        }
        let Some(mode) = &mut self.sketch else {
            return;
        };
        mode.units = self.workspace.document().units;
        mode.snapping = self.settings.snap.clone();
        let Some((rect, response)) = self.viewport.last.clone() else {
            return;
        };
        let camera = self.viewport.camera;
        let project = mode.tool == crate::sketch_mode::Tool::Project;
        let (places, edges) = self
            .sketch_places
            .of(&self.workspace, &sketch.plane, project);
        let frame = crate::sketch_mode::Frame {
            camera: &camera,
            rect,
            sketch: &sketch,
            places,
            edges,
        };
        let actions = mode.show(ui, &response, frame, palette, &self.tr);
        // The edges of a tool just picked show at once.
        if project != (mode.tool == crate::sketch_mode::Tool::Project) {
            ui.ctx().request_repaint();
        }
        if mode.snapping != self.settings.snap {
            self.settings.snap = mode.snapping.clone();
            self.save_settings();
        }
        for action in actions {
            self.sketch_action(action);
        }
    }

    pub(crate) fn sketch_action(&mut self, action: crate::sketch_mode::SketchAction) {
        use crate::sketch_mode::SketchAction;
        match action {
            SketchAction::Exit => self.sketch = None,
            SketchAction::Outside(at) => self.leave_sketch_for(at),
            SketchAction::Tube => {
                if let Some(mode) = self.sketch.take() {
                    self.open_feature(crate::feature_card::Kind::Tube, mode.step, Vec::new(), None);
                }
            }
            SketchAction::Sweep {
                revolve,
                regions,
                axis,
            } => {
                let Some(mode) = self.sketch.take() else {
                    return;
                };
                self.open_feature(kind_of(revolve), mode.step, regions, axis);
            }
            SketchAction::Run(name, args) => {
                if self.refuse_read_only() {
                    return;
                }
                let outcome =
                    shapeit_document::commands::command(self.workspace.document(), name, &args);
                let label = self.tr.tr("cmd-sketch");
                let details = match outcome {
                    Ok(command) => {
                        let details = command.details.clone();
                        self.workspace
                            .change(&label, |d| shapeit_document::commands::apply(d, command));
                        Ok(details)
                    }
                    Err(e) => Err(e.message),
                };
                let language = self.tr.language();
                let Some(mode) = &mut self.sketch else {
                    return;
                };
                let sketch = match self.workspace.sketch_of(mode.step) {
                    Some(sketch) => sketch,
                    None => return,
                };
                match &details {
                    Ok(d) => mode.after(name, Ok(d), &sketch, language),
                    Err(m) => mode.after(name, Err(m), &sketch, language),
                }
                if name == "sketch.plane" && details.is_ok() {
                    self.face_plane(&sketch.plane);
                }
            }
        }
    }
}

/// Extrusion and revolution from the window.
impl ShapeItApp {
    /// Sweeps from the sketch being drawn (its chosen regions), or else the
    /// last sketch of the document, all its regions.
    pub(crate) fn start_sweep(&mut self, revolve: bool) {
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        if let Some(mode) = self.sketch.take() {
            let axis = mode.selected.iter().find(|id| id.starts_with('c')).cloned();
            self.open_feature(kind_of(revolve), mode.step, mode.regions.clone(), axis);
            return;
        }
        let last = self
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .find(|s| matches!(s.operation, Operation::Sketch { .. }) && !s.suppressed)
            .map(|s| s.id);
        match last {
            Some(step) => self.open_feature(kind_of(revolve), step, Vec::new(), None),
            None => self.notices.push(self.tr.tr("feature-needs-sketch")),
        }
    }

    /// A sweep along, or a loft through, other sketches: the profile is
    /// the sketch being edited or the last one.
    pub(crate) fn start_along(&mut self, loft: bool) {
        use crate::feature_card::Kind;
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let (profile, regions) = match self.sketch.take() {
            Some(mode) => (Some(mode.step), mode.regions.clone()),
            None => (
                self.workspace
                    .document()
                    .steps
                    .iter()
                    .rev()
                    .find(|s| match &s.operation {
                        Operation::Sketch { sketch } => {
                            !s.suppressed && !shapeit_sketch::regions::regions(sketch).is_empty()
                        }
                        _ => false,
                    })
                    .map(|s| s.id),
                Vec::new(),
            ),
        };
        let Some(profile) = profile else {
            self.notices.push(self.tr.tr("feature-needs-sketch"));
            return;
        };
        // A path may be any sketch; a section must be on a plane.
        let choices: Vec<shapeit_document::StepId> = self
            .workspace
            .document()
            .steps
            .iter()
            .filter(|s| s.id != profile && !s.suppressed)
            .filter(|s| match s.operation {
                Operation::Sketch { .. } if loft => true,
                _ => !loft && shapeit_document::features::path_of(&s.operation).is_some(),
            })
            .map(|s| s.id)
            .collect();
        let Some(&last) = choices.last() else {
            let notice = if loft {
                self.tr.tr("feature-needs-sections")
            } else {
                self.tr.tr("feature-needs-path")
            };
            self.notices.push(notice);
            return;
        };
        let kind = if loft {
            Kind::Loft {
                choices,
                sections: vec![last],
            }
        } else {
            Kind::Sweep {
                choices,
                path: last,
            }
        };
        self.open_feature(kind, profile, regions, None);
    }

    fn open_feature(
        &mut self,
        kind: crate::feature_card::Kind,
        sketch: shapeit_document::StepId,
        regions: Vec<[f64; 2]>,
        axis: Option<String>,
    ) {
        // An axis must be a line; other selected curves are not.
        let axis = axis.filter(|id| self.sketch_lines(sketch).contains(id));
        let mut card = crate::feature_card::FeatureCard::new(kind, sketch, regions.clone(), axis)
            .with_units(self.workspace.document().units)
            .recall(&self.settings.last);
        self.forget_needs();
        if card.kind == crate::feature_card::Kind::Tube {
            let units = self.workspace.document().units;
            card.distance = crate::units::length_text(20.0, units);
            card.head_size = crate::units::length_text(2.0, units);
            card.combine = shapeit_document::features::Combine::New;
            self.viewport
                .set_view(shapeit_render::camera::StandardView::Isometric);
        }
        if card.kind == crate::feature_card::Kind::Extrude
            && let Some(Operation::Sketch { sketch }) =
                self.workspace.document().step(sketch).map(|s| &s.operation)
        {
            let bodies = self
                .workspace
                .built
                .meshes
                .iter()
                // What is not seen is not cut unasked.
                .filter(|(id, _)| {
                    let looks = &self.workspace.document().looks;
                    !looks.get(id).is_some_and(|l| l.hidden) && !self.workspace.left_out(**id)
                })
                .map(|(id, m)| (*id, m.clone()))
                .collect();
            card.aim = Some(crate::sweep_aim::Aim::new(sketch.clone(), &regions, bodies));
            // Seen from above, the depth and its arrow would not show.
            self.viewport
                .set_view(shapeit_render::camera::StandardView::Isometric);
        }
        card.names = self.sketch_names();
        self.feature = Some(card);
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    /// Every sketch by the name the objects tree gives it.
    fn sketch_names(&self) -> std::collections::BTreeMap<shapeit_document::StepId, String> {
        self.workspace
            .document()
            .steps
            .iter()
            .filter(|s| {
                matches!(
                    s.operation,
                    Operation::Sketch { .. } | Operation::SpaceSketch { .. }
                )
            })
            .map(|s| (s.id, self.object_name(s.id)))
            .collect()
    }

    /// The lines of sketch `step`, by id.
    fn sketch_lines(&self, step: shapeit_document::StepId) -> Vec<String> {
        match self.workspace.document().step(step).map(|s| &s.operation) {
            Some(Operation::Sketch { sketch }) => sketch
                .curves
                .iter()
                .filter(|c| matches!(c.geometry, shapeit_sketch::Geometry::Line { .. }))
                .map(|c| c.id.to_string())
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn feature_action(&mut self, action: crate::feature_card::CardAction) {
        use crate::feature_card::CardAction;
        let Some(card) = &mut self.feature else {
            return;
        };
        match action {
            CardAction::Apply => {
                // The same thread on the faces like it, in the same change.
                if card.step.is_some() && card.all_like {
                    let (name, args) = card.command();
                    let document = self.workspace.document();
                    let more: Vec<_> = card
                        .like
                        .iter()
                        .filter_map(|face| {
                            let mut args = args.clone();
                            args["face"] = serde_json::json!(face);
                            shapeit_document::commands::command(document, name, &args).ok()
                        })
                        .collect();
                    self.workspace.amend(|d| {
                        for command in more {
                            shapeit_document::commands::apply(d, command);
                        }
                    });
                }
                // The further copies, in the same change.
                if card.step.is_some() {
                    let mut copies = card.more_copies();
                    let others: Vec<_> = copies
                        .iter()
                        .flat_map(|args| {
                            card.also.iter().map(move |(body, _)| {
                                let mut args = args.clone();
                                args["body"] = serde_json::json!(format!("b{}", body.0));
                                args
                            })
                        })
                        .collect();
                    copies.extend(others);
                    if !copies.is_empty() {
                        self.workspace.amend(|d| {
                            for args in copies {
                                if let Ok(command) =
                                    shapeit_document::commands::command(d, "model.copy", &args)
                                {
                                    shapeit_document::commands::apply(d, command);
                                }
                            }
                        });
                    }
                }
                if card.step.is_some() && !card.distance.is_empty() {
                    let name = card.kind.label_key().to_owned();
                    self.settings.last.insert(name, card.distance.clone());
                    self.save_settings();
                }
                self.feature = None;
            }
            CardAction::Cancel => {
                if card.step.is_some() {
                    self.workspace.undo();
                }
                self.feature = None;
            }
            CardAction::Changed => {
                // A scale by one changes nothing: no step is kept for it.
                let factor = card.factor.trim().replace(',', ".").parse::<f64>();
                if matches!(card.kind, crate::feature_card::Kind::Scale { .. }) && factor == Ok(1.0)
                {
                    card.error = None;
                    let made = card.step.take().is_some();
                    for (_, step) in &mut card.also {
                        *step = None;
                    }
                    if made {
                        self.workspace.undo();
                    }
                    return;
                }
                let (name, mut args) = card.command();
                // Auto cuts the body the extrusion goes into, whatever
                // plane the sketch is on.
                card.cuts = None;
                if let Some(offset) = card.offset_mm()
                    && let Some(aim) = &mut card.aim
                {
                    aim.set_offset(offset);
                }
                if card.combine == shapeit_document::features::Combine::Auto
                    && let Some(aim) = &card.aim
                    && let Some(reach) = card.reach()
                    && let Some(body) = aim.target(reach)
                {
                    card.cuts = Some(body);
                    args["combine"] = serde_json::json!("cut");
                    args["target"] = serde_json::json!(format!("b{}", body.0));
                }
                // Asked to join or cut from a plane that is on no body: the
                // body is the one in the way, or the one touched.
                let mut no_target = false;
                card.with = None;
                let mut with = Vec::new();
                if matches!(
                    card.combine,
                    shapeit_document::features::Combine::Join
                        | shapeit_document::features::Combine::Cut
                        | shapeit_document::features::Combine::Intersect
                ) && let Some(aim) = &card.aim
                    && aim.free()
                    && let Some(reach) = card.reach()
                {
                    let join = card.combine == shapeit_document::features::Combine::Join;
                    let mut near = aim.around(reach);
                    let chosen = card.chosen_with.filter(|b| near.contains(b));
                    match chosen.or_else(|| aim.neighbour(reach, join)) {
                        Some(body) => {
                            args["target"] = serde_json::json!(format!("b{}", body.0));
                            card.with = Some(body);
                            if !near.contains(&body) {
                                near.push(body);
                            }
                            with = near;
                        }
                        None => no_target = true,
                    }
                }
                let label = self.tr.tr(card.kind.label_key());
                let with = with.into_iter().map(|b| (b, self.object_name(b)));
                let with: Vec<_> = with.collect();
                if let Some(card) = &mut self.feature {
                    card.with_any = with;
                }
                let Some(card) = &mut self.feature else {
                    return;
                };
                let document = self.workspace.document();
                let build = |args: &serde_json::Value| {
                    shapeit_document::commands::command(document, name, args)
                };
                // The same for each of the other bodies picked.
                // A move or a turn is one step for all of them.
                let moved = matches!(
                    card.kind,
                    crate::feature_card::Kind::Move { .. }
                        | crate::feature_card::Kind::Rotate { .. }
                );
                let others = card
                    .also
                    .iter()
                    .filter(|_| !moved)
                    .map(|(body, _)| {
                        let mut args = args.clone();
                        args["body"] = serde_json::json!(format!("b{}", body.0));
                        build(&args)
                    })
                    .collect::<Result<Vec<_>, _>>();
                match build(&args).and_then(|first| Ok((first, others?))) {
                    Err(e) => {
                        // The preview of the choice before would look like
                        // the result of this one.
                        if no_target && card.step.take().is_some() {
                            for (_, step) in &mut card.also {
                                *step = None;
                            }
                            self.workspace.undo();
                        }
                        card.error = Some(if no_target {
                            self.tr.tr("feature-needs-target")
                        } else if e.code == "no_region" {
                            self.tr.tr("feature-no-region")
                        } else {
                            e.message
                        });
                    }
                    Ok((command, others)) => {
                        card.error = None;
                        // All the steps are one change to undo.
                        match card.step {
                            None => {
                                let also = &mut card.also;
                                let step = self.workspace.change(&label, |d| {
                                    let step = shapeit_document::commands::apply(d, command);
                                    for (other, (_, step)) in others.into_iter().zip(also) {
                                        *step = Some(shapeit_document::commands::apply(d, other));
                                    }
                                    step
                                });
                                card.step = Some(step);
                            }
                            Some(step) => {
                                let also = &card.also;
                                self.workspace.amend(|d| {
                                    d.replace(step, command.operation);
                                    for (other, (_, step)) in others.into_iter().zip(also) {
                                        if let Some(step) = step {
                                            d.replace(*step, other.operation);
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    /// Marks the threads that are only noted: two helices round the face,
    /// and the size beside the end.
    /// Which noted threads nothing stands in front of. Looking through every
    /// triangle is slow on a big model, so it is done when the view has come
    /// to rest; while it turns, the last answer serves.
    fn see_threads(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        use shapeit_render::glam::DVec3;
        let (width, height) = (f64::from(rect.width()), f64::from(rect.height()));
        let view = self
            .viewport
            .camera
            .view_projection(width / height.max(1.0));
        let shown = self.workspace.document();
        let shapes: Vec<(usize, usize)> = self
            .workspace
            .built
            .meshes
            .iter()
            .filter(|(id, _)| {
                !shown.looks.get(id).is_some_and(|l| l.hidden) && !self.workspace.left_out(**id)
            })
            .map(|(_, mesh)| (mesh.positions.as_ptr() as usize, mesh.positions.len()))
            .collect();
        let moving = self.thread_seen.last != Some(view);
        self.thread_seen.last = Some(view);
        let threads = &self.workspace.built.threads;
        let known =
            self.thread_seen.shapes == shapes && self.thread_seen.seen.len() == threads.len();
        if known && self.thread_seen.view == Some(view) {
            return;
        }
        if known && moving {
            ctx.request_repaint();
            return;
        }
        let slack = self
            .workspace
            .bounds()
            .map_or(0.01, |(lo, hi)| (hi - lo).length() * 0.002);
        let clear = |p: DVec3| {
            let Some(at) = self.viewport.camera.project(p, width, height) else {
                return false;
            };
            let (origin, way) = self.viewport.camera.ray(at, width, height);
            self.workspace
                .hit(origin, way)
                .is_none_or(|(distance, _, _)| (p - origin).dot(way) <= distance + slack)
        };
        let seen = threads
            .iter()
            .map(|noted| {
                let place = noted.place;
                let axis = DVec3::from(place.axis).normalize_or_zero();
                let base = DVec3::from(place.base);
                let middle = base + axis * (place.length / 2.0);
                // The side of a shaft that faces the eye.
                let (_, way) = self.viewport.camera.ray(Default::default(), width, height);
                let side = (axis * way.dot(axis) - way).normalize_or_zero();
                clear(base)
                    || clear(base + axis * place.length)
                    || (!place.internal && clear(middle + side * (noted.diameter / 2.0)))
            })
            .collect();
        self.thread_seen = ThreadSeen {
            view: Some(view),
            last: Some(view),
            shapes,
            seen,
        };
    }

    fn thread_marks(&self, ui: &egui::Ui, rect: egui::Rect, palette: &shapeit_ui_kit::Palette) {
        use shapeit_render::glam::DVec3;
        let document = self.workspace.document();
        let painter = ui.painter_at(rect);
        let screen = |p: DVec3| {
            self.viewport
                .camera
                .project(p, f64::from(rect.width()), f64::from(rect.height()))
                .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        // Only on what is picked: on every body at once they bury the part.
        let picked = |body: StepId| {
            self.workspace.selection.contains(&body)
                || self.workspace.parts.iter().any(|(b, _)| *b == body)
        };
        for (k, noted) in self.workspace.built.threads.iter().enumerate() {
            if !picked(noted.body) || self.thread_seen.seen.get(k) != Some(&true) {
                continue;
            }
            let hidden = document.looks.get(&noted.body).is_some_and(|l| l.hidden);
            if hidden || self.workspace.left_out(noted.body) {
                continue;
            }
            let place = noted.place;
            let axis = DVec3::from(place.axis).normalize_or_zero();
            let side = axis.any_orthonormal_vector();
            let other = axis.cross(side);
            // Just off the face, towards where the turns would go.
            let radius = if place.internal {
                noted.diameter / 2.0
            } else {
                noted.diameter / 2.0 - 0.6134 * noted.pitch
            };
            let turns = (place.length / noted.pitch).min(200.0);
            let steps = (turns * 24.0).ceil().max(2.0) as usize;
            let stroke = egui::Stroke::new(1.0, palette.accent);
            // What the section has taken away takes its mark with it: the
            // line breaks there.
            let kept = |p: DVec3| self.workspace.section.is_none_or(|cut| !cut.hides(p));
            let mut run: Vec<egui::Pos2> = Vec::new();
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let angle = t * turns * std::f64::consts::TAU;
                let p = DVec3::from(place.base)
                    + axis * (t * place.length)
                    + (side * angle.cos() + other * angle.sin()) * radius;
                if let Some(at) = screen(p).filter(|_| kept(p)) {
                    run.push(at);
                } else if !run.is_empty() {
                    painter.add(egui::Shape::line(std::mem::take(&mut run), stroke));
                }
            }
            painter.add(egui::Shape::line(run, stroke));
            let end = DVec3::from(place.base) + axis * place.length;
            if let Some(at) = screen(end).filter(|_| kept(end)) {
                painter.text(
                    at,
                    egui::Align2::LEFT_BOTTOM,
                    format!("M{}×{}", noted.diameter, noted.pitch),
                    egui::FontId::proportional(12.0),
                    palette.accent,
                );
            }
        }
    }

    /// The curves the open card can follow, drawn to be clicked.
    fn path_curves(&mut self) {
        use crate::feature_card::Kind;
        use crate::viewport::CurvePick;
        self.viewport.path_picks.clear();
        let Some(card) = &self.feature else {
            return;
        };
        if card.kind == Kind::Revolve {
            let step = self.workspace.document().step(card.sketch);
            if let Some(Operation::Sketch { sketch }) = step.map(|s| &s.operation) {
                self.viewport.path_picks = sketch
                    .curves
                    .iter()
                    .filter_map(|c| {
                        let shapeit_sketch::Geometry::Line { a, b } = &c.geometry else {
                            return None;
                        };
                        let line = [*a, *b].map(|p| sketch.plane.to_world(sketch.at(p)));
                        let id = c.id.to_string();
                        let chosen = id == card.axis;
                        Some((CurvePick::Axis(id), line.to_vec(), chosen))
                    })
                    .collect();
            }
            return;
        }
        let (choices, chosen) = match (&card.kind, card.along) {
            (Kind::Sweep { choices, path }, _) => (choices, *path),
            (Kind::Pattern { .. }, Some(along)) => (&card.paths, along),
            _ => return,
        };
        let document = self.workspace.document();
        self.viewport.path_picks = choices
            .iter()
            .filter_map(|&id| {
                let line = shapeit_document::features::path_of(&document.step(id)?.operation)?;
                Some((CurvePick::Path(id), line, id == chosen))
            })
            .collect();
    }

    /// The open card takes the curve clicked in the view.
    pub(crate) fn pick_curve(&mut self, pick: crate::viewport::CurvePick) {
        use crate::feature_card::Kind;
        use crate::viewport::CurvePick;
        let Some(card) = &mut self.feature else {
            return;
        };
        match (&mut card.kind, pick) {
            (Kind::Sweep { path, .. }, CurvePick::Path(step)) => *path = step,
            (Kind::Pattern { .. }, CurvePick::Path(step)) => card.along = Some(step),
            (Kind::Revolve, CurvePick::Axis(line)) => card.axis = line,
            _ => return,
        }
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    /// The arrow that pulls an open extrusion, and the outline of what it
    /// sweeps.
    fn extrude_arrow(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        palette: &shapeit_ui_kit::Palette,
    ) {
        self.viewport.card_handles.clear();
        // A hole or a shell is not a moment to move the whole body.
        self.viewport.body_held = matches!(
            self.feature.as_ref().map(|c| &c.kind),
            Some(crate::feature_card::Kind::Hole { .. } | crate::feature_card::Kind::Shell { .. })
        ) || self
            .feature
            .as_ref()
            .is_some_and(|c| c.picking != crate::feature_card::Picking::Nothing);
        let Some(card) = &self.feature else {
            return;
        };
        let Some(aim) = &card.aim else {
            return;
        };
        let Some(crate::sweep_aim::Reach::One(depth) | crate::sweep_aim::Reach::Symmetric(depth)) =
            card.reach()
        else {
            return;
        };
        let colour =
            if card.cuts.is_some() || card.combine == shapeit_document::features::Combine::Cut {
                ui.visuals().warn_fg_color
            } else {
                palette.accent
            };
        aim.draw(
            &ui.painter_at(rect),
            rect,
            &self.viewport.camera,
            depth,
            egui::Stroke::new(1.5, colour),
        );
        // While it is held, the arrow moves from where it was taken.
        let start = match self.grip {
            Some(crate::handles::Grip::Depth { start }) => start,
            _ => depth,
        };
        self.viewport.card_handles.push(crate::handles::Handle {
            grip: crate::handles::Grip::Depth { start },
            origin: aim.at(aim.middle, start),
            direction: aim.normal(),
            tint: 3,
            ring: false,
            turned: 0.0,
        });
    }

    /// The arrows of a pattern or a mirror card, at the middle of the body:
    /// pull one for the way and the spacing, or for the number of copies.
    fn copy_arrows(&mut self) {
        use crate::handles::{Grip, Handle};
        use shapeit_render::glam::DVec3;
        let Some(card) = &self.feature else {
            return;
        };
        let Some(anchor) = card.anchor.map(DVec3::from) else {
            return;
        };
        let (body, mirror) = match card.kind {
            crate::feature_card::Kind::Pattern { body }
                if !card.circular && card.along.is_none() =>
            {
                (body, false)
            }
            crate::feature_card::Kind::Mirror { body } => (body, true),
            _ => return,
        };
        let units = self.workspace.document().units;
        let spacing = shapeit_numbers::evaluate_plain(&card.distance)
            .map_or(0.0, |v| v * units.millimetres());
        let count = shapeit_numbers::evaluate_plain(&card.count).unwrap_or(2.0);
        for axis in 0..3 {
            let mut direction = DVec3::ZERO;
            direction[axis] = 1.0;
            let chosen = axis == card.world_axis;
            let handle = |grip, origin| Handle {
                grip,
                origin,
                direction,
                tint: axis,
                ring: false,
                turned: 0.0,
            };
            if mirror {
                let grip = Grip::Mirror { body, axis };
                self.viewport.card_handles.push(handle(grip, anchor));
                continue;
            }
            // While it is held, an arrow moves from where it was taken.
            let start = match self.grip {
                Some(Grip::Spacing { axis: a, start, .. }) if a == axis => start,
                _ if chosen => spacing,
                _ => 0.0,
            };
            let grip = Grip::Spacing { body, axis, start };
            self.viewport
                .card_handles
                .push(handle(grip, anchor + direction * start));
            if chosen && spacing != 0.0 {
                let (step, start) = match self.grip {
                    Some(Grip::Count { spacing, start, .. }) => (spacing, start),
                    _ => (spacing, count),
                };
                let grip = Grip::Count {
                    body,
                    axis,
                    spacing: step,
                    start,
                };
                self.viewport
                    .card_handles
                    .push(handle(grip, anchor + direction * (step * start)));
            }
        }
    }

    /// What an arrow of an open card sets after a drag of `moved`.
    fn drag_copies(&mut self, grip: &crate::handles::Grip, moved: f64) {
        use crate::handles::Grip;
        let units = self.workspace.document().units;
        let Some(card) = &mut self.feature else {
            return;
        };
        let (changed, ready) = match *grip {
            Grip::Spacing { start, .. } => {
                let text = crate::units::length_text(start + moved, units);
                let changed = card.distance != text;
                card.distance = text;
                (changed, start + moved != 0.0)
            }
            Grip::Count { spacing, start, .. } => {
                let n = (start + moved / spacing).round().clamp(2.0, 100.0);
                let text = format!("{n}");
                let changed = card.count != text;
                card.count = text;
                (changed, true)
            }
            _ => return,
        };
        if (changed || self.grip_pending) && ready {
            if self.workspace.busy() {
                self.grip_pending = true;
            } else {
                self.grip_pending = false;
                self.feature_action(crate::feature_card::CardAction::Changed);
            }
        }
    }

    pub(crate) fn feature_frame(&mut self, ui: &mut egui::Ui, palette: &shapeit_ui_kit::Palette) {
        // A click elsewhere can take the body away, or put a card where the
        // panel was, before the field is seen to be left.
        let typing_there = self
            .naming_field
            .is_some_and(|field| ui.ctx().memory(|m| m.has_focus(field)));
        if let Some((typing, _)) = &self.naming
            && (!typing_there || self.workspace.selection.as_slice() != [*typing])
        {
            self.take_name();
        }
        if let Some((rect, _)) = self.viewport.last.clone() {
            if self.sketch.is_none() {
                self.see_threads(ui.ctx(), rect);
                self.thread_marks(ui, rect, palette);
            }
            self.extrude_arrow(ui, rect, palette);
            self.path_curves();
            self.copy_arrows();
            self.draw_openings(ui, rect, palette);
        }
        if self.feature.is_none() {
            return;
        }
        if self.grip_closing && !self.workspace.busy() {
            self.grip_closing = false;
            let refused = self.feature.as_ref().is_some_and(|c| c.error.is_some());
            if self.card_error().is_none() && !refused {
                self.feature_action(crate::feature_card::CardAction::Apply);
            }
        }
    }

    /// Whether there is anything for the properties panel to show.
    pub(crate) fn has_properties(&self) -> bool {
        self.feature.is_some()
            || (self.sketch.is_none()
                && (!self.workspace.selection.is_empty() || !self.workspace.parts.is_empty()))
    }

    /// The open tool's values, or else what is selected.
    pub(crate) fn properties_panel(
        &mut self,
        ui: &mut egui::Ui,
        palette: &shapeit_ui_kit::Palette,
    ) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !self.editing_step() && !self.has_properties() {
                    ui.weak(self.tr.tr("properties-empty"));
                } else if self.feature.is_some() {
                    self.feature_panel(ui, palette);
                } else if self.edited.is_some() {
                    self.step_panel(ui);
                } else {
                    self.selection_panel(ui);
                }
            });
    }

    fn feature_panel(&mut self, ui: &mut egui::Ui, palette: &shapeit_ui_kit::Palette) {
        let Some(card) = &self.feature else {
            return;
        };
        let lines = self.sketch_lines(card.sketch);
        // What the rebuild says about the step, unless the values are wrong.
        let built_error = self.card_error();
        let left_sharp = self.workspace.left_sharp();
        let tr = &self.tr;
        let Some(card) = &mut self.feature else {
            return;
        };
        let refused = card.error.clone();
        card.error = refused.clone().or(built_error);
        card.left_sharp = left_sharp;
        let action = card.show(ui, palette, tr, &lines);
        if refused.is_none()
            && let Some(card) = &mut self.feature
        {
            // A build error is shown, not kept: the next rebuild may clear it.
            card.error = None;
        }
        if let Some(action) = action {
            self.feature_action(action);
        }
    }

    /// Why the rebuild refused the open card's step.
    fn card_error(&self) -> Option<String> {
        let step = self.feature.as_ref()?.step?;
        self.workspace
            .built
            .errors
            .iter()
            .find(|(id, _)| *id == step)
            .map(|(_, e)| {
                format!(
                    "{} {}",
                    self.tr.tr(e.kind.message_key()),
                    self.tr.tr(e.kind.hint_key())
                )
            })
    }
}

fn kind_of(revolve: bool) -> crate::feature_card::Kind {
    if revolve {
        crate::feature_card::Kind::Revolve
    } else {
        crate::feature_card::Kind::Extrude
    }
}

/// Fillets and chamfers of the selected edges.
impl ShapeItApp {
    pub(crate) fn start_fillet(&mut self, chamfer: bool) {
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let Some(body) = self.workspace.parts.iter().find_map(|(b, p)| {
            matches!(p, shapeit_document::commands::Part::Edge(_)).then_some(*b)
        }) else {
            self.notices.push(self.tr.tr("feature-needs-edges"));
            return;
        };
        let Some(mesh) = self.workspace.built.meshes.get(&body) else {
            return;
        };
        // Each edge by the point halfway along it.
        let edges: Vec<[f64; 3]> = self
            .workspace
            .parts
            .iter()
            .filter(|(b, _)| *b == body)
            .filter_map(|(_, p)| match p {
                shapeit_document::commands::Part::Edge(k) => crate::picking::edge_middle(mesh, *k),
                _ => None,
            })
            .collect();
        // The shortest chosen edge: a size remembered from a larger part
        // must not eat this one.
        let shortest = self
            .workspace
            .parts
            .iter()
            .filter(|(b, _)| *b == body)
            .filter_map(|(_, p)| match p {
                shapeit_document::commands::Part::Edge(k) => crate::picking::edge_length(mesh, *k),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min);
        let kind = if chamfer {
            crate::feature_card::Kind::Chamfer { body, edges }
        } else {
            crate::feature_card::Kind::Fillet { body, edges }
        };
        let units = self.workspace.document().units;
        let fresh = crate::feature_card::FeatureCard::new(
            kind,
            shapeit_document::StepId(0),
            Vec::new(),
            None,
        )
        .with_units(units);
        let usual = fresh.distance.clone();
        let mut card = fresh.recall(&self.settings.last);
        let remembered = shapeit_numbers::evaluate_plain(&card.distance);
        if remembered.is_ok_and(|n| n * units.millimetres() > shortest / 8.0) {
            card.distance = usual;
        }
        self.feature = Some(card);
        self.feature_action(crate::feature_card::CardAction::Changed);
    }
}

/// Shells, mirrors and patterns of the selected body.
impl ShapeItApp {
    /// A card that opens answers what a command asked for before it: "select
    /// a flat face" has nothing left to say.
    fn forget_needs(&mut self) {
        let asked = [
            "feature-needs-flat-face",
            "feature-needs-path",
            "feature-needs-sections",
        ]
        .map(|k| self.tr.tr(k));
        self.notices.retain(|n| !asked.contains(n));
    }

    fn open_body_card(
        &mut self,
        kind: crate::feature_card::Kind,
        also: &[shapeit_document::StepId],
    ) {
        let mut card = crate::feature_card::FeatureCard::new(
            kind,
            shapeit_document::StepId(0),
            Vec::new(),
            None,
        )
        .with_units(self.workspace.document().units)
        .recall(&self.settings.last);
        card.also = also.iter().map(|&b| (b, None)).collect();
        self.forget_needs();
        self.feature = Some(card);
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    /// The one body selected, or a notice.
    pub(crate) fn one_body(&mut self) -> Option<shapeit_document::StepId> {
        let picked = self.workspace.selection.to_vec();
        match picked.as_slice() {
            [one] => Some(*one),
            _ => {
                self.notices.push(self.tr.tr("feature-needs-body"));
                None
            }
        }
    }

    /// Selects the next face (or with `back` the one before) of the body
    /// selected or whose part is selected; the first face if none is.
    pub(crate) fn step_face(&mut self, back: bool) {
        use shapeit_document::commands::Part;
        let body = self.workspace.parts.first().map(|(b, _)| *b).or(
            match self.workspace.selection.as_slice() {
                [one] => Some(*one),
                _ => None,
            },
        );
        let Some(body) = body else { return };
        let Some(roots) = self
            .workspace
            .built
            .meshes
            .get(&body)
            .map(|m| m.face_roots().collect::<Vec<_>>())
        else {
            return;
        };
        let count = roots.len();
        if count == 0 {
            return;
        }
        let now = self.workspace.parts.iter().find_map(|(b, p)| match p {
            Part::Face(k) if *b == body => Some(*k),
            _ => None,
        });
        let at = now.and_then(|k| roots.iter().position(|r| *r == k));
        let next = roots[match (at, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(k), false) => (k + 1) % count,
            (Some(k), true) => (k + count - 1) % count,
        }];
        self.workspace
            .pick_part(Some((body, Part::Face(next))), false);
    }

    /// The bodies selected moved along X, 10 mm to start.
    /// The key of moving, turning or scaling for the one body selected:
    /// its handles come up with nothing changed yet, and the same key puts
    /// them away. False for what needs the card (several bodies).
    pub(crate) fn manipulator_key(&mut self, id: CommandId) -> bool {
        use crate::feature_card::Kind;
        let Some(body) = crate::handles::body_of_selection(&self.workspace) else {
            return false;
        };
        if self.refuse_read_only() {
            return true;
        }
        if self.selection_is_fixed() {
            let text = self.tr.tr("object-is-fixed");
            self.notices.push(text);
            return true;
        }
        let held = self.viewport.body_tool == Some((id, body));
        // A card of one of the three is set aside; any other stays.
        match self.feature.as_ref().map(|card| &card.kind) {
            None => {}
            Some(Kind::Move { .. } | Kind::Rotate { .. } | Kind::Scale { .. }) => {
                self.feature_action(crate::feature_card::CardAction::Cancel);
            }
            Some(_) => return true,
        }
        // Asking for a manipulator turns it on.
        if !self.settings.manipulator {
            self.settings.manipulator = true;
            self.save_settings();
            self.viewport.body_tool = Some((id, body));
        } else {
            self.viewport.body_tool = (!held).then_some((id, body));
        }
        true
    }

    /// Where the body of a manipulator's grip is drawn after a drag of
    /// `value`: millimetres, or degrees for a ring. `None` for other grips.
    fn drawn_move(
        &self,
        grip: &crate::handles::Grip,
        value: f64,
    ) -> Option<(StepId, std::sync::Arc<shapeit_core::Mesh>, DMat4)> {
        use crate::handles::Grip;
        let about = |centre: [f64; 3], change: DMat4| {
            let c = DVec3::from(centre);
            DMat4::from_translation(c) * change * DMat4::from_translation(-c)
        };
        let (body, matrix) = match grip {
            Grip::Move { body, axis } => {
                let by = DVec3::AXES[(*axis).min(2)] * value;
                (*body, DMat4::from_translation(by))
            }
            Grip::Rotate { body, axis, centre } => {
                let turn = DMat4::from_axis_angle(DVec3::AXES[(*axis).min(2)], value.to_radians());
                (*body, about(*centre, turn))
            }
            Grip::Scale {
                body, centre, axes, ..
            } => {
                let factor = grip.factor(value)?;
                let by = axes.map(|on| if on { factor } else { 1.0 });
                (*body, about(*centre, DMat4::from_scale(DVec3::from(by))))
            }
            _ => return None,
        };
        // Copies kept as their original are not drawn along: they follow
        // when the model is made.
        let mesh = self.workspace.built.meshes.get(&body)?.clone();
        Some((body, mesh, matrix))
    }

    /// Takes the handles of moving, turning or scaling in hand for the
    /// body selected.
    fn hold_tool(&mut self, id: CommandId) {
        if matches!(
            id,
            CommandId::MoveBody | CommandId::RotateBody | CommandId::Scale
        ) && let Some(body) = crate::handles::body_of_selection(&self.workspace)
        {
            self.viewport.body_tool = Some((id, body));
        }
    }

    pub(crate) fn start_move(&mut self) {
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let picked = self.workspace.selection.to_vec();
        let Some((&body, also)) = picked.split_first() else {
            self.notices.push(self.tr.tr("feature-needs-body"));
            return;
        };
        self.open_body_card(crate::feature_card::Kind::Move { body, axis: 0 }, also);
        if let Some(card) = &mut self.feature {
            let units = self.workspace.document().units;
            card.distance = crate::units::length_text(10.0, units);
        }
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    /// A push or pull of the one flat face selected, 5 mm out to start.
    pub(crate) fn start_push_pull(&mut self) {
        use shapeit_core::measure::{FaceShape, Measure};
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let face = self.workspace.parts.iter().find_map(|&(body, part)| {
            match self.workspace.measure(body, part)?.measure {
                Measure::Face {
                    shape: FaceShape::Plane { .. },
                    at,
                    ..
                } => Some((body, at)),
                _ => None,
            }
        });
        let Some((body, at)) = face else {
            self.notices.push(self.tr.tr("feature-needs-flat-face"));
            return;
        };
        self.open_body_card(crate::feature_card::Kind::PushPull { body, at }, &[]);
        if let Some(card) = &mut self.feature {
            let units = self.workspace.document().units;
            card.distance = crate::units::length_text(5.0, units);
        }
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    /// Offset, delete or draft of the faces selected on one body.
    pub(crate) fn start_faces(&mut self, id: CommandId) {
        use crate::feature_card::Kind;
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let picked: Vec<(StepId, [f64; 3])> = self
            .workspace
            .parts
            .iter()
            .filter_map(|&(b, p)| match p {
                shapeit_document::commands::Part::Face(k) => {
                    let mesh = self.workspace.built.meshes.get(&b)?;
                    Some((b, crate::picking::face_point(mesh, k)?))
                }
                _ => None,
            })
            .collect();
        let Some(&(body, _)) = picked.first() else {
            self.notices.push(self.tr.tr("feature-needs-face"));
            return;
        };
        let faces: Vec<[f64; 3]> = picked
            .iter()
            .filter(|(b, _)| *b == body)
            .map(|(_, p)| *p)
            .collect();
        let kind = match id {
            CommandId::OffsetFaces => Kind::OffsetFaces { body, faces },
            CommandId::DeleteFaces => Kind::DeleteFaces { body, faces },
            CommandId::MoveHole => Kind::MoveHole {
                body,
                face: faces.first().copied().unwrap_or_default(),
            },
            _ => Kind::Draft { body, faces },
        };
        self.open_body_card(kind, &[]);
        if let Some(card) = &mut self.feature
            && matches!(card.kind, Kind::Draft { .. })
        {
            card.world_axis = 2;
            self.feature_action(crate::feature_card::CardAction::Changed);
        }
    }

    pub(crate) fn start_shell(&mut self) {
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let Some(body) = self.one_body() else {
            return;
        };
        let faces = self
            .workspace
            .built
            .meshes
            .get(&body)
            .map(|mesh| {
                self.workspace
                    .parts
                    .iter()
                    .filter(|(b, _)| *b == body)
                    .filter_map(|(_, p)| match p {
                        shapeit_document::commands::Part::Face(k) => {
                            crate::picking::face_point(mesh, *k)
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The body as it is now: the card's own preview changes it.
        let before = self.workspace.built.meshes.get(&body).cloned();
        self.open_body_card(crate::feature_card::Kind::Shell { body, faces }, &[]);
        if let Some(card) = &mut self.feature {
            card.openings = before.map(crate::shell_ui::Openings::new);
        }
    }

    /// A hole at the middle of the selected flat face.
    pub(crate) fn start_hole(&mut self) {
        use shapeit_core::measure::{FaceShape, Measure};
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let face = self.workspace.parts.iter().find_map(|&(body, part)| {
            let shapeit_document::commands::Part::Face(_) = part else {
                return None;
            };
            match self.workspace.measure(body, part)?.measure {
                Measure::Face {
                    shape: FaceShape::Plane { normal, .. },
                    at,
                    ..
                } => Some((body, at, normal)),
                _ => None,
            }
        });
        let Some((body, at, normal)) = face else {
            self.notices.push(self.tr.tr("feature-needs-flat-face"));
            return;
        };
        self.open_body_card(crate::feature_card::Kind::Hole { body, at }, &[]);
        if let Some(card) = &mut self.feature {
            card.place_on_face(normal);
        }
    }

    /// A thread on the picked round face, sized from the face.
    pub(crate) fn start_thread(&mut self) {
        use shapeit_core::measure::{FaceShape, Measure};
        use shapeit_document::commands::Part;
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let found = self.workspace.parts.iter().find_map(|&(body, part)| {
            let Part::Face(k) = part else {
                return None;
            };
            let Measure::Face {
                shape: FaceShape::Cylinder { radius, height, .. },
                ..
            } = self.workspace.measure(body, part)?.measure
            else {
                return None;
            };
            let mesh = self.workspace.built.meshes.get(&body)?;
            Some((
                body,
                crate::picking::face_point(mesh, k)?,
                (2.0 * radius, height),
            ))
        });
        let Some((body, face, (across, deep))) = found else {
            // Nothing to thread yet: the next click on a round face is it.
            if self.thread_waits.is_none() {
                self.viewport.placing = None;
                self.ruler = false;
                self.thread_waits = Some(self.workspace.filter);
                self.workspace.filter = crate::picking::Filter::Faces;
            }
            return;
        };
        self.stop_waiting_for_thread();
        let size = self
            .workspace
            .built
            .bodies
            .get(&body)
            .map_or((across, 1.0), |solid| {
                match self.workspace.built.meshes.get(&body) {
                    Some(mesh) => crate::feature_card::thread_for(solid, mesh, face, across),
                    None => (across, 1.0),
                }
            });
        // The other faces as wide and as deep as this one: the rest of a ring
        // or a row of holes.
        // Those that have a thread already are left out: it would be cut twice.
        let threaded = shapeit_document::threads::threaded(self.workspace.document(), body);
        let mut like = Vec::new();
        if let Some(mesh) = self.workspace.built.meshes.get(&body) {
            // A body that is a mesh is measured from it right here: a
            // thread of its own for each face held the window for seconds.
            let exact = self
                .workspace
                .built
                .bodies
                .get(&body)
                .is_some_and(shapeit_core::Body::is_exact);
            let picked = self.workspace.parts.iter().find_map(|&(b, p)| match p {
                Part::Face(k) if b == body => Some(k),
                _ => None,
            });
            for k in mesh.face_roots() {
                if Some(k) == picked || !crate::picking::may_be_wall(mesh, k, across, deep) {
                    continue;
                }
                let measure = if exact {
                    self.workspace
                        .measure(body, Part::Face(k))
                        .map(|m| m.measure)
                } else {
                    shapeit_core::measure::measure_mesh(
                        mesh,
                        shapeit_core::measure::Element::Face(k),
                    )
                };
                let same = matches!(
                    measure,
                    Some(Measure::Face {
                        shape: FaceShape::Cylinder { base, axis, radius, height },
                        ..
                    }) if (2.0 * radius - across).abs() < 0.01
                        && (height - deep).abs() < 0.01
                        && !threaded.iter().any(|p| on_wall(*p, base, axis, radius, height))
                );
                if same && let Some(at) = crate::picking::face_point(mesh, k) {
                    like.push(at);
                }
            }
        }
        // Several faces picked by hand: exactly those get the thread.
        let picked: Vec<[f64; 3]> = self
            .workspace
            .built
            .meshes
            .get(&body)
            .map(|mesh| {
                self.workspace
                    .parts
                    .iter()
                    .filter_map(|&(b, p)| match p {
                        Part::Face(k) if b == body => crate::picking::face_point(mesh, k),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let chosen = picked.len() > 1;
        if chosen {
            like = picked.into_iter().filter(|p| *p != face).collect();
        }
        let hole = self.workspace.built.bodies.get(&body).and_then(|solid| {
            let mesh = self.workspace.built.meshes.get(&body)?;
            let wall = solid.round_wall_on(mesh, face, 0.5)?;
            wall.takes(size.0, size.1).then_some(wall.internal)
        });
        self.open_body_card(crate::feature_card::Kind::Thread { body, face }, &[]);
        if let Some(card) = &mut self.feature {
            card.round = hole.map(|hole| (across, hole));
            card.set_thread(size);
            card.like = like;
            card.all_like = chosen;
        }
        self.feature_action(crate::feature_card::CardAction::Changed);
    }

    pub(crate) fn start_copies(&mut self, pattern: bool) {
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        // Every body picked is copied the same way.
        let mut picked = self.workspace.selection.to_vec();
        // A linked copy picked with what it repeats is left out of a
        // pattern: it takes the pattern from the original already, and a
        // second one would double it.
        if pattern {
            let all = picked.clone();
            let links = &self.workspace.built.links;
            picked.retain(|b| links.get(b).is_none_or(|source| !all.contains(source)));
        }
        let Some((&body, also)) = picked.split_first() else {
            self.notices.push(self.tr.tr("feature-needs-body"));
            return;
        };
        // Where the arrows start, taken before the preview changes the bodies.
        let middles: Vec<[f64; 3]> = picked
            .iter()
            .filter_map(|b| self.workspace.built.mass.get(b))
            .map(|m| [0, 1, 2].map(|i| (m.min[i] + m.max[i]) / 2.0))
            .collect();
        let anchor = (!middles.is_empty()).then(|| {
            [0, 1, 2].map(|i| middles.iter().map(|m| m[i]).sum::<f64>() / middles.len() as f64)
        });
        let kind = if pattern {
            crate::feature_card::Kind::Pattern { body }
        } else {
            crate::feature_card::Kind::Mirror { body }
        };
        let paths: Vec<shapeit_document::StepId> = self
            .workspace
            .document()
            .steps
            .iter()
            .filter(|s| !s.suppressed)
            .filter(|s| shapeit_document::features::path_of(&s.operation).is_some())
            .map(|s| s.id)
            .collect();
        self.open_body_card(kind, also);
        let names = self.sketch_names();
        if let Some(card) = &mut self.feature {
            card.anchor = anchor;
            card.names = names;
            if pattern {
                card.paths = paths;
                (card.depth, card.head_size) = (String::new(), String::new());
            }
        }
    }

    /// Scale or split of the one body selected, or a copy of those selected.
    pub(crate) fn start_body_tool(&mut self, id: CommandId) {
        use crate::feature_card::Kind;
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let picked = self.workspace.selection.to_vec();
        let (body, also) = match picked.split_first() {
            Some((&first, rest)) if matches!(id, CommandId::Copy | CommandId::RotateBody) => {
                (first, rest.to_vec())
            }
            _ => match self.one_body() {
                Some(one) => (one, Vec::new()),
                None => return,
            },
        };
        // The box round everything taken.
        let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
        for mass in std::iter::once(&body)
            .chain(&also)
            .filter_map(|b| self.workspace.built.mass.get(b))
        {
            for i in 0..3 {
                min[i] = min[i].min(mass.min[i]);
                max[i] = max[i].max(mass.max[i]);
            }
        }
        if min[0] > max[0] {
            (min, max) = ([0.0; 3], [0.0; 3]);
        }
        let centre = [0, 1, 2].map(|i| (min[i] + max[i]) / 2.0);
        let units = self.workspace.document().units;
        let mut card = crate::feature_card::FeatureCard::new(
            match id {
                CommandId::Scale => Kind::Scale { body, centre },
                CommandId::Copy => Kind::Copy { body },
                CommandId::RotateBody => Kind::Rotate { body, centre },
                _ => Kind::Split { body, centre },
            },
            shapeit_document::StepId(0),
            Vec::new(),
            None,
        )
        .with_units(units);
        match id {
            // Beside the body, with a gap: along whichever of X and Y it is
            // narrower in, so that a long part does not land far away.
            CommandId::Copy => {
                card.world_axis = usize::from(max[1] - min[1] < max[0] - min[0]);
                let width = max[card.world_axis] - min[card.world_axis];
                // A whole number of millimetres: nobody types 30.233208.
                let beside = (width + (width * 0.2).max(2.0)).ceil();
                card.distance = crate::units::length_text(beside, units);
                // A body that already stands in a row is copied on along it.
                if let Some((axis, next)) = row_of(self.workspace.document(), body) {
                    card.world_axis = axis;
                    card.distance = crate::units::length_text(next, units);
                }
            }
            // Across the height; turned round the vertical.
            CommandId::Split => card.world_axis = 2,
            CommandId::RotateBody => {
                card.world_axis = 2;
                card.degrees = "90".into();
            }
            _ => {}
        }
        card.also = also.into_iter().map(|b| (b, None)).collect();
        self.feature = Some(card);
        self.feature_action(crate::feature_card::CardAction::Changed);
    }
}

/// Handles on the selection (plan Д-39): a drag drives an operation card,
/// so the step, its preview, Esc and undo are the card's.
impl ShapeItApp {
    /// The card a drag of `grip` fills in, at nothing moved yet.
    fn grip_card(&self, grip: &crate::handles::Grip) -> crate::feature_card::FeatureCard {
        let units = self.workspace.document().units;
        let mut card = crate::feature_card::FeatureCard::new(
            grip.kind(),
            shapeit_document::StepId(0),
            Vec::new(),
            None,
        )
        .with_units(units);
        card.distance = crate::units::length_text(0.0, units);
        if let crate::handles::Grip::MoveHole { axis, .. }
        | crate::handles::Grip::Element { axis, .. } = grip
        {
            card.world_axis = *axis;
        }
        if let crate::handles::Grip::Rotate { axis, .. } = grip {
            card.world_axis = *axis;
            card.degrees = "0".into();
        }
        card
    }

    pub(crate) fn handle_event(&mut self, event: crate::viewport::HandleEvent) {
        use crate::feature_card::CardAction;
        use crate::viewport::HandleEvent;
        match event {
            HandleEvent::Start(grip) => {
                if self.refuse_read_only() {
                    return;
                }
                // The arrow of an open card keeps that card.
                if let crate::handles::Grip::Depth { .. } = grip {
                    self.grip = Some(grip);
                    return;
                }
                // So do the arrows of a pattern and a mirror, which also
                // choose the way.
                if let crate::handles::Grip::Spacing { axis, .. }
                | crate::handles::Grip::Count { axis, .. }
                | crate::handles::Grip::Mirror { axis, .. } = grip
                {
                    let changed = self
                        .feature
                        .as_mut()
                        .is_some_and(|c| std::mem::replace(&mut c.world_axis, axis) != axis);
                    self.grip = Some(grip);
                    if changed {
                        self.feature_action(CardAction::Changed);
                    }
                    return;
                }
                // A card left open keeps its step; the drag starts another.
                if self.feature.is_some() {
                    self.feature_action(CardAction::Apply);
                }
                let mut card = self.grip_card(&grip);
                if self.viewport.copy_held
                    && let crate::handles::Grip::Move { body, .. } = grip
                {
                    card.kind = crate::feature_card::Kind::Copy { body };
                }
                self.feature = Some(card);
                self.grip_closing = false;
                self.grip = Some(grip);
            }
            HandleEvent::Drag(moved) => {
                let Some(mut grip) = self.grip.clone() else {
                    return;
                };
                if matches!(
                    grip,
                    crate::handles::Grip::Spacing { .. }
                        | crate::handles::Grip::Count { .. }
                        | crate::handles::Grip::Mirror { .. }
                ) {
                    self.drag_copies(&grip, moved);
                    return;
                }
                if let crate::handles::Grip::Depth { start } = grip {
                    let units = self.workspace.document().units;
                    let text = crate::units::length_text(start + moved, units);
                    let Some(card) = &mut self.feature else {
                        return;
                    };
                    let changed = card.distance != text;
                    card.distance = text;
                    if (changed || self.grip_pending) && start + moved != 0.0 {
                        if self.workspace.busy() {
                            self.grip_pending = true;
                        } else {
                            self.grip_pending = false;
                            self.feature_action(CardAction::Changed);
                        }
                    }
                    return;
                }
                let mut value = moved;
                if let Some((now, size)) = grip.edge(moved) {
                    value = size;
                    // Rounding and chamfering are different steps, and
                    // nothing at all is no step: the preview starts over.
                    let made = self.feature.as_ref().is_some_and(|c| c.step.is_some());
                    if now != grip || (size == 0.0 && made) {
                        self.feature_action(CardAction::Cancel);
                        self.feature = Some(self.grip_card(&now));
                        self.grip = Some(now.clone());
                        grip = now;
                    }
                }
                let units = self.workspace.document().units;
                let turns = grip.turns();
                let factor = grip.factor(value);
                let text = if let Some(f) = factor {
                    shapeit_numbers::format(f, 3, false)
                } else if turns {
                    shapeit_numbers::format(value, 3, false)
                } else {
                    crate::units::length_text(value, units)
                };
                // Moving, turning and scaling are drawn, not built, while
                // dragged: the model is made once, at the end.
                let live = self.drawn_move(&grip, value);
                let Some(card) = &mut self.feature else {
                    return;
                };
                let field = if factor.is_some() {
                    &mut card.factor
                } else if turns {
                    &mut card.degrees
                } else {
                    &mut card.distance
                };
                let mut changed = *field != text;
                *field = text;
                if let crate::handles::Grip::Scale { axes, .. } = grip {
                    changed |= card.scale_axes != axes;
                    card.scale_axes = axes;
                }
                if !matches!(card.kind, crate::feature_card::Kind::Copy { .. })
                    && let Some(live) = live
                {
                    self.live = Some(live);
                    self.grip_pending = value != 0.0;
                    return;
                }
                // One rebuild at a time: the next asks once the last is in.
                if (changed || self.grip_pending) && value != 0.0 {
                    if self.workspace.busy() {
                        self.grip_pending = true;
                    } else {
                        self.grip_pending = false;
                        self.feature_action(CardAction::Changed);
                    }
                }
            }
            HandleEvent::End => {
                if self.grip_pending {
                    self.grip_pending = false;
                    self.feature_action(CardAction::Changed);
                }
                if matches!(
                    self.grip,
                    Some(
                        crate::handles::Grip::Depth { .. }
                            | crate::handles::Grip::Spacing { .. }
                            | crate::handles::Grip::Count { .. }
                            | crate::handles::Grip::Mirror { .. }
                    )
                ) {
                    // The card stays, to be adjusted and confirmed.
                    self.grip = None;
                    return;
                }
                let made = self.feature.as_ref().is_some_and(|c| c.step.is_some());
                if made {
                    // Applied once the rebuild is in and has no error; an
                    // error keeps the card open to show it.
                    self.grip_closing = true;
                } else {
                    self.feature_action(CardAction::Cancel);
                }
                self.grip = None;
            }
            HandleEvent::Cancel => {
                self.live = None;
                self.grip_pending = false;
                self.grip_closing = false;
                if let Some(crate::handles::Grip::Depth { start }) = self.grip {
                    let units = self.workspace.document().units;
                    if let Some(card) = &mut self.feature {
                        card.distance = crate::units::length_text(start, units);
                        self.feature_action(CardAction::Changed);
                    }
                    self.grip = None;
                    return;
                }
                self.feature_action(CardAction::Cancel);
                self.grip = None;
            }
        }
    }
}

/// Where the model's zero falls on the plane through `centre` across
/// `normal`: a sketch on a face counts from there, so that the numbers
/// typed in it are the model's own.
fn zero_on(centre: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    let square: f64 = normal.iter().map(|n| n * n).sum();
    if square < 1e-12 {
        return centre;
    }
    let height: f64 = (0..3).map(|i| centre[i] * normal[i]).sum::<f64>() / square;
    normal.map(|n| n * height + 0.0)
}

/// The axis of the row `body` stands in and how far from it the next copy
/// goes: a copy is followed by one the same way on, a body that was copied
/// gets the next past the farthest.
fn row_of(document: &Document, body: StepId) -> Option<(usize, f64)> {
    // A copy along one axis.
    let along = |offset: &[f64; 3]| {
        let mut moved = (0..3).filter(|&i| offset[i].abs() > 1e-6);
        let axis = moved.next()?;
        moved.next().is_none().then_some((axis, offset[axis]))
    };
    let copies: Vec<(usize, f64)> = document
        .steps
        .iter()
        .filter_map(|step| match &step.operation {
            Operation::Copy {
                body: of, offset, ..
            } if *of == body => along(offset),
            _ => None,
        })
        .collect();
    if let Some(&(axis, _)) = copies.last() {
        let row: Vec<f64> = copies.iter().filter(|c| c.0 == axis).map(|c| c.1).collect();
        let step = row
            .iter()
            .copied()
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))?;
        let farthest = row
            .iter()
            .copied()
            .filter(|v| v * step > 0.0)
            .max_by(|a, b| a.abs().total_cmp(&b.abs()))?;
        return Some((axis, farthest + step));
    }
    match &document.step(body)?.operation {
        Operation::Copy { offset, .. } => along(offset),
        _ => None,
    }
}
