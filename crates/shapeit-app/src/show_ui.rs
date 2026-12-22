//! Materials and showing in the window (phase 9, Д-13, Д-14, Д-38): the
//! material library, the scene of the realistic view, pictures, recordings,
//! the HTML viewer and AR files. Pictures and recordings are made on a
//! thread of their own, with progress and a stop button.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;

use eframe::egui;
use egui::{RichText, Stroke, pos2, vec2};
use shapeit_commands::CommandId;
use shapeit_materials::{Environment, Group, Material};
use shapeit_showcase::{ShownBody, anim, viewer};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// The picture card.
#[derive(Clone, Debug)]
pub struct ImageCard {
    pub width: u32,
    pub height: u32,
    pub realistic: bool,
    pub transparent: bool,
}

impl Default for ImageCard {
    fn default() -> Self {
        ImageCard {
            width: 1920,
            height: 1080,
            realistic: true,
            transparent: false,
        }
    }
}

/// The recording card.
#[derive(Clone, Debug)]
pub struct RecordCard {
    pub history: bool,
    pub video: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub seconds: f32,
    pub degrees: f32,
    pub realistic: bool,
}

impl Default for RecordCard {
    fn default() -> Self {
        RecordCard {
            history: false,
            video: false,
            width: 800,
            height: 600,
            fps: 20,
            seconds: 4.0,
            degrees: 360.0,
            realistic: true,
        }
    }
}

/// The viewer card.
#[derive(Clone, Debug, Default)]
pub struct ViewerCard {
    pub ar: bool,
}

/// What a chosen path is for.
#[derive(Clone, Debug)]
pub enum Saving {
    Image(ImageCard),
    Record(RecordCard),
    Viewer(ViewerCard),
    Ar,
}

impl Saving {
    fn extension(&self) -> &'static str {
        match self {
            Saving::Image(_) => "png",
            Saving::Record(r) if r.video => "webm",
            Saving::Record(_) => "gif",
            Saving::Viewer(_) => "html",
            Saving::Ar => "usdz",
        }
    }

    fn filter(&self) -> &'static str {
        match self {
            Saving::Image(_) => "PNG",
            Saving::Record(r) if r.video => "WebM",
            Saving::Record(_) => "GIF",
            Saving::Viewer(_) => "HTML",
            Saving::Ar => "USDZ",
        }
    }
}

/// A picture or recording being made.
pub struct Job {
    pub label: String,
    pub progress: Arc<anim::Progress>,
    pub done: mpsc::Receiver<Result<PathBuf, String>>,
}

#[derive(Default)]
pub struct ShowUi {
    pub materials: bool,
    pub group: Option<Group>,
    pub scene: bool,
    pub image: Option<ImageCard>,
    pub record: Option<RecordCard>,
    pub viewer: Option<ViewerCard>,
    pub job: Option<Job>,
    /// What the path dialog of `serve` is choosing a path for.
    pub pending: Option<Saving>,
    /// The person's own materials, read when the library opens.
    pub own: Vec<Material>,
    /// The person's own environments, by name.
    pub environments: Vec<String>,
    /// The palette on screen, for pictures made away from a frame.
    pub palette: Option<Palette>,
}

/// The key of a built-in material's name.
pub(crate) fn material_key(id: &str) -> &'static str {
    match id {
        "default" => "mat-default",
        "glass" => "mat-glass",
        "glass_frosted" => "mat-glass-frosted",
        "acrylic" => "mat-acrylic",
        "steel" => "mat-steel",
        "steel_45" => "mat-steel-45",
        "stainless" => "mat-stainless",
        "aluminium" => "mat-aluminium",
        "aluminium_black" => "mat-aluminium-black",
        "aluminium_blue" => "mat-aluminium-blue",
        "aluminium_red" => "mat-aluminium-red",
        "brass" => "mat-brass",
        "copper" => "mat-copper",
        "titanium" => "mat-titanium",
        "cast_iron" => "mat-cast-iron",
        "gold" => "mat-gold",
        "chrome" => "mat-chrome",
        "pla_white" => "mat-pla-white",
        "pla_black" => "mat-pla-black",
        "pla_grey" => "mat-pla-grey",
        "pla_red" => "mat-pla-red",
        "pla_orange" => "mat-pla-orange",
        "pla_yellow" => "mat-pla-yellow",
        "pla_green" => "mat-pla-green",
        "pla_blue" => "mat-pla-blue",
        "petg" => "mat-petg",
        "abs" => "mat-abs",
        "tpu" => "mat-tpu",
        "nylon" => "mat-nylon",
        "pom" => "mat-pom",
        "resin_grey" => "mat-resin-grey",
        "carbon" => "mat-carbon",
        "oak" => "mat-oak",
        "walnut" => "mat-walnut",
        "birch_plywood" => "mat-birch-plywood",
        "pine" => "mat-pine",
        "mdf" => "mat-mdf",
        "concrete" => "mat-concrete",
        "granite" => "mat-granite",
        "ceramic" => "mat-ceramic",
        "rubber" => "mat-rubber",
        "silicone" => "mat-silicone",
        _ => "mat-unknown",
    }
}

