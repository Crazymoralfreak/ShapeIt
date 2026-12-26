//! The cards of phase 10: how to stand a part on the printer, what it
//! costs, lattices and relief, moulds, 3MF for slicers and sending to a
//! printer.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use eframe::egui;
use egui::RichText;
use shapeit_analysis::orient::turn_to_bed;
use shapeit_analysis::{Material, Orientation, Profile, estimate, orient};
use shapeit_commands::CommandId;
use shapeit_core::Primitive;
use shapeit_core::{Body, MoldOptions};
use shapeit_document::commands::Part;
use shapeit_document::process::{LatticePattern, Picture, Process};
use shapeit_document::{Operation, PrintRole, StepId};

/// An ear: a disc of this radius and height, mm; one layer or two.
const EAR_RADIUS: f64 = 5.0;
const EAR_HEIGHT: f64 = 0.4;
use shapeit_io::slicer::{Flavour, Item, Role, Volume};
use shapeit_mesh::Soup;
use shapeit_printers::{Kind, Printer, SliceJob, Slicer};
use shapeit_secrets::SecretId;

use crate::ShapeItApp;
use crate::show_ui::{caption, card, title};

/// What a background task of phase 10 ends with.
pub(crate) enum Outcome {
    /// The two halves of a mould of the body, and the undercut area.
    Mold(StepId, Box<(Body, Body)>, f64),
    Message(String),
}

#[derive(Clone, Debug)]
pub(crate) struct LatticeCard {
    pub pattern: LatticePattern,
    pub cell: f64,
    pub thickness: f64,
    pub shell: f64,
}

