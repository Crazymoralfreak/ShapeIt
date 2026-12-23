//! Files in and out (phase 7): File → Import… and Export…, the quick
//! export that repeats the last one, files dropped on the window, and the
//! card that says what an import found and mended.
//!
//! Reading and writing run on a thread of their own; the window keeps
//! drawing and shows the work in the status line.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, RichText, Stroke, pos2, vec2};
use shapeit_document::import::{MeshOptions, Read};
use shapeit_document::{Operation, StepId};
use shapeit_io::{Format, Holds};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// Formats the export card offers, in its order.
pub const EXPORT_FORMATS: [Format; 6] = [
    Format::Step,
    Format::Stl,
    Format::ThreeMf,
    Format::Obj,
    Format::Glb,
    Format::Ply,
];

/// The largest file read whole.
const MAX_FILE: u64 = 1 << 30;

/// What a finished import brings.
enum Arrived {
    Bodies(Read),
    Scan(Operation),
    Sketch(Operation, usize),
    Picture(Vec<u8>),
    Board(Box<shapeit_io::board::Board>),
}

enum Done {
    Imported {
        file: String,
        result: Result<Arrived, String>,
    },
    Exported {
        path: PathBuf,
        open: bool,
        result: Result<usize, String>,
    },
    Compared {
        file: String,
        result: Result<Vec<shapeit_mcp::diff::Row>, String>,
    },
}

/// A comparison with another file, for its window.
pub struct Compared {
    pub file: String,
    pub rows: Vec<shapeit_mcp::diff::Row>,
    /// Bodies without changes are listed too.
    pub show_same: bool,
}

/// The export being set.
#[derive(Clone, Debug)]
pub struct ExportCard {
    pub format: Format,
    /// Only the selected bodies; otherwise all shown ones.
    pub selected: bool,
    /// Chord tolerance of meshes, mm.
    pub tolerance: f64,
    /// Open the file with its program when written ("send to slicer").
    pub open_after: bool,
}

/// A finished import, for its card.
pub struct ImportReport {
    pub file: String,
    pub lines: Vec<(String, bool)>,
    pub bodies: Vec<StepId>,
}

#[derive(Default)]
pub struct ExchangeUi {
    pub card: Option<ExportCard>,
    pub report: Option<ImportReport>,
    job: Option<(String, Receiver<Done>)>,
    /// The last export, for the quick export.
    pub last: Option<(PathBuf, ExportCard)>,
    /// How meshes are brought in.
    pub mesh: MeshOptions,
    /// Fitting to a scan (Д-37), while its card is open.
    pub fit: Option<FitCard>,
    /// The comparison with another file (Д-32).
    pub compared: Option<Compared>,
}

/// What a click on a scan fits.
#[derive(Clone, Debug)]
pub struct FitCard {
    pub kind: shapeit_mesh::Kind,
    /// Points within this distance of the click are fitted, mm.
    pub radius: f64,
    /// What the last fit found, for the card.
    pub last: Option<String>,
}

impl ExchangeUi {
    pub fn busy(&self) -> Option<&str> {
        self.job.as_ref().map(|j| j.0.as_str())
    }
}