fn group_key(group: Group) -> &'static str {
    match group {
        Group::Metal => "mat-group-metal",
        Group::Plastic => "mat-group-plastic",
        Group::Wood => "mat-group-wood",
        Group::Glass => "mat-group-glass",
        Group::Stone => "mat-group-stone",
        Group::Rubber => "mat-group-rubber",
        Group::Other => "mat-group-other",
    }
}

fn environment_key(kind: Environment) -> &'static str {
    match kind {
        Environment::Studio => "env-studio",
        Environment::Outdoor => "env-outdoor",
        Environment::Workshop => "env-workshop",
        Environment::Showroom => "env-showroom",
    }
}

const GROUPS: [Group; 7] = [
    Group::Metal,
    Group::Plastic,
    Group::Wood,
    Group::Glass,
    Group::Stone,
    Group::Rubber,
    Group::Other,
];

const ENVIRONMENTS: [Environment; 4] = [
    Environment::Studio,
    Environment::Outdoor,
    Environment::Workshop,
    Environment::Showroom,
];

/// A material's name for a person: their own name, or the library's.
pub(crate) fn material_name(tr: &shapeit_i18n::Localizer, material: &Material) -> String {
    if material.name.is_empty() {
        tr.tr(material_key(&material.id))
    } else {
        material.name.clone()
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

/// One material of the library: its ball and name, clickable.
fn swatch(
    ui: &mut egui::Ui,
    palette: &Palette,
    material: &Material,
    name: &str,
    current: bool,
) -> egui::Response {
    let size = vec2(80.0, 90.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);
    if response.hovered() || current {
        painter.rect_filled(rect, 8.0, palette.surface);
    }
    if current {
        painter.rect_stroke(
            rect.shrink(1.0),
            8.0,
            Stroke::new(2.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    let look = &material.look;
    shapeit_ui_kit::material_ball(
        &painter,
        pos2(rect.center().x, rect.top() + 30.0),
        22.0,
        shapeit_ui_kit::Sample {
            colour: look.colour,
            metallic: look.metallic,
            roughness: look.roughness,
            opacity: look.opacity,
        },
    );
    let galley = painter.layout(
        name.to_owned(),
        egui::FontId::proportional(11.0),
        palette.text,
        size.x - 6.0,
    );
    let at = pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 58.0);
    painter.galley(at, galley, palette.text);
    let label = name.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, &label));
    response
}

/// A card at the right of the view.
pub(crate) fn card<R>(
    ctx: &egui::Context,
    id: &str,
    viewport: egui::Rect,
    width: f32,
    palette: &Palette,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Area::new(egui::Id::unique(id))
        .fixed_pos(pos2(viewport.right() - width - 12.0, viewport.top() + 8.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(palette.surface_raised)
                .corner_radius(10.0)
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(width - 28.0);
                    // An area offers its last size; without this a card
                    // that gained a field would cut itself off.
                    ui.set_max_height(viewport.height() - 44.0);
                    add(ui)
                })
                .inner
        })
        .inner
}

pub(crate) fn title(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).strong().size(15.0));
    ui.add_space(6.0);
}

pub(crate) fn caption(ui: &mut egui::Ui, palette: &Palette, text: String) {
    ui.label(RichText::new(text).small().color(palette.text_muted));
}