impl Default for LatticeCard {
    fn default() -> Self {
        LatticeCard {
            pattern: LatticePattern::Gyroid,
            cell: 8.0,
            thickness: 0.8,
            shell: 1.0,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ReliefCard {
    pub picture: Option<(String, Picture)>,
    pub depth: f64,
    pub detail: f64,
}

impl Default for ReliefCard {
    fn default() -> Self {
        ReliefCard {
            picture: None,
            depth: 0.8,
            detail: 0.5,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct EstimateCard {
    pub profile: Profile,
    pub price: f64,
}

impl Default for EstimateCard {
    fn default() -> Self {
        EstimateCard {
            profile: Profile::default(),
            price: 20.0,
        }
    }
}

pub(crate) enum Card {
    Orientation(StepId, Vec<Orientation>),
    Estimate(EstimateCard),
    Lattice(LatticeCard),
    Relief(ReliefCard),
    Mold(MoldOptions),
    Slicer(Flavour),
    Send,
}

#[derive(Default)]
pub(crate) struct MakeUi {
    pub card: Option<Card>,
    pub job: Option<(String, mpsc::Receiver<Result<Outcome, String>>)>,
    /// The printer being typed in, when none is set up.
    pub draft: PrinterDraft,
    pub key: String,
    pub start_at_once: bool,
    /// Which of the kept printers is meant.
    pub chosen: usize,
    /// Another printer is being typed in beside the kept ones.
    pub adding: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct PrinterDraft {
    pub name: String,
    pub address: String,
    pub kind: Kind,
}

impl Default for PrinterDraft {
    fn default() -> Self {
        PrinterDraft {
            name: String::new(),
            address: "http://".into(),
            kind: Kind::Moonraker,
        }
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::OctoPrint => "OctoPrint",
        Kind::Moonraker => "Moonraker",
        Kind::PrusaLink => "PrusaLink",
    }
}

pub(crate) fn kind_id(kind: Kind) -> &'static str {
    match kind {
        Kind::OctoPrint => "octoprint",
        Kind::Moonraker => "moonraker",
        Kind::PrusaLink => "prusalink",
    }
}

pub(crate) fn kind_of(id: &str) -> Kind {
    match id {
        "octoprint" => Kind::OctoPrint,
        "prusalink" => Kind::PrusaLink,
        _ => Kind::Moonraker,
    }
}

fn pattern_key(p: LatticePattern) -> &'static str {
    match p {
        LatticePattern::Gyroid => "make-gyroid",
        LatticePattern::SchwarzP => "make-schwarz",
        LatticePattern::Honeycomb => "make-honeycomb",
        LatticePattern::Struts => "make-struts",
    }
}

fn role_key(role: PrintRole) -> &'static str {
    match role {
        PrintRole::Part => "make-role-part",
        PrintRole::Modifier => "make-role-modifier",
        PrintRole::SupportBlocker => "make-role-blocker",
        PrintRole::SupportEnforcer => "make-role-enforcer",
    }
}

fn role(role: PrintRole) -> Role {
    match role {
        PrintRole::Part => Role::Part,
        PrintRole::Modifier => Role::Modifier,
        PrintRole::SupportBlocker => Role::SupportBlocker,
        PrintRole::SupportEnforcer => Role::SupportEnforcer,
    }
}

/// A picture as grey pixels, no larger than the relief keeps.
fn read_picture(path: &Path) -> Result<Picture, String> {
    let limit = shapeit_document::process::MAX_PICTURE;
    let image = image::open(path).map_err(|e| e.to_string())?;
    let image = if image.width().max(image.height()) > limit {
        image.resize(limit, limit, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let grey = image.to_luma8();
    if grey.width() < 2 || grey.height() < 2 {
        return Err("too small".into());
    }
    Ok(Picture::pack(grey.width(), grey.height(), grey.as_raw()))
}

/// The button that does what the card is for.
fn primary(
    ui: &mut egui::Ui,
    palette: &shapeit_ui_kit::Palette,
    enabled: bool,
    text: String,
) -> bool {
    let button =
        egui::Button::new(RichText::new(text).color(palette.on_accent)).fill(palette.accent);
    ui.add_enabled(enabled, button).clicked()
}

fn number(ui: &mut egui::Ui, label: String, value: &mut f64, range: std::ops::RangeInclusive<f64>) {
    ui.horizontal(|ui| {
        let name = ui.label(label).id;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::DragValue::new(value).speed(0.1).range(range))
                .labelled_by(name);
        });
    });
}

impl ShapeItApp {
    /// The body the cards of phase 10 work on: the first selected one, or
    /// the only one.
    fn make_body(&mut self) -> Option<StepId> {
        let body = self.workspace.selection.first().copied().or_else(|| {
            let mut ids = self.workspace.built.meshes.keys();
            let first = ids.next().copied();
            first.filter(|_| self.workspace.built.meshes.len() == 1)
        });
        if body.is_none() {
            self.notices.push(self.tr.tr("make-needs-body"));
        }
        body
    }

    /// "Ears" (plan Д-18): flat discs under the corners of the selected
    /// body, or of the only one, so that they do not lift off the bed.
    pub(crate) fn add_ears(&mut self) {
        if self.refuse_read_only() {
            return;
        }
        let Some(body) = self.make_body() else { return };
        let Some(solid) = self.workspace.built.bodies.get(&body) else {
            return;
        };
        let (lo, hi) = solid.bounding_box();
        let label = self.tr.tr("make-ears");
        let name = self.tr.tr("make-ear-name");
        self.workspace.change(&label, |d| {
            for x in [lo[0], hi[0]] {
                for y in [lo[1], hi[1]] {
                    let id = d.push(Operation::Primitive {
                        primitive: Primitive::Cylinder {
                            radius: EAR_RADIUS,
                            height: EAR_HEIGHT,
                        },
                        at: [x, y, lo[2]],
                    });
                    d.looks.entry(id).or_default().name = name.clone();
                }
            }
        });
    }

    fn soup_of(&self, body: StepId) -> Option<Soup> {
        let solid = self.workspace.built.bodies.get(&body)?;
        let (lo, hi) = solid.bounding_box();
        let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max);
        let (points, triangles, _) = solid.triangles((size * 2e-3).max(2e-3)).ok()?;
        Some(Soup { points, triangles })
    }

    pub(crate) fn make_command(&mut self, id: CommandId) {
        if self.refuse_read_only()
            && !matches!(id, CommandId::PrintEstimate | CommandId::SendToPrinter)
        {
            return;
        }
        let card = match id {
            CommandId::PrintOrientation => {
                let Some(body) = self.make_body() else { return };
                let found = self.soup_of(body).and_then(|s| orient(&s, 45.0, 5).ok());
                match found {
                    Some(found) => Card::Orientation(body, found),
                    None => {
                        self.notices.push(self.tr.tr("make-failed"));
                        return;
                    }
                }
            }
            CommandId::PrintEstimate => Card::Estimate(EstimateCard::default()),
            CommandId::Lattice => {
                if self.make_body().is_none() {
                    return;
                }
                Card::Lattice(LatticeCard::default())
            }
            CommandId::Relief => {
                if self.picked_face().is_none() {
                    self.notices.push(self.tr.tr("make-needs-face"));
                    return;
                }
                Card::Relief(ReliefCard::default())
            }
            CommandId::Mold => {
                if self.make_body().is_none() {
                    return;
                }
                Card::Mold(MoldOptions::default())
            }
            CommandId::SlicerExport => Card::Slicer(Flavour::Orca),
            CommandId::SendToPrinter => Card::Send,
            _ => return,
        };
        self.make.card = Some(card);
    }

    /// The picked flat or curved face: its body and a point on it.
    pub(crate) fn picked_face(&self) -> Option<(StepId, [f64; 3])> {
        let (body, face) = self.workspace.parts.iter().find_map(|(b, p)| match p {
            Part::Face(k) => Some((*b, *k)),
            _ => None,
        })?;
        let mesh = self.workspace.built.meshes.get(&body)?;
        let (start, end) = *mesh.faces.get(face)?;
        let triangle = (start + end) as usize / 2;
        let corners = [0, 1, 2].map(|k| {
            let i = *mesh.indices.get(triangle * 3 + k).unwrap_or(&0) as usize;
            mesh.positions.get(i).copied().unwrap_or_default()
        });
        let centre =
            [0, 1, 2].map(|i| f64::from(corners[0][i] + corners[1][i] + corners[2][i]) / 3.0);
        Some((body, centre))
    }

    /// Turns the body so that `down` faces the bed and drops it onto it.
    pub(crate) fn lay_down(&mut self, body: StepId, down: [f64; 3]) {
        let Some(solid) = self.workspace.built.bodies.get(&body) else {
            return;
        };
        let (lo, hi) = solid.bounding_box();
        let about = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
        let (axis, degrees) = turn_to_bed(down);
        let turned = if degrees.abs() > 1e-6 {
            solid.rotated(about, axis, degrees).ok()
        } else {
            Some(solid.clone())
        };
        let Some(turned) = turned else {
            self.notices.push(self.tr.tr("make-failed"));
            return;
        };
        // The bounding box is padded; the lowest point of the mesh is not.
        let z = turned.mass_properties(0.01).min[2];
        let label = self.tr.tr("make-lay-down");
        self.workspace.change(&label, |d| {
            if degrees.abs() > 1e-6 {
                d.push(Operation::Rotate {
                    bodies: vec![body],
                    about,
                    axis,
                    degrees,
                });
            }
            if z.abs() > 1e-6 {
                d.push(Operation::Move {
                    bodies: vec![body],
                    offset: [0.0, 0.0, -z],
                });
            }
        });
    }

    /// Volume, area and height of the printed bodies.
    fn printed(&self) -> Option<(f64, f64, f64)> {
        let (mut volume, mut area, mut lo, mut hi) = (0.0, 0.0, f64::MAX, f64::MIN);
        for (id, body) in &self.workspace.built.bodies {
            let look = self.workspace.document().looks.get(id);
            if look.is_some_and(|l| l.hidden || !l.print.is_part()) {
                continue;
            }
            let selected = &self.workspace.selection;
            if !selected.is_empty() && !selected.contains(id) {
                continue;
            }
            let m = body.mass_properties(0.05);
            volume += m.volume;
            area += m.area;
            lo = lo.min(m.min[2]);
            hi = hi.max(m.max[2]);
        }
        (volume > 0.0).then(|| (volume, area, (hi - lo).max(0.1)))
    }

    pub(crate) fn add_lattice(&mut self, card: &LatticeCard) {
        let Some(body) = self.make_body() else { return };
        let process = Process::Lattice {
            pattern: card.pattern,
            cell: card.cell,
            thickness: card.thickness,
            shell: card.shell,
            step: (card.thickness / 2.5).clamp(0.2, 2.0),
        };
        let label = self.tr.tr("cmd-lattice");
        self.workspace.change(&label, |d| {
            d.push(Operation::Process { body, process });
        });
    }

    pub(crate) fn set_relief_picture(&mut self, path: &Path) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match read_picture(path) {
            Ok(picture) => {
                if let Some(Card::Relief(card)) = &mut self.make.card {
                    card.picture = Some((name, picture));
                }
            }
            Err(e) => self
                .notices
                .push(self.tr.tr_args("make-bad-picture", &[("why", &e)])),
        }
    }

    pub(crate) fn add_relief(&mut self, card: &ReliefCard) {
        let (Some((body, at)), Some((_, picture))) = (self.picked_face(), card.picture.clone())
        else {
            self.notices.push(self.tr.tr("make-needs-face"));
            return;
        };
        let process = Process::Relief {
            at,
            depth: card.depth,
            detail: card.detail,
            picture,
        };
        let label = self.tr.tr("cmd-relief");
        self.workspace.change(&label, |d| {
            d.push(Operation::Process { body, process });
        });
    }

    fn start_task(
        &mut self,
        label: String,
        work: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("shapeit-make".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                    .unwrap_or_else(|_| Err("the computation stopped".into()));
                let _ = tx.send(result);
            });
        match spawned {
            Ok(_) => self.make.job = Some((label, rx)),
            Err(e) => self.notices.push(e.to_string()),
        }
    }