/// Writes beside the target and renames over it, so a failure never
/// leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let written = std::fs::File::create(&partial)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&partial, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err(format!("the file is larger than {} MB", MAX_FILE >> 20));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// Reads `path` as what its format holds.
fn arrive(path: &Path, options: &MeshOptions) -> Result<Arrived, String> {
    let format = Format::of_path(path).ok_or("ShapeIt does not read files of this type")?;
    // Another document: its bodies come in as parts.
    if format == Format::Shapeit {
        return shapeit_document::import::insert_document(path)
            .map(Arrived::Bodies)
            .map_err(|e| e.detail);
    }
    let bytes = read_file(path)?;
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    // Files beside a .gltf, by plain relative names only.
    let resolve = move |uri: &str| -> Option<Vec<u8>> {
        let relative = Path::new(uri);
        let plain = relative
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        plain.then(|| read_file(&dir.join(relative)).ok()).flatten()
    };
    match format.holds() {
        Holds::Solids | Holds::Meshes => {
            let mut read = shapeit_document::import::read(format, &bytes, &resolve, options)
                .map_err(|e| e.detail)?;
            if read.bodies.len() == 1 && !name.is_empty() {
                rename(&mut read.bodies[0], &name);
            }
            Ok(Arrived::Bodies(read))
        }
        Holds::Scans => {
            // A PLY or OBJ with triangles is a body; points alone a scan.
            let meshes = match format {
                Format::E57 => None,
                _ => shapeit_document::import::read(format, &bytes, &resolve, options).ok(),
            };
            match meshes {
                Some(mut read) => {
                    if read.bodies.len() == 1 && !name.is_empty() {
                        rename(&mut read.bodies[0], &name);
                    }
                    Ok(Arrived::Bodies(read))
                }
                None => shapeit_document::import::scan_step(&name, format, &bytes)
                    .map(Arrived::Scan)
                    .map_err(|e| e.detail),
            }
        }
        Holds::Drawing => {
            let drawing = shapeit_io::read_drawing(format, &bytes).map_err(|e| e.0)?;
            let count = drawing.elements.len();
            let sketch = drawing.to_sketch(shapeit_sketch::SketchPlane::xy());
            Ok(Arrived::Sketch(Operation::Sketch { sketch }, count))
        }
        Holds::Picture => Ok(Arrived::Picture(bytes)),
        Holds::Board => {
            let board = match format {
                Format::Idf => shapeit_io::board::read_idf(&bytes),
                _ => shapeit_io::board::read_kicad(&bytes),
            };
            board.map(|b| Arrived::Board(Box::new(b))).map_err(|e| e.0)
        }
        Holds::Document => Err("a .shapeit file is opened, not imported".into()),
    }
}

fn rename(incoming: &mut shapeit_document::import::Incoming, name: &str) {
    incoming.name = name.to_owned();
    if let Operation::Import { name: n, .. } = &mut incoming.operation {
        *n = name.to_owned();
    }
}

/// Every extension the import dialog lists.
fn import_extensions() -> Vec<&'static str> {
    Format::ALL
        .iter()
        .filter(|f| f.holds() != Holds::Document)
        .flat_map(|f| f.extensions().iter().copied())
        .collect()
}

impl ShapeItApp {
    /// File → Import…
    pub(crate) fn ask_import(&mut self, only: Option<Holds>) {
        if self.refuse_read_only() {
            return;
        }
        if self.headless {
            self.path_dialog = Some(crate::path_dialog::PathDialog::new(
                crate::path_dialog::Purpose::Import,
                self.workspace.path.as_deref(),
                "",
            ));
            return;
        }
        let kinds: Vec<Format> = Format::ALL
            .into_iter()
            .filter(|f| f.holds() != Holds::Document && only.is_none_or(|h| f.holds() == h))
            .collect();
        let all: Vec<&str> = if only.is_some() {
            kinds
                .iter()
                .flat_map(|f| f.extensions().iter().copied())
                .collect()
        } else {
            import_extensions()
        };
        let mut dialog = rfd::FileDialog::new().add_filter(self.tr.tr("import-all-files"), &all);
        for f in &kinds {
            dialog = dialog.add_filter(f.label(), f.extensions());
        }
        if let Some(path) = dialog.pick_file() {
            self.import_path(&path);
        }
    }

    /// Brings `path` in: a body, a scan, a sketch, a picture to trace or a
    /// board to enclose. A `.shapeit` is opened instead.
    pub(crate) fn import_path(&mut self, path: &Path) {
        if Format::of_path(path) == Some(Format::Shapeit) {
            // Opening asks about unsaved changes itself.
            self.pending_open = Some(path.to_path_buf());
            return;
        }
        self.insert_parts(path);
    }