fn primary(ui: &mut egui::Ui, palette: &Palette, text: String, enabled: bool) -> bool {
    let button = egui::Button::new(RichText::new(text).color(palette.on_accent))
        .fill(palette.accent)
        .corner_radius(6.0);
    ui.add_enabled(enabled, button).clicked()
}

/// The sizes a picture offers.
const PICTURE_SIZES: [(u32, u32); 4] = [(1920, 1080), (3840, 2160), (1080, 1080), (1280, 960)];
const RECORD_SIZES: [(u32, u32); 3] = [(640, 480), (800, 600), (1280, 720)];

impl ShapeItApp {
    /// The commands of phase 9.
    pub(crate) fn show_command(&mut self, id: CommandId) {
        match id {
            CommandId::Material => {
                self.show.materials = !self.show.materials;
                if self.show.materials {
                    self.read_own_materials();
                }
            }
            CommandId::ViewRealistic => {
                self.viewport.realistic = !self.viewport.realistic;
            }
            CommandId::Environment => {
                self.show.scene = !self.show.scene;
                if self.show.scene {
                    self.read_own_environments();
                }
            }
            CommandId::SaveImage => self.show.image = Some(ImageCard::default()),
            CommandId::Record => self.show.record = Some(RecordCard::default()),
            CommandId::ExportViewer => self.show.viewer = Some(ViewerCard::default()),
            CommandId::ExportAr => self.ask_show_path(Saving::Ar),
            _ => {}
        }
    }