    pub(crate) fn make_mold(&mut self, options: MoldOptions) {
        let Some(id) = self.make_body() else { return };
        let Some(body) = self.workspace.built.bodies.get(&id).cloned() else {
            return;
        };
        let label = self.tr.tr("make-making-mold");
        self.start_task(label, move || {
            let mold = body.mold(&options).map_err(|e| e.to_string())?;
            Ok(Outcome::Mold(
                id,
                Box::new((mold.lower, mold.upper)),
                mold.undercut,
            ))
        });
    }

    /// The halves become bodies of the document, the part is hidden.
    fn keep_mold(&mut self, part: StepId, halves: (Body, Body), undercut: f64) {
        let mut steps = Vec::new();
        let named = [
            (self.tr.tr("make-mold-lower"), &halves.0),
            (self.tr.tr("make-mold-upper"), &halves.1),
        ];
        for (name, body) in named {
            let Ok((points, triangles, faces)) = body.triangles(0.05) else {
                self.notices.push(self.tr.tr("make-failed"));
                return;
            };
            let data =
                shapeit_document::import::Imported::mesh(&Soup { points, triangles }, &faces);
            steps.push((name, data));
        }
        let label = self.tr.tr("cmd-mold");
        self.workspace.change(&label, |d| {
            for (name, data) in steps {
                d.push(Operation::Import { name, data });
            }
            d.looks.entry(part).or_default().hidden = true;
        });
        if undercut > 0.5 {
            let area = format!("{undercut:.0}");
            self.notices
                .push(self.tr.tr_args("make-undercut", &[("area", &area)]));
        }
    }