    /// Reads `path` in the background and adds what it holds.
    pub(crate) fn insert_parts(&mut self, path: &Path) {
        if self.refuse_read_only() {
            return;
        }
        if self.exchange.job.is_some() {
            self.notices.push(self.tr.tr("import-busy"));
            return;
        }
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (tx, rx) = channel();
        let (path, options, name) = (path.to_path_buf(), self.exchange.mesh.clone(), file.clone());
        let ctx = self.repaint.clone();
        std::thread::spawn(move || {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| arrive(&path, &options)))
                    .unwrap_or_else(|_| Err("the file could not be read".into()));
            let _ = tx.send(Done::Imported { file: name, result });
            if let Some(ctx) = ctx.get() {
                ctx.request_repaint();
            }
        });
        self.exchange.job = Some((self.tr.tr_args("import-reading", &[("file", &file)]), rx));
    }

    /// Files dropped on the window.
    pub(crate) fn take_dropped(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if let Some(first) = dropped.first() {
            if dropped.len() > 1 {
                self.notices.push(self.tr.tr("import-one-at-a-time"));
            }
            self.import_path(first);
        }
    }

    /// A finished import or export.
    pub(crate) fn poll_exchange(&mut self) {
        let Some((_, rx)) = &self.exchange.job else {
            return;
        };
        let Ok(done) = rx.try_recv() else {
            return;
        };
        self.exchange.job = None;
        match done {
            Done::Imported { file, result } => match result {
                Ok(arrived) => self.arrived(file, arrived),
                Err(reason) => self.notices.push(
                    self.tr
                        .tr_args("import-failed", &[("file", &file), ("reason", &reason)]),
                ),
            },
            Done::Compared { file, result } => match result {
                Ok(rows) => {
                    self.exchange.compared = Some(Compared {
                        file,
                        rows,
                        show_same: false,
                    });
                }
                Err(reason) => self.notices.push(
                    self.tr
                        .tr_args("import-failed", &[("file", &file), ("reason", &reason)]),
                ),
            },
            Done::Exported { path, open, result } => match result {
                Ok(_) => {
                    let name = path.display().to_string();
                    self.notices
                        .push(self.tr.tr_args("export-done", &[("file", &name)]));
                    if open && !shapeit_system::open_path(&path) {
                        self.notices
                            .push(self.tr.tr_args("export-open-failed", &[("file", &name)]));
                    }
                }
                Err(reason) => self
                    .notices
                    .push(self.tr.tr_args("export-failed", &[("reason", &reason)])),
            },
        }
    }

    fn arrived(&mut self, file: String, arrived: Arrived) {
        match arrived {
            Arrived::Bodies(read) => {
                let label = self.tr.tr_args("import-step", &[("file", &file)]);
                let ops: Vec<(String, Operation)> = read
                    .bodies
                    .iter()
                    .map(|b| {
                        // One body: the file's name says what it is.
                        let name = if read.bodies.len() == 1 {
                            Path::new(&file).file_stem().map_or_else(
                                || b.name.clone(),
                                |n| n.to_string_lossy().into_owned(),
                            )
                        } else {
                            b.name.clone()
                        };
                        (name, b.operation.clone())
                    })
                    .collect();
                let ids: Vec<StepId> = self.workspace.change(&label, |d| {
                    ops.into_iter()
                        .map(|(name, op)| {
                            let id = d.push(op);
                            d.looks.entry(id).or_default().name = name;
                            id
                        })
                        .collect()
                });
                let mut lines = Vec::new();
                for (incoming, id) in read.bodies.iter().zip(&ids) {
                    let _ = id;
                    lines.push((incoming.name.clone(), true));
                    if let Some(report) = &incoming.report {
                        lines.extend(self.report_lines(report));
                    }
                    if let Some(c) = incoming.surfaces {
                        lines.push((
                            self.tr.tr_args(
                                "import-surfaces",
                                &[
                                    ("planes", &c[0].to_string()),
                                    ("cylinders", &c[1].to_string()),
                                    ("spheres", &c[2].to_string()),
                                    ("cones", &c[3].to_string()),
                                    ("free", &c[4].to_string()),
                                ],
                            ),
                            false,
                        ));
                    }
                }
                for s in &read.skipped {
                    lines.push((self.tr.tr_args("import-skipped", &[("what", s)]), false));
                }
                self.workspace.select(None, false);
                for id in &ids {
                    self.workspace.select(Some(*id), true);
                }
                self.frame_after_build = true;
                self.exchange.report = Some(ImportReport {
                    file,
                    lines,
                    bodies: ids,
                });
            }
            Arrived::Scan(op) => {
                let label = self.tr.tr_args("import-step", &[("file", &file)]);
                self.workspace.change(&label, |d| d.push(op));
                self.frame_after_build = true;
                self.notices
                    .push(self.tr.tr_args("import-scan-done", &[("file", &file)]));
            }
            Arrived::Sketch(op, count) => {
                let label = self.tr.tr_args("import-step", &[("file", &file)]);
                self.workspace.change(&label, |d| d.push(op));
                self.frame_after_build = true;
                self.notices.push(self.tr.tr_args(
                    "import-drawing-done",
                    &[("file", &file), ("count", &count.to_string())],
                ));
            }
            Arrived::Picture(bytes) => self.open_trace(file, bytes),
            Arrived::Board(board) => self.open_enclosure(file, *board),
        }
    }

    fn report_lines(&self, r: &shapeit_mesh::Report) -> Vec<(String, bool)> {
        let tr = &self.tr;
        let c = |n: usize| n as f64;
        let mut out: Vec<(String, bool)> = [
            (
                r.welded,
                tr.tr_count("import-fixed-welded", "count", c(r.welded)),
            ),
            (
                r.degenerate + r.duplicates,
                tr.tr_count(
                    "import-fixed-degenerate",
                    "count",
                    c(r.degenerate + r.duplicates),
                ),
            ),
            (
                r.non_manifold,
                tr.tr_count("import-fixed-non-manifold", "count", c(r.non_manifold)),
            ),
            (
                r.flipped,
                tr.tr_count("import-fixed-flipped", "count", c(r.flipped)),
            ),
            (
                r.holes_filled,
                tr.tr_count("import-fixed-holes", "count", c(r.holes_filled)),
            ),
            (
                r.self_intersections,
                tr.tr_count(
                    "import-self-intersections",
                    "count",
                    c(r.self_intersections),
                ),
            ),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, text)| (text, false))
        .collect();
        if r.is_clean() {
            out.push((self.tr.tr("import-clean"), false));
        } else if !r.closed {
            out.push((self.tr.tr("import-not-closed"), false));
        }
        out
    }

    /// File → Export…
    pub(crate) fn open_export(&mut self) {
        let card = self
            .exchange
            .last
            .as_ref()
            .map(|(_, c)| c.clone())
            .unwrap_or(ExportCard {
                format: Format::Step,
                selected: !self.workspace.selection.is_empty(),
                tolerance: shapeit_mcp::files::EXPORT_TOLERANCE,
                open_after: false,
            });
        self.exchange.card = Some(ExportCard {
            selected: !self.workspace.selection.is_empty(),
            ..card
        });
    }

    /// Repeats the last export to the same file, or asks like Export….
    pub(crate) fn quick_export(&mut self) {
        match self.exchange.last.clone() {
            Some((path, card)) => self.export_to(&path, &card),
            None => self.open_export(),
        }
    }

    /// The bodies an export writes, with their names.
    fn export_bodies(&self, selected: bool) -> Vec<(String, shapeit_core::Body)> {
        let document = self.workspace.document();
        self.workspace
            .built
            .bodies
            .iter()
            .filter(|(id, _)| {
                if selected {
                    self.workspace.selection.contains(id)
                } else {
                    !document.looks.get(id).is_some_and(|l| l.hidden)
                }
            })
            .map(|(id, body)| {
                (
                    crate::objects_ui::name(&self.tr, document, *id),
                    body.clone(),
                )
            })
            .collect()
    }

    pub(crate) fn export_to(&mut self, path: &Path, card: &ExportCard) {
        if self.exchange.job.is_some() {
            self.notices.push(self.tr.tr("import-busy"));
            return;
        }
        let bodies = self.export_bodies(card.selected);
        if bodies.is_empty() {
            self.notices.push(self.tr.tr("export-nothing"));
            return;
        }
        let (tx, rx) = channel();
        let target = path.to_path_buf();
        let card2 = card.clone();
        let ctx = self.repaint.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let list: Vec<(String, &shapeit_core::Body)> =
                    bodies.iter().map(|(n, b)| (n.clone(), b)).collect();
                let bytes = shapeit_document::import::export(card2.format, &list, card2.tolerance)
                    .map_err(|e| e.detail)?;
                write_atomic(&target, &bytes).map_err(|e| e.to_string())?;
                Ok(bytes.len())
            }))
            .unwrap_or_else(|_| Err("the bodies could not be written".into()));
            let _ = tx.send(Done::Exported {
                path: target,
                open: card2.open_after,
                result,
            });
            if let Some(ctx) = ctx.get() {
                ctx.request_repaint();
            }
        });
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.exchange.job = Some((self.tr.tr_args("export-writing", &[("file", &name)]), rx));
        self.exchange.last = Some((path.to_path_buf(), card.clone()));
    }

    /// The export card's "Save…": where to write.
    fn ask_export_path(&mut self, card: ExportCard) {
        let ext = card.format.extensions().first().copied().unwrap_or("step");
        let stem = self
            .workspace
            .name()
            .unwrap_or_else(|| self.tr.tr("file-default-name"));
        let name = format!("{stem}.{ext}");
        if self.headless {
            self.exchange.card = None;
            self.pending_export = Some(card);
            self.path_dialog = Some(crate::path_dialog::PathDialog::new(
                crate::path_dialog::Purpose::Export(ext),
                self.workspace.path.as_deref(),
                &name,
            ));
            return;
        }
        let start = self
            .exchange
            .last
            .as_ref()
            .and_then(|(p, _)| p.parent().map(Path::to_path_buf))
            .or_else(|| {
                self.workspace
                    .path
                    .as_ref()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
            });
        let mut dialog = rfd::FileDialog::new()
            .add_filter(card.format.label(), card.format.extensions())
            .set_file_name(name);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        if let Some(mut path) = dialog.save_file() {
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            self.exchange.card = None;
            self.export_to(&path, &card);
        }
    }

    /// The export card.
    pub(crate) fn export_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(mut card) = self.exchange.card.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let has_selection = !self.workspace.selection.is_empty();
        let count = self.export_bodies(card.selected).len();
        let units = self.workspace.document().units;
        let mut save = false;
        let mut close = false;
        let width = 340.0;
        let tr = &self.tr;
        egui::Area::new(egui::Id::unique("export-card"))
            .fixed_pos(pos2(viewport.right() - width - 12.0, viewport.top() + 8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        ui.label(RichText::new(tr.tr("export-title")).strong().size(15.0));
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(tr.tr("export-format"))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for f in EXPORT_FORMATS {
                                if chip(ui, &palette, f.label(), card.format == f).clicked() {
                                    card.format = f;
                                }
                            }
                        });
                        ui.label(
                            RichText::new(tr.tr(format_hint_key(card.format)))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(tr.tr("export-what"))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            if chip(ui, &palette, &tr.tr("export-shown"), !card.selected).clicked()
                            {
                                card.selected = false;
                            }
                            ui.add_enabled_ui(has_selection, |ui| {
                                if chip(ui, &palette, &tr.tr("export-selected"), card.selected)
                                    .clicked()
                                {
                                    card.selected = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new(
                                tr.tr_args("export-count", &[("count", &count.to_string())]),
                            )
                            .small()
                            .color(palette.text_muted),
                        );
                        if card.format != Format::Step {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let label = ui.label(tr.tr("export-tolerance"));
                                let f = units.millimetres();
                                let mut shown = card.tolerance / f;
                                let drag = egui::DragValue::new(&mut shown)
                                    .range(0.001 / f..=1.0 / f)
                                    .speed(0.001 / f)
                                    .max_decimals(4)
                                    .suffix(format!(" {}", crate::units::unit_name(tr, units)));
                                if ui.add(drag).labelled_by(label.id).changed() {
                                    card.tolerance = shown * f;
                                }
                            });
                            ui.checkbox(&mut card.open_after, tr.tr("export-open-after"));
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let save_button = egui::Button::new(
                                RichText::new(tr.tr("export-save")).color(palette.on_accent),
                            )
                            .fill(palette.accent)
                            .corner_radius(6.0);
                            if ui.add_enabled(count > 0, save_button).clicked() {
                                save = true;
                            }
                            if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.exchange.card = None;
        } else if save {
            self.ask_export_path(card);
        } else {
            self.exchange.card = Some(card);
        }
    }

    /// The card that says what an import did.
    pub(crate) fn import_report(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(report) = &self.exchange.report else {
            return;
        };
        let palette = self.palette(ctx);
        let width = 340.0;
        let mut close = false;
        egui::Area::new(egui::Id::unique("import-report"))
            .fixed_pos(pos2(viewport.right() - width - 12.0, viewport.top() + 8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        ui.label(
                            RichText::new(
                                self.tr.tr_args("import-title", &[("file", &report.file)]),
                            )
                            .strong()
                            .size(15.0),
                        );
                        ui.label(
                            RichText::new(self.tr.tr_args(
                                "import-bodies",
                                &[("count", &report.bodies.len().to_string())],
                            ))
                            .small()
                            .color(palette.text_muted),
                        );
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for (text, heading) in &report.lines {
                                    if *heading {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(text).strong());
                                    } else {
                                        ui.horizontal(|ui| {
                                            let (dot, _) = ui.allocate_exact_size(
                                                vec2(8.0, 8.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                dot.center(),
                                                3.0,
                                                palette.success,
                                            );
                                            ui.label(RichText::new(text).color(palette.text_muted));
                                        });
                                    }
                                }
                            });
                        ui.add_space(8.0);
                        if ui.button(self.tr.tr("import-ok")).clicked() {
                            close = true;
                        }
                    });
            });
        if close {
            self.exchange.report = None;
        }
    }
}