    fn read_own_materials(&mut self) {
        self.show.own.clear();
        let Some(dir) = self.paths.as_ref().map(|p| p.materials_dir()) else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("shapeit-material"))
            .collect();
        paths.sort();
        for path in paths {
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Ok(list) = shapeit_materials::read(&text)
            {
                self.show.own.extend(list);
            }
        }
    }

    fn read_own_environments(&mut self) {
        self.show.environments.clear();
        let Some(dir) = self.paths.as_ref().map(|p| p.environments_dir()) else {
            return;
        };
        if let Ok(entries) = std::fs::read_dir(dir) {
            for path in entries.flatten().map(|e| e.path()) {
                if path.extension().and_then(|e| e.to_str()) == Some("hdr")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    self.show.environments.push(stem.to_string());
                }
            }
        }
        self.show.environments.sort();
    }

    /// Copies a file the person picked into one of their folders.
    fn add_own_file(&mut self, filter: &str, extension: &str, dir: Option<PathBuf>) -> bool {
        let Some(dir) = dir else {
            return false;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter, &[extension])
            .pick_file()
        else {
            return false;
        };
        if extension == "shapeit-material" {
            let read = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| shapeit_materials::read(&t));
            if let Err(reason) = read {
                self.notices
                    .push(self.tr.tr_args("mat-own-bad", &[("reason", &reason)]));
                return false;
            }
        }
        let Some(name) = path.file_name() else {
            return false;
        };
        let copied =
            std::fs::create_dir_all(&dir).and_then(|()| std::fs::copy(&path, dir.join(name)));
        if let Err(e) = copied {
            self.notices.push(
                self.tr
                    .tr_args("show-file-error", &[("reason", &e.to_string())]),
            );
            return false;
        }
        true
    }

    /// Gives the selected bodies `material`, as one change.
    fn apply_material(&mut self, material: &str) {
        let bodies = self.workspace.selection.clone();
        if bodies.is_empty() {
            self.notices.push(self.tr.tr("mat-select-first"));
            return;
        }
        let own = self.show.own.clone();
        let label = self.tr.tr("mat-change");
        let result = self.workspace.editor.change(&label, |d| {
            for &body in &bodies {
                d.set_material(body, material, &own)?;
            }
            Ok::<(), String>(())
        });
        if let Err(reason) = result {
            self.notices.push(reason);
        }
    }

    /// Loads the environment of the scene when the realistic view needs it.
    pub(crate) fn sync_environment(&mut self) {
        if !self.viewport.realistic {
            return;
        }
        let name = self.workspace.document().scene.environment.clone();
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            name.hash(&mut h);
            h.finish() | 1
        };
        if self
            .viewport
            .environment
            .as_ref()
            .is_some_and(|e| e.0 == key)
        {
            return;
        }
        let dir = self.paths.as_ref().map(|p| p.environments_dir());
        let (lighting, note) =
            shapeit_showcase::lighting(&self.workspace.document().scene, dir.as_deref(), true);
        if note.is_some() {
            self.notices.push(
                self.tr
                    .tr_args("env-missing", &[("name", name.trim_start_matches("user:"))]),
            );
        }
        self.viewport.environment = Some(Arc::new((key, lighting.environment)));
    }

    /// The shown bodies with their meshes, materials and masses.
    fn shown_bodies(&self) -> Vec<ShownBody> {
        let built = &self.workspace.built;
        let list: Vec<_> = built
            .meshes
            .iter()
            .map(|(id, mesh)| (*id, mesh, built.mass.get(id).map_or(0.0, |m| m.volume)))
            .collect();
        shapeit_showcase::shown(self.workspace.document(), list)
    }

    fn ask_show_path(&mut self, saving: Saving) {
        let ext = saving.extension();
        let stem = self
            .workspace
            .name()
            .unwrap_or_else(|| self.tr.tr("file-default-name"));
        let name = format!("{stem}.{ext}");
        if self.headless {
            self.show.pending = Some(saving);
            self.path_dialog = Some(crate::path_dialog::PathDialog::new(
                crate::path_dialog::Purpose::Export(ext),
                self.workspace.path.as_deref(),
                &name,
            ));
            return;
        }
        let mut dialog = rfd::FileDialog::new()
            .add_filter(saving.filter(), &[ext])
            .set_file_name(name);
        if let Some(dir) = self.workspace.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(mut path) = dialog.save_file() {
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            self.save_shown(&path, saving);
        }
    }

    /// Writes what `saving` asks for to `path`: at once for the viewer and
    /// AR files, on a thread for pictures and recordings.
    pub(crate) fn save_shown(&mut self, path: &Path, saving: Saving) {
        let bodies = self.shown_bodies();
        if bodies.is_empty() {
            self.notices.push(self.tr.tr("show-nothing"));
            return;
        }
        match saving {
            Saving::Viewer(card) => self.write_viewer(path, &bodies, card.ar),
            Saving::Ar => {
                let usdz = path.with_extension("usdz");
                let glb = path.with_extension("glb");
                let written = write_file(&usdz, &shapeit_showcase::usdz::write(&bodies))
                    .and_then(|()| write_file(&glb, &shapeit_showcase::glb::write(&bodies, false)));
                self.saved(written.map(|()| usdz));
            }
            Saving::Image(card) => {
                let dir = self.paths.as_ref().map(|p| p.environments_dir());
                let (lighting, _) = shapeit_showcase::lighting(
                    &self.workspace.document().scene,
                    dir.as_deref(),
                    card.realistic,
                );
                let picture = shapeit_showcase::Picture {
                    camera: self.viewport.camera,
                    width: card.width,
                    height: card.height,
                    lighting,
                    transparent: card.transparent,
                };
                let Some(palette) = self.show.palette.clone() else {
                    return;
                };
                let path = path.to_path_buf();
                let label = self.tr.tr("show-making-picture");
                self.start_job(label, move |_| {
                    let png = shapeit_showcase::picture_png(&bodies, &picture, &palette)?;
                    write_file(&path, &png)?;
                    Ok(path)
                });
            }
            Saving::Record(card) => {
                let stages = if card.history {
                    anim::history_stages(self.workspace.document(), 40)
                } else {
                    vec![bodies]
                };
                let recording = anim::Recording {
                    motion: if card.history {
                        anim::Motion::History
                    } else {
                        anim::Motion::Orbit {
                            degrees: f64::from(card.degrees),
                        }
                    },
                    format: if card.video {
                        anim::Format::Webm
                    } else {
                        anim::Format::Gif
                    },
                    width: card.width,
                    height: card.height,
                    fps: card.fps,
                    seconds: card.seconds,
                    transparent: false,
                    camera: self.viewport.camera,
                };
                let dir = self.paths.as_ref().map(|p| p.environments_dir());
                let (lighting, _) = shapeit_showcase::lighting(
                    &self.workspace.document().scene,
                    dir.as_deref(),
                    card.realistic,
                );
                let Some(palette) = self.show.palette.clone() else {
                    return;
                };
                let path = path.to_path_buf();
                let label = self.tr.tr("show-making-recording");
                self.start_job(label, move |progress| {
                    let bytes = anim::record(&stages, &recording, &palette, &lighting, progress)?;
                    write_file(&path, &bytes)?;
                    Ok(path)
                });
            }
        }
    }

    fn write_viewer(&mut self, path: &Path, bodies: &[ShownBody], ar: bool) {
        let tr = &self.tr;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("model")
            .to_string();
        let mut text = viewer::Text {
            title: self.workspace.name().unwrap_or(stem),
            subtitle: tr.tr_args("viewer-subtitle", &[("count", &bodies.len().to_string())]),
            parts: tr.tr("viewer-parts"),
            show_all: tr.tr("viewer-show-all"),
            fit: tr.tr("viewer-fit"),
            views: tr.tr("viewer-views"),
            iso: tr.tr("viewer-iso"),
            top: tr.tr("viewer-top"),
            front: tr.tr("viewer-front"),
            right: tr.tr("viewer-right"),
            measure: tr.tr("viewer-measure"),
            measure_hint: tr.tr("viewer-measure-hint"),
            pick_second: tr.tr("viewer-pick-second"),
            edge_length: tr.tr("viewer-edge-length"),
            distance: tr.tr("viewer-distance"),
            section: tr.tr("viewer-section"),
            axis: tr.tr("viewer-axis"),
            cut: tr.tr("viewer-cut"),
            explode: tr.tr("viewer-explode"),
            ar: tr.tr("viewer-ar"),
            unsupported: tr.tr("viewer-unsupported"),
            loading: tr.tr("viewer-loading"),
            view_label: tr.tr("viewer-view-label"),
            tools_label: tr.tr("viewer-tools-label"),
            g: tr.tr("unit-g"),
            kg: tr.tr("unit-kg"),
            notes: Vec::new(),
        };
        let units = self.workspace.document().units;
        let russian = tr.language() == shapeit_i18n::Language::Russian;
        text.notes = shapeit_document::drawing::pmi(self.workspace.document())
            .into_iter()
            .map(|(at, text)| viewer::Label { at, text })
            .collect();
        let units = viewer::Units {
            name: crate::units::unit_name(tr, units),
            per_unit: units.millimetres(),
            decimals: usize::from(self.settings.decimals.min(6)),
            comma: russian,
        };
        let lang = if russian { "ru" } else { "en" };
        let mut written = Ok(());
        let ar_files = if ar {
            let usdz = path.with_extension("usdz");
            let glb = path.with_extension("glb");
            written = write_file(&usdz, &shapeit_showcase::usdz::write(bodies))
                .and_then(|()| write_file(&glb, &shapeit_showcase::glb::write(bodies, false)));
            let name = |p: &Path| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string()
            };
            Some(viewer::Ar {
                usdz: name(&usdz),
                glb: name(&glb),
            })
        } else {
            None
        };
        let html = viewer::html(bodies, &text, &units, lang, ar_files.as_ref());
        let written = written.and_then(|()| write_file(path, html.as_bytes()));
        self.saved(written.map(|()| path.to_path_buf()));
    }

    fn saved(&mut self, result: Result<PathBuf, String>) {
        match result {
            Ok(path) => self.notices.push(
                self.tr
                    .tr_args("show-saved", &[("file", &path.display().to_string())]),
            ),
            Err(reason) => self
                .notices
                .push(self.tr.tr_args("show-file-error", &[("reason", &reason)])),
        }
    }

    fn start_job(
        &mut self,
        label: String,
        work: impl FnOnce(&anim::Progress) -> Result<PathBuf, String> + Send + 'static,
    ) {
        let progress = Arc::new(anim::Progress::default());
        let (tx, rx) = mpsc::channel();
        let shared = Arc::clone(&progress);
        let spawned = std::thread::Builder::new()
            .name("shapeit-show".into())
            .spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&shared)))
                        .unwrap_or_else(|_| Err("the renderer stopped".into()));
                let _ = tx.send(result);
            });
        if spawned.is_err() {
            self.notices.push(self.tr.tr("show-no-thread"));
            return;
        }
        self.show.job = Some(Job {
            label,
            progress,
            done: rx,
        });
    }

    /// The cards and windows of phase 9.
    pub(crate) fn show_frame(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        self.show.palette = Some(self.palette(ctx));
        self.sync_environment();
        self.materials_card(ctx, viewport);
        self.scene_card(ctx, viewport);
        self.image_card(ctx, viewport);
        self.record_card(ctx, viewport);
        self.viewer_card(ctx, viewport);
        self.job_card(ctx, viewport);
    }

    fn materials_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.show.materials {
            return;
        }
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let document = self.workspace.document();
        let first = self.workspace.selection.first().copied();
        let current = first.map(|b| document.material_of(b).id.clone());
        let colour = first.and_then(|b| document.looks.get(&b).and_then(|l| l.colour));
        let current_look = first.map(|b| document.appearance(b));
        let selected = self.workspace.selection.len();
        let mut list: Vec<Material> = shapeit_materials::library().to_vec();
        for m in self.show.own.iter().chain(&document.materials) {
            if !list.iter().any(|x| x.id == m.id) {
                list.push(m.clone());
            }
        }
        let group = self.show.group;
        let mut chosen_group = group;
        let mut chosen = None;
        let mut new_colour: Option<Option<[u8; 3]>> = None;
        let mut add = false;
        let mut close = false;
        let mass = self.selected_mass();
        let sizes = crate::units::Sizes {
            units: document.units,
            decimals: usize::from(self.settings.decimals.min(6)),
            tr,
        };
        let mass_text = mass.map(|g| sizes.mass(g));
        let russian = tr.language() == shapeit_i18n::Language::Russian;
        card(ctx, "materials-card", viewport, 384.0, &palette, |ui| {
            title(ui, tr.tr("mat-title"));
            caption(
                ui,
                &palette,
                if selected == 0 {
                    tr.tr("mat-select-first")
                } else {
                    tr.tr_args("mat-for", &[("count", &selected.to_string())])
                },
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                if chip(ui, &palette, &tr.tr("mat-group-all"), group.is_none()).clicked() {
                    chosen_group = None;
                }
                for g in GROUPS {
                    if list.iter().any(|m| m.group == g)
                        && chip(ui, &palette, &tr.tr(group_key(g)), group == Some(g)).clicked()
                    {
                        chosen_group = Some(g);
                    }
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(372.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for m in list.iter().filter(|m| group.is_none_or(|g| m.group == g)) {
                            let name = material_name(tr, m);
                            let response = swatch(
                                ui,
                                &palette,
                                m,
                                &name,
                                current.as_deref() == Some(m.id.as_str()),
                            );
                            let density = sizes_density(m.density, russian);
                            let response = response.on_hover_text(
                                tr.tr_args("mat-hover", &[("name", &name), ("density", &density)]),
                            );
                            if response.clicked() {
                                chosen = Some(m.id.clone());
                            }
                        }
                    });
                });
            ui.separator();
            if let (Some(look), Some(_)) = (current_look, first) {
                ui.horizontal(|ui| {
                    let mut own = colour.is_some();
                    if ui.checkbox(&mut own, tr.tr("mat-own-colour")).changed() {
                        new_colour = Some(own.then_some(look.colour));
                    }
                    if own {
                        let mut rgb = look.colour;
                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                            new_colour = Some(Some(rgb));
                        }
                    }
                });
            }
            if let Some(text) = &mass_text {
                ui.label(tr.tr_args("status-mass", &[("mass", text)]));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr.tr("mat-add-own")).clicked() {
                    add = true;
                }
                if ui.button(tr.tr("show-done")).clicked() {
                    close = true;
                }
            });
        });
        self.show.group = chosen_group;
        if let Some(id) = chosen {
            self.apply_material(&id);
        }
        if let Some(colour) = new_colour {
            let bodies = self.workspace.selection.clone();
            let label = self.tr.tr("mat-change");
            self.workspace.editor.change(&label, |d| {
                for b in bodies {
                    d.look_mut(b).colour = colour;
                }
            });
        }
        if add {
            let dir = self.paths.as_ref().map(|p| p.materials_dir());
            let filter = self.tr.tr("mat-file-filter");
            if self.add_own_file(&filter, "shapeit-material", dir) {
                self.read_own_materials();
            }
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show.materials = false;
        }
    }

    fn scene_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.show.scene || self.show.materials {
            return;
        }
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let mut scene = self.workspace.document().scene.clone();
        let before = scene.clone();
        let mut realistic = self.viewport.realistic;
        let mut add = false;
        let mut close = false;
        let own = self.show.environments.clone();
        card(ctx, "scene-card", viewport, 340.0, &palette, |ui| {
            title(ui, tr.tr("env-title"));
            ui.checkbox(&mut realistic, tr.tr("cmd-view-realistic"));
            ui.add_space(6.0);
            caption(ui, &palette, tr.tr("env-light"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for kind in ENVIRONMENTS {
                    if chip(
                        ui,
                        &palette,
                        &tr.tr(environment_key(kind)),
                        scene.environment == kind.id(),
                    )
                    .clicked()
                    {
                        scene.environment = kind.id().to_string();
                    }
                }
                for name in &own {
                    let id = format!("{}{name}", shapeit_materials::USER);
                    if chip(ui, &palette, name, scene.environment == id).clicked() {
                        scene.environment = id;
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let label = ui.label(tr.tr("env-exposure"));
                ui.add(egui::Slider::new(&mut scene.exposure, -4.0..=4.0).step_by(0.1))
                    .labelled_by(label.id);
            });
            ui.horizontal(|ui| {
                let label = ui.label(tr.tr("env-rotation"));
                ui.add(
                    egui::Slider::new(&mut scene.rotation, 0.0..=360.0)
                        .step_by(1.0)
                        .suffix("°"),
                )
                .labelled_by(label.id);
            });
            caption(ui, &palette, tr.tr("env-hint"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr.tr("env-add")).clicked() {
                    add = true;
                }
                if ui.button(tr.tr("show-done")).clicked() {
                    close = true;
                }
            });
        });
        if scene != before {
            *self.workspace.editor.scene_mut() = scene;
            if !realistic {
                realistic = true;
            }
        }
        self.viewport.realistic = realistic;
        if add {
            let dir = self.paths.as_ref().map(|p| p.environments_dir());
            let filter = self.tr.tr("env-file-filter");
            if self.add_own_file(&filter, "hdr", dir) {
                self.read_own_environments();
            }
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show.scene = false;
        }
    }

    fn image_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(mut c) = self.show.image.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let mut save = false;
        let mut close = false;
        card(ctx, "image-card", viewport, 340.0, &palette, |ui| {
            title(ui, tr.tr("show-image-title"));
            caption(ui, &palette, tr.tr("show-size"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (w, h) in PICTURE_SIZES {
                    if chip(
                        ui,
                        &palette,
                        &format!("{w}×{h}"),
                        c.width == w && c.height == h,
                    )
                    .clicked()
                    {
                        c.width = w;
                        c.height = h;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut c.width)
                        .range(16..=shapeit_showcase::MAX_SIDE)
                        .suffix(" px"),
                );
                ui.label("×");
                ui.add(
                    egui::DragValue::new(&mut c.height)
                        .range(16..=shapeit_showcase::MAX_SIDE)
                        .suffix(" px"),
                );
            });
            ui.checkbox(&mut c.realistic, tr.tr("cmd-view-realistic"));
            ui.checkbox(&mut c.transparent, tr.tr("show-transparent"));
            caption(ui, &palette, tr.tr("show-from-view"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, &palette, tr.tr("export-save"), true) {
                    save = true;
                }
                if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show.image = None;
        } else if save {
            self.show.image = None;
            self.ask_show_path(Saving::Image(c));
        } else {
            self.show.image = Some(c);
        }
    }

    fn record_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(mut c) = self.show.record.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let mut save = false;
        let mut close = false;
        let busy = self.show.job.is_some();
        card(ctx, "record-card", viewport, 340.0, &palette, |ui| {
            title(ui, tr.tr("show-record-title"));
            caption(ui, &palette, tr.tr("show-motion"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                if chip(ui, &palette, &tr.tr("show-orbit"), !c.history).clicked() {
                    c.history = false;
                }
                if chip(ui, &palette, &tr.tr("show-history"), c.history).clicked() {
                    c.history = true;
                }
            });
            if !c.history {
                ui.horizontal(|ui| {
                    let label = ui.label(tr.tr("show-degrees"));
                    ui.add(
                        egui::Slider::new(&mut c.degrees, 30.0..=720.0)
                            .step_by(15.0)
                            .suffix("°"),
                    )
                    .labelled_by(label.id);
                });
            }
            caption(ui, &palette, tr.tr("show-format"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                if chip(ui, &palette, "GIF", !c.video).clicked() {
                    c.video = false;
                    c.fps = c.fps.min(25);
                }
                if chip(ui, &palette, "WebM", c.video).clicked() {
                    c.video = true;
                    c.fps = 30;
                }
            });
            caption(ui, &palette, tr.tr("show-size"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (w, h) in RECORD_SIZES {
                    if chip(
                        ui,
                        &palette,
                        &format!("{w}×{h}"),
                        c.width == w && c.height == h,
                    )
                    .clicked()
                    {
                        c.width = w;
                        c.height = h;
                    }
                }
            });
            ui.horizontal(|ui| {
                let label = ui.label(tr.tr("show-seconds"));
                ui.add(egui::Slider::new(&mut c.seconds, 1.0..=30.0).step_by(0.5))
                    .labelled_by(label.id);
            });
            ui.horizontal(|ui| {
                let label = ui.label(tr.tr("show-fps"));
                ui.add(egui::Slider::new(&mut c.fps, 5..=60))
                    .labelled_by(label.id);
            });
            ui.checkbox(&mut c.realistic, tr.tr("cmd-view-realistic"));
            caption(ui, &palette, tr.tr("show-from-view"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, &palette, tr.tr("show-record-start"), !busy) {
                    save = true;
                }
                if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show.record = None;
        } else if save {
            self.show.record = None;
            self.ask_show_path(Saving::Record(c));
        } else {
            self.show.record = Some(c);
        }
    }

    fn viewer_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(mut c) = self.show.viewer.clone() else {
            return;
        };
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let mut save = false;
        let mut close = false;
        card(ctx, "viewer-card", viewport, 340.0, &palette, |ui| {
            title(ui, tr.tr("show-viewer-title"));
            caption(ui, &palette, tr.tr("show-viewer-what"));
            ui.add_space(4.0);
            ui.checkbox(&mut c.ar, tr.tr("show-viewer-ar"));
            caption(ui, &palette, tr.tr("show-viewer-ar-hint"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, &palette, tr.tr("export-save"), true) {
                    save = true;
                }
                if ui.button(tr.tr("path-dialog-cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show.viewer = None;
        } else if save {
            self.show.viewer = None;
            self.ask_show_path(Saving::Viewer(c));
        } else {
            self.show.viewer = Some(c);
        }
    }

    fn job_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let Some(job) = &self.show.job else {
            return;
        };
        if let Ok(result) = job.done.try_recv() {
            let stopped = job.progress.cancel.load(Ordering::Relaxed);
            self.show.job = None;
            if stopped {
                self.notices.push(self.tr.tr("show-stopped"));
            } else {
                self.saved(result);
            }
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let palette = self.palette(ctx);
        let fraction = job.progress.fraction();
        let mut stop = false;
        let width = 300.0;
        egui::Area::new(egui::Id::unique("show-job"))
            .fixed_pos(pos2(
                viewport.center().x - width / 2.0,
                viewport.bottom() - 76.0,
            ))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new());
                            ui.label(RichText::new(&job.label).strong());
                        });
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .show_percentage()
                                .fill(palette.accent),
                        );
                        if ui.button(self.tr.tr("show-stop")).clicked() {
                            stop = true;
                        }
                    });
            });
        if stop {
            job.progress.cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn sizes_density(density: f64, comma: bool) -> String {
    crate::units::fixed(density, 2, comma)
}

/// Writes through a `.partial` file, so a half-written file never takes
/// the name.
fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, bytes)
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("{}: {e}", path.display())
        })
}