    /// The bodies as a slicer takes them.
    pub(crate) fn slicer_items(&self) -> Vec<Item> {
        let document = self.workspace.document();
        let mut volumes = Vec::new();
        for id in self.workspace.built.bodies.keys() {
            let look = document.looks.get(id);
            if look.is_some_and(|l| l.hidden) {
                continue;
            }
            let Some(soup) = self.soup_of(*id) else {
                continue;
            };
            let print = look.map(|l| l.print).unwrap_or_default();
            volumes.push(Volume {
                name: crate::objects_ui::name(&self.tr, document, *id),
                soup,
                role: role(print),
                extruder: look.map_or(0, |l| l.extruder),
                ..Volume::default()
            });
        }
        // Modifiers belong to an object: one object holds everything when
        // there are any, else each body is its own.
        let name = self
            .workspace
            .name()
            .unwrap_or_else(|| self.tr.tr("file-default-name"));
        if volumes.iter().any(|v| v.role != Role::Part) {
            vec![Item { name, volumes }]
        } else {
            volumes
                .into_iter()
                .map(|v| Item {
                    name: v.name.clone(),
                    volumes: vec![v],
                })
                .collect()
        }
    }

    pub(crate) fn write_slicer_file(&mut self, path: &Path, flavour: Flavour) {
        let items = self.slicer_items();
        let written = shapeit_io::slicer::write(flavour, &items)
            .map_err(|e| e.0)
            .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()));
        match written {
            Ok(()) => {
                let file = path.display().to_string();
                self.notices
                    .push(self.tr.tr_args("show-saved", &[("file", &file)]));
            }
            Err(why) => self
                .notices
                .push(self.tr.tr_args("make-failed-why", &[("why", &why)])),
        }
    }

    fn printer(&self) -> Option<Printer> {
        let all = &self.settings.printers;
        let p = all.get(self.make.chosen).or_else(|| all.first())?;
        Some(Printer {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: kind_of(&p.kind),
            address: p.address.clone(),
        })
    }

    /// Keeps the typed printer in the settings and its key in the keyring.
    pub(crate) fn add_printer(&mut self) {
        let draft = self.make.draft.clone();
        if draft.name.trim().is_empty() || draft.address.len() < 10 {
            self.notices.push(self.tr.tr("make-printer-incomplete"));
            return;
        }
        // The first keeps the plain name its key was always under.
        let id = (1..)
            .map(|n| match n {
                1 => "printer".to_string(),
                n => format!("printer{n}"),
            })
            .find(|id| self.settings.printers.iter().all(|p| p.id != *id))
            .unwrap_or_default();
        let key = std::mem::take(&mut self.make.key);
        if !key.is_empty()
            && let Err(e) = self.secrets.set(&SecretId::PrinterKey(id.clone()), &key)
        {
            self.notices.push(e.to_string());
        }
        self.settings
            .printers
            .push(shapeit_settings::PrinterSettings {
                id,
                name: draft.name.trim().to_owned(),
                kind: kind_id(draft.kind).to_owned(),
                address: draft.address.trim().to_owned(),
            });
        self.make.chosen = self.settings.printers.len() - 1;
        self.make.adding = false;
        self.make.draft = PrinterDraft::default();
        self.save_settings();
    }

    fn printer_key(&mut self, id: &str) -> Option<String> {
        match self.secrets.get(&SecretId::PrinterKey(id.to_owned())) {
            Ok(key) => key,
            Err(e) => {
                self.notices.push(e.to_string());
                None
            }
        }
    }

    pub(crate) fn refresh_printer(&mut self) {
        let Some(printer) = self.printer() else {
            return;
        };
        let key = self.printer_key(&printer.id);
        let label = self.tr.tr("make-asking-printer");
        let line = self.tr.tr("make-status");
        self.start_task(label, move || {
            let s =
                shapeit_printers::status(&printer, key.as_deref()).map_err(|e| e.to_string())?;
            let progress = s
                .progress
                .map(|p| format!(" {:.0}%", p * 100.0))
                .unwrap_or_default();
            let file = s.file.map(|f| format!(" · {f}")).unwrap_or_default();
            Ok(Outcome::Message(format!(
                "{line}: {}{progress}{file}",
                s.state
            )))
        });
    }

    pub(crate) fn send_gcode(&mut self, path: &Path) {
        let Some(printer) = self.printer() else {
            return;
        };
        let key = self.printer_key(&printer.id);
        let start = self.make.start_at_once;
        let path: PathBuf = path.to_path_buf();
        let label = self.tr.tr("make-sending");
        let done = self.tr.tr("make-sent");
        self.start_task(label, move || {
            let data = std::fs::read(&path).map_err(|e| e.to_string())?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let stored = shapeit_printers::send(&printer, key.as_deref(), &name, &data, start)
                .map_err(|e| e.to_string())?;
            Ok(Outcome::Message(format!("{done}: {stored}")))
        });
    }

    /// Slices the model with the found slicer and `profile` into G-code.
    pub(crate) fn slice_to(&mut self, profile: &Path, output: &Path) {
        let Some((slicer, program)) = shapeit_printers::find_slicers().into_iter().next() else {
            self.notices.push(self.tr.tr("make-no-slicer"));
            return;
        };
        let flavour = match slicer {
            Slicer::Prusa => Flavour::Prusa,
            Slicer::Orca => Flavour::Orca,
        };
        let model = output.with_extension("3mf");
        self.write_slicer_file(&model, flavour);
        let job = SliceJob {
            slicer,
            program,
            profiles: vec![profile.to_path_buf()],
            filament: None,
            model,
            output: output.to_path_buf(),
        };
        let label = self.tr.tr("make-slicing");
        let done = self.tr.tr("show-saved-plain");
        self.start_task(label, move || {
            shapeit_printers::slice(&job, Duration::from_secs(600)).map_err(|e| e.to_string())?;
            Ok(Outcome::Message(done))
        });
    }

    fn finish_task(&mut self, ctx: &egui::Context) {
        let Some((_, rx)) = &self.make.job else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.make.job = None;
                match result {
                    Ok(Outcome::Mold(part, halves, undercut)) => {
                        self.keep_mold(part, *halves, undercut);
                    }
                    Ok(Outcome::Message(text)) => self.notices.push(text),
                    Err(why) => self
                        .notices
                        .push(self.tr.tr_args("make-failed-why", &[("why", &why)])),
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => self.make.job = None,
            Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }

    /// The cards of phase 10, at the right of the view.
    pub(crate) fn make_frame(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        self.finish_task(ctx);
        if let Some((label, _)) = &self.make.job {
            let palette = self.palette(ctx);
            let label = label.clone();
            card(ctx, "make-job", viewport, 260.0, &palette, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            });
            return;
        }
        let Some(mut shown) = self.make.card.take() else {
            return;
        };
        let palette = self.palette(ctx);
        let mut close = false;
        let mut picked: Option<PathBuf> = None;
        match &mut shown {
            Card::Orientation(body, found) => {
                let body = *body;
                let mut chosen = None;
                card(ctx, "make-orientation", viewport, 320.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-print-orientation"));
                    for (i, o) in found.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let line = self.tr.tr_args(
                                "make-orientation-line",
                                &[
                                    ("n", &(i + 1).to_string()),
                                    ("overhang", &format!("{:.0}", o.overhang)),
                                    ("contact", &format!("{:.0}", o.contact)),
                                    ("height", &format!("{:.1}", o.height)),
                                ],
                            );
                            ui.label(line);
                            if ui.button(self.tr.tr("make-lay-down-button")).clicked() {
                                chosen = Some(o.down);
                            }
                        });
                    }
                    caption(ui, &palette, self.tr.tr("make-orientation-hint"));
                    if ui.button(self.tr.tr("show-done")).clicked() {
                        close = true;
                    }
                });
                if let Some(down) = chosen {
                    self.lay_down(body, down);
                    close = true;
                }
            }
            Card::Estimate(c) => {
                let found = self.printed();
                card(ctx, "make-estimate", viewport, 300.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-print-estimate"));
                    number(
                        ui,
                        self.tr.tr("make-layer"),
                        &mut c.profile.layer_height,
                        0.05..=1.0,
                    );
                    number(ui, self.tr.tr("make-wall"), &mut c.profile.wall, 0.0..=10.0);
                    let mut percent = c.profile.infill * 100.0;
                    number(ui, self.tr.tr("make-infill"), &mut percent, 0.0..=100.0);
                    c.profile.infill = percent / 100.0;
                    number(ui, self.tr.tr("make-flow"), &mut c.profile.flow, 0.5..=60.0);
                    number(ui, self.tr.tr("make-price"), &mut c.price, 0.0..=100_000.0);
                    ui.separator();
                    let result = found.and_then(|(v, a, h)| {
                        let m = Material {
                            density: 1.24,
                            price: c.price,
                        };
                        estimate(v, a, h, &c.profile, m).ok()
                    });
                    match result {
                        Some(e) => {
                            let hours = (e.time / 3600.0).floor();
                            let minutes = ((e.time - hours * 3600.0) / 60.0).round();
                            ui.label(
                                RichText::new(self.tr.tr_args(
                                    "make-estimate-result",
                                    &[
                                        ("mass", &format!("{:.1}", e.mass)),
                                        ("cost", &format!("{:.2}", e.cost)),
                                        ("hours", &format!("{hours:.0}")),
                                        ("minutes", &format!("{minutes:.0}")),
                                    ],
                                ))
                                .strong(),
                            );
                        }
                        None => {
                            ui.label(self.tr.tr("make-needs-body"));
                        }
                    }
                    caption(ui, &palette, self.tr.tr("make-estimate-note"));
                    if ui.button(self.tr.tr("show-done")).clicked() {
                        close = true;
                    }
                });
            }
            Card::Lattice(c) => {
                let mut make = false;
                card(ctx, "make-lattice", viewport, 300.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-lattice"));
                    ui.horizontal_wrapped(|ui| {
                        for p in LatticePattern::ALL {
                            if ui
                                .selectable_label(c.pattern == p, self.tr.tr(pattern_key(p)))
                                .clicked()
                            {
                                c.pattern = p;
                            }
                        }
                    });
                    number(ui, self.tr.tr("make-cell"), &mut c.cell, 2.0..=100.0);
                    number(
                        ui,
                        self.tr.tr("make-thickness"),
                        &mut c.thickness,
                        0.3..=20.0,
                    );
                    number(ui, self.tr.tr("make-shell"), &mut c.shell, 0.0..=20.0);
                    caption(ui, &palette, self.tr.tr("make-lattice-note"));
                    ui.horizontal(|ui| {
                        make = primary(ui, &palette, true, self.tr.tr("make-apply"));
                        close = ui.button(self.tr.tr("path-dialog-cancel")).clicked();
                    });
                });
                if make {
                    self.add_lattice(c);
                    close = true;
                }
            }
            Card::Relief(c) => {
                let (mut pick, mut make) = (false, false);
                card(ctx, "make-relief", viewport, 300.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-relief"));
                    if ui.button(self.tr.tr("make-picture")).clicked() {
                        pick = true;
                    }
                    if let Some((name, _)) = &c.picture {
                        caption(ui, &palette, name.clone());
                    }
                    number(ui, self.tr.tr("make-depth"), &mut c.depth, -10.0..=10.0);
                    number(ui, self.tr.tr("make-detail"), &mut c.detail, 0.2..=5.0);
                    ui.horizontal(|ui| {
                        make = primary(ui, &palette, c.picture.is_some(), self.tr.tr("make-apply"));
                        close = ui.button(self.tr.tr("path-dialog-cancel")).clicked();
                    });
                });
                if make {
                    self.add_relief(c);
                    close = true;
                }
                if pick && !self.headless {
                    picked = rfd::FileDialog::new()
                        .add_filter("PNG, JPEG, BMP", &["png", "jpg", "jpeg", "bmp"])
                        .pick_file();
                }
            }
            Card::Mold(o) => {
                let mut make = false;
                card(ctx, "make-mold", viewport, 300.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-mold"));
                    number(ui, self.tr.tr("make-margin"), &mut o.margin, 2.0..=50.0);
                    number(
                        ui,
                        self.tr.tr("make-shrinkage"),
                        &mut o.shrinkage,
                        0.0..=20.0,
                    );
                    number(ui, self.tr.tr("make-pour"), &mut o.pour, 0.0..=20.0);
                    ui.checkbox(&mut o.pins, self.tr.tr("make-pins"));
                    caption(ui, &palette, self.tr.tr("make-mold-note"));
                    ui.horizontal(|ui| {
                        make = primary(ui, &palette, true, self.tr.tr("make-apply"));
                        close = ui.button(self.tr.tr("path-dialog-cancel")).clicked();
                    });
                });
                if make {
                    self.make_mold(*o);
                    close = true;
                }
            }
            Card::Slicer(flavour) => {
                let bodies: Vec<(StepId, String, u8, PrintRole)> = self
                    .workspace
                    .built
                    .bodies
                    .keys()
                    .map(|&id| {
                        let look = self.workspace.document().looks.get(&id);
                        (
                            id,
                            self.object_name(id),
                            look.map_or(0, |l| l.extruder),
                            look.map(|l| l.print).unwrap_or_default(),
                        )
                    })
                    .collect();
                let mut edits: Vec<(StepId, u8, PrintRole)> = Vec::new();
                let mut ears = false;
                let mut save = false;
                card(ctx, "make-slicer", viewport, 360.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-slicer-export"));
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(*flavour == Flavour::Orca, "Orca / Bambu")
                            .clicked()
                        {
                            *flavour = Flavour::Orca;
                        }
                        if ui
                            .selectable_label(*flavour == Flavour::Prusa, "PrusaSlicer")
                            .clicked()
                        {
                            *flavour = Flavour::Prusa;
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (id, name, extruder, print) in &bodies {
                                ui.label(RichText::new(name).strong());
                                ui.horizontal(|ui| {
                                    let (mut e, mut r) = (*extruder, *print);
                                    let extruder_name = ui.label(self.tr.tr("make-extruder")).id;
                                    let mut shown = e.max(1);
                                    if ui
                                        .add(egui::DragValue::new(&mut shown).range(1..=16))
                                        .labelled_by(extruder_name)
                                        .changed()
                                    {
                                        e = shown;
                                    }
                                    let combo = egui::ComboBox::from_id_salt(("role", id.0))
                                        .selected_text(self.tr.tr(role_key(r)))
                                        .show_ui(ui, |ui| {
                                            for option in PrintRole::ALL {
                                                ui.selectable_value(
                                                    &mut r,
                                                    option,
                                                    self.tr.tr(role_key(option)),
                                                );
                                            }
                                        });
                                    let _ = combo.response.labelled_by(extruder_name);
                                    if (e, r) != (*extruder, *print) {
                                        edits.push((*id, e, r));
                                    }
                                });
                            }
                        });
                    ears = ui
                        .button(self.tr.tr("make-ears"))
                        .on_hover_text(self.tr.tr("make-ears-hint"))
                        .clicked();
                    ui.horizontal(|ui| {
                        save = primary(ui, &palette, true, self.tr.tr("make-save-3mf"));
                        close = ui.button(self.tr.tr("show-done")).clicked();
                    });
                });
                if ears {
                    self.add_ears();
                }
                if !edits.is_empty() {
                    let label = self.tr.tr("cmd-slicer-export");
                    self.workspace.change(&label, |d| {
                        for (id, extruder, print) in edits {
                            let look = d.looks.entry(id).or_default();
                            look.extruder = extruder;
                            look.print = print;
                        }
                    });
                }
                let flavour = *flavour;
                if save && !self.headless {
                    let name = self
                        .workspace
                        .name()
                        .unwrap_or_else(|| self.tr.tr("file-default-name"));
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("3MF", &["3mf"])
                        .set_file_name(format!("{name}.3mf"))
                        .save_file()
                    {
                        self.write_slicer_file(&path, flavour);
                    }
                }
            }
            Card::Send => {
                let adding = self.make.adding;
                let printer = self.printer().filter(|_| !adding);
                let kept: Vec<String> = self
                    .settings
                    .printers
                    .iter()
                    .map(|p| p.name.clone())
                    .collect();
                let mut chosen = self.make.chosen.min(kept.len().saturating_sub(1));
                let (mut another, mut back) = (false, false);
                let (mut add, mut send, mut status, mut slice, mut forget) =
                    (false, false, false, false, false);
                let mut draft = self.make.draft.clone();
                let mut key = self.make.key.clone();
                let mut start = self.make.start_at_once;
                card(ctx, "make-send", viewport, 340.0, &palette, |ui| {
                    title(ui, self.tr.tr("cmd-send-printer"));
                    match &printer {
                        None => {
                            let name = ui.label(self.tr.tr("make-printer-name")).id;
                            ui.text_edit_singleline(&mut draft.name).labelled_by(name);
                            let name = ui.label(self.tr.tr("make-printer-address")).id;
                            ui.text_edit_singleline(&mut draft.address)
                                .labelled_by(name);
                            ui.horizontal(|ui| {
                                for k in [Kind::Moonraker, Kind::OctoPrint, Kind::PrusaLink] {
                                    if ui.selectable_label(draft.kind == k, kind_name(k)).clicked()
                                    {
                                        draft.kind = k;
                                    }
                                }
                            });
                            let name = ui.label(self.tr.tr("make-printer-key")).id;
                            ui.add(egui::TextEdit::singleline(&mut key).password(true))
                                .labelled_by(name);
                            caption(ui, &palette, self.tr.tr("make-key-note"));
                            ui.horizontal(|ui| {
                                add = primary(ui, &palette, true, self.tr.tr("make-add-printer"));
                                if !kept.is_empty() {
                                    back = ui.button(self.tr.tr("make-back")).clicked();
                                }
                            });
                        }
                        Some(p) => {
                            if kept.len() > 1 {
                                ui.horizontal_wrapped(|ui| {
                                    for (i, name) in kept.iter().enumerate() {
                                        ui.selectable_value(&mut chosen, i, name);
                                    }
                                });
                            }
                            ui.label(format!("{} · {}", p.name, p.address));
                            ui.checkbox(&mut start, self.tr.tr("make-start-at-once"));
                            ui.horizontal_wrapped(|ui| {
                                send = ui.button(self.tr.tr("make-send-file")).clicked();
                                slice = ui.button(self.tr.tr("make-slice")).clicked();
                                status = ui.button(self.tr.tr("make-refresh")).clicked();
                                forget = ui.button(self.tr.tr("make-forget")).clicked();
                                another = ui.button(self.tr.tr("make-another")).clicked();
                            });
                        }
                    }
                    close = ui.button(self.tr.tr("show-done")).clicked();
                });
                self.make.draft = draft;
                self.make.key = key;
                self.make.start_at_once = start;
                self.make.chosen = chosen;
                if another {
                    self.make.adding = true;
                }
                if back {
                    self.make.adding = false;
                }
                if add {
                    self.add_printer();
                }
                if forget && chosen < self.settings.printers.len() {
                    let gone = self.settings.printers.remove(chosen);
                    let _ = self.secrets.delete(&SecretId::PrinterKey(gone.id));
                    self.make.chosen = 0;
                    self.save_settings();
                }
                if status {
                    self.refresh_printer();
                }
                if send
                    && !self.headless
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("G-code", &["gcode", "gco"])
                        .pick_file()
                {
                    self.send_gcode(&path);
                }
                if slice
                    && !self.headless
                    && let Some(profile) = rfd::FileDialog::new()
                        .set_title(self.tr.tr("make-pick-profile"))
                        .add_filter("ini, json", &["ini", "json"])
                        .pick_file()
                    && let Some(output) = rfd::FileDialog::new()
                        .add_filter("G-code", &["gcode"])
                        .save_file()
                {
                    self.slice_to(&profile, &output);
                }
            }
        }
        if !close {
            // A task started from the card may have closed it already.
            self.make.card.get_or_insert(shown);
        }
        if let Some(path) = picked {
            self.set_relief_picture(&path);
        }
    }
}