impl ShapeItApp {
    /// File → Compare with a file…
    pub(crate) fn ask_compare(&mut self) {
        if self.headless {
            self.notices.push(self.tr.tr("compare-not-here"));
            return;
        }
        let kinds: Vec<&str> = Format::ALL
            .iter()
            .filter(|f| matches!(f.holds(), Holds::Document | Holds::Solids | Holds::Meshes))
            .flat_map(|f| f.extensions().iter().copied())
            .collect();
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(self.tr.tr("import-all-files"), &kinds)
            .pick_file()
        {
            self.compare_with(&path);
        }
    }

    pub(crate) fn compare_with(&mut self, path: &Path) {
        if self.exchange.job.is_some() {
            self.notices.push(self.tr.tr("import-busy"));
            return;
        }
        let mine = self.export_bodies(false);
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (tx, rx) = channel();
        let (path, name) = (path.to_path_buf(), file.clone());
        let ctx = self.repaint.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let other = shapeit_mcp::diff::bodies_of(&path)?;
                Ok(shapeit_mcp::diff::diff_bodies(&other, &mine))
            }))
            .unwrap_or_else(|_| Err("the files could not be compared".into()));
            let _ = tx.send(Done::Compared { file: name, result });
            if let Some(ctx) = ctx.get() {
                ctx.request_repaint();
            }
        });
        self.exchange.job = Some((self.tr.tr_args("compare-working", &[("file", &file)]), rx));
    }

    /// The window of a comparison: what changed from the other file to
    /// this document.
    pub(crate) fn compare_window(&mut self, ctx: &egui::Context) {
        use shapeit_mcp::diff::Change;
        if self.exchange.compared.is_none() {
            return;
        }
        let palette = self.palette(ctx);
        let units = self.workspace.document().units;
        let decimals = usize::from(self.settings.decimals.min(6));
        let tr = &self.tr;
        let sizes = crate::units::Sizes {
            units,
            decimals,
            tr,
        };
        let Some(c) = &mut self.exchange.compared else {
            return;
        };
        let mut open = true;
        let mut pick: Option<String> = None;
        egui::Window::new(tr.tr_args("compare-title", &[("file", &c.file)]))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(460.0);
                let count = |f: fn(&Change) -> bool| {
                    c.rows.iter().filter(|r| f(&r.change)).count().to_string()
                };
                ui.label(
                    RichText::new(tr.tr_args(
                        "compare-summary",
                        &[
                            ("changed", &count(|x| matches!(x, Change::Changed { .. }))),
                            ("moved", &count(|x| matches!(x, Change::Moved { .. }))),
                            ("added", &count(|x| matches!(x, Change::Added))),
                            ("removed", &count(|x| matches!(x, Change::Removed))),
                            ("same", &count(|x| matches!(x, Change::Same))),
                        ],
                    ))
                    .color(palette.text_muted),
                );
                ui.checkbox(&mut c.show_same, tr.tr("compare-show-same"));
                ui.add_space(6.0);
                if !c.show_same && c.rows.iter().all(|r| r.change == Change::Same) {
                    egui::Frame::new()
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0, palette.border))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("√").size(22.0).color(palette.diff_added));
                                ui.label(RichText::new(tr.tr("compare-none")).strong());
                            });
                        });
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for r in &c.rows {
                            if r.change == Change::Same && !c.show_same {
                                continue;
                            }
                            let name = r
                                .after
                                .clone()
                                .or_else(|| r.before.clone())
                                .unwrap_or_default();
                            let (color, what) = match &r.change {
                                Change::Same => (palette.text_muted, tr.tr("compare-same")),
                                Change::Moved { by } => (
                                    palette.diff_changed,
                                    tr.tr_args("compare-moved", &[("by", &sizes.point(*by))]),
                                ),
                                Change::Changed {
                                    volume_before,
                                    volume_after,
                                    faces_added,
                                    faces_changed,
                                    faces_removed,
                                } => (
                                    palette.diff_changed,
                                    tr.tr_args(
                                        "compare-changed",
                                        &[
                                            ("before", &sizes.volume(*volume_before)),
                                            ("after", &sizes.volume(*volume_after)),
                                            ("added", &faces_added.to_string()),
                                            ("changed", &faces_changed.to_string()),
                                            ("removed", &faces_removed.to_string()),
                                        ],
                                    ),
                                ),
                                Change::Added => (palette.diff_added, tr.tr("compare-added")),
                                Change::Removed => (palette.diff_removed, tr.tr("compare-removed")),
                            };
                            egui::Frame::new()
                                .fill(palette.surface)
                                .stroke(Stroke::new(1.0, palette.border))
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (dot, _) = ui.allocate_exact_size(
                                            vec2(10.0, 10.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(dot.center(), 4.5, color);
                                        let response = ui.add(
                                            egui::Label::new(RichText::new(&name).strong())
                                                .sense(egui::Sense::click()),
                                        );
                                        if response.clicked() && r.after.is_some() {
                                            pick = r.after.clone();
                                        }
                                    });
                                    ui.label(RichText::new(what).small().color(palette.text_muted));
                                });
                            ui.add_space(4.0);
                        }
                    });
            });
        if !open {
            self.exchange.compared = None;
        }
        if let Some(name) = pick {
            let document = self.workspace.document();
            let found = self
                .workspace
                .built
                .bodies
                .keys()
                .copied()
                .find(|id| crate::objects_ui::name(&self.tr, document, *id) == name);
            if let Some(id) = found {
                self.workspace.select(Some(id), false);
            }
        }
    }

    /// Model → Fit to the scan.
    pub(crate) fn open_fit(&mut self) {
        let scans = self.workspace.scans();
        let Some((_, points)) = scans.first() else {
            self.notices.push(self.tr.tr("fit-no-scan"));
            return;
        };
        let size = shapeit_mesh::bounds(points)
            .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max))
            .unwrap_or(10.0);
        self.exchange.fit = Some(FitCard {
            kind: shapeit_mesh::Kind::Plane,
            radius: (size * 0.1).max(2.0),
            last: None,
        });
        self.viewport.fitting = true;
    }

    /// A click on a scan while fitting.
    pub(crate) fn fit_scan(&mut self, scan: StepId, at: [f64; 3]) {
        let Some(card) = self.exchange.fit.clone() else {
            return;
        };
        let Some((_, points)) = self.workspace.scans().into_iter().find(|s| s.0 == scan) else {
            return;
        };
        let local = shapeit_document::import::near(&points, at, card.radius);
        let sizes = crate::units::Sizes {
            units: self.workspace.document().units,
            decimals: usize::from(self.settings.decimals.min(6)),
            tr: &self.tr,
        };
        let tolerance = (card.radius * 0.02).max(0.01);
        let Some(fit) = shapeit_mesh::fit::fit(card.kind, &local.points, &local.normals, tolerance)
        else {
            let text = self
                .tr
                .tr_count("fit-failed", "count", local.points.len() as f64);
            if let Some(c) = &mut self.exchange.fit {
                c.last = Some(text);
            }
            return;
        };
        let quality = self.tr.tr_args(
            "fit-quality",
            &[
                ("rms", &sizes.length(fit.rms)),
                ("inliers", &fit.inliers.to_string()),
            ],
        );
        let (operation, what) = match fit.primitive {
            shapeit_mesh::Primitive::Plane { point, normal } => {
                let plane = shapeit_sketch::SketchPlane::from_normal(point, normal);
                (Operation::Plane { plane }, self.tr.tr("fit-made-plane"))
            }
            shapeit_mesh::Primitive::Cylinder {
                point,
                axis,
                radius,
            } => (
                Operation::Axis {
                    origin: point,
                    direction: axis,
                },
                self.tr.tr_args(
                    "fit-made-axis",
                    &[("diameter", &sizes.length(2.0 * radius))],
                ),
            ),
            shapeit_mesh::Primitive::Sphere { center, radius } => (
                Operation::Primitive {
                    primitive: shapeit_core::Primitive::Sphere { radius },
                    at: center,
                },
                self.tr.tr_args(
                    "fit-made-sphere",
                    &[("diameter", &sizes.length(2.0 * radius))],
                ),
            ),
            shapeit_mesh::Primitive::Cone { apex, axis, .. } => (
                Operation::Axis {
                    origin: apex,
                    direction: axis,
                },
                self.tr.tr("fit-made-cone-axis"),
            ),
        };
        let label = self.tr.tr("cmd-fit-scan");
        self.workspace.change(&label, |d| d.push(operation));
        if let Some(c) = &mut self.exchange.fit {
            c.last = Some(format!("{what} · {quality}"));
        }
    }

    /// The card of fitting to a scan.
    pub(crate) fn fit_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(mut card) = self.exchange.fit.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let units = self.workspace.document().units;
        let unit = crate::units::unit_name(&self.tr, units);
        let tr = &self.tr;
        let width = 320.0;
        let mut close = false;
        egui::Area::new(egui::Id::unique("fit-card"))
            .fixed_pos(pos2(viewport.right() - width - 12.0, viewport.top() + 8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        ui.label(RichText::new(tr.tr("cmd-fit-scan")).strong().size(15.0));
                        ui.label(
                            RichText::new(tr.tr("fit-hint"))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for (kind, text) in [
                                (shapeit_mesh::Kind::Plane, tr.tr("fit-plane")),
                                (shapeit_mesh::Kind::Cylinder, tr.tr("fit-cylinder")),
                                (shapeit_mesh::Kind::Sphere, tr.tr("fit-sphere")),
                                (shapeit_mesh::Kind::Cone, tr.tr("fit-cone")),
                            ] {
                                if chip(ui, &palette, &text, card.kind == kind).clicked() {
                                    card.kind = kind;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let label = ui.label(tr.tr("fit-radius"));
                            let f = units.millimetres();
                            let mut shown = card.radius / f;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut shown)
                                        .range(0.1 / f..=10_000.0 / f)
                                        .speed(0.1)
                                        .max_decimals(2)
                                        .suffix(format!(" {unit}")),
                                )
                                .labelled_by(label.id)
                                .changed()
                            {
                                card.radius = shown * f;
                            }
                        });
                        if let Some(last) = &card.last {
                            ui.add_space(6.0);
                            ui.label(RichText::new(last).small().color(palette.text_muted));
                        }
                        ui.add_space(8.0);
                        if ui.button(tr.tr("import-ok")).clicked() {
                            close = true;
                        }
                    });
            });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.exchange.fit = None;
            self.viewport.fitting = false;
        } else {
            self.exchange.fit = Some(card);
        }
    }
}

fn format_hint_key(format: Format) -> &'static str {
    match format {
        Format::Step => "export-hint-step",
        Format::Stl => "export-hint-stl",
        Format::ThreeMf => "export-hint-3mf",
        Format::Obj => "export-hint-obj",
        Format::Glb => "export-hint-glb",
        _ => "export-hint-ply",
    }
}

fn chip(ui: &mut egui::Ui, palette: &Palette, text: &str, on: bool) -> egui::Response {
    let (fill, color, stroke) = if on {
        (palette.accent, palette.on_accent, palette.accent)
    } else {
        (palette.surface, palette.text, palette.border)
    };
    let button = egui::Button::new(RichText::new(text).color(color).size(12.5))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(12.0)
        .min_size(vec2(0.0, 24.0));
    let response = ui.add(button);
    let name = text.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &name));
    response
}
