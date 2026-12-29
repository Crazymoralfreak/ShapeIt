//! The window of ShapeIt.
//!
//! eframe draws with wgpu and repaints only on input or animation, so an
//! idle window does not wake the processor (MY-82, rule 24).

use std::sync::Arc;

use eframe::egui;
use shapeit_commands::{COMMANDS, CommandId, LayoutMap, Menu};
use shapeit_i18n::{Language, Localizer};
use shapeit_render::camera::StandardView;
use shapeit_render::glam::DMat4;
use shapeit_settings::{LoadNotice, Paths, Settings};
use shapeit_ui_kit::{SYSTEM_ACCENT, SYSTEM_THEME, SystemLook, ThemeSpec};

mod assembly_ui;
mod blanks_ui;
mod bridge;
mod building_ui;
mod canvas;
mod chat;
mod clash_ui;
mod clipboard;
mod diagnostics;
mod document;
mod drawing_ui;
mod examples;
mod exchange_ui;
mod feature_card;
mod fix_ui;
mod frames;
mod from_drawing_ui;
mod handles;
mod help_window;
mod hints;
mod icons;
mod input_order;
mod islands;
mod keys;
mod layout;
mod lessons;
mod machining_ui;
mod make_ui;
pub mod measure;
mod modal;
mod model_ui;
mod objects_ui;
mod part_anchor;
mod part_errors;
mod parts_ui;
mod path_dialog;
mod picking;
mod recovery;
mod report;
mod requirements_ui;
mod scripts_ui;
mod section;
pub mod serve;
mod sheet_ui;
mod shell_ui;
mod show_ui;
mod sidebar;
mod similar;
mod size_edit;
mod size_labels;
mod sketch_gizmo;
mod sketch_mode;
mod sketch_places;
mod start_ui;
mod step_edit;
mod strength_ui;
mod subd_ui;
mod sweep_aim;
mod table_ui;
mod templates;
mod theme_editor;
mod timeline;
mod toast;
mod toolbar;
mod trace_ui;
mod transfer;
mod units;
mod updates;
mod variants_ui;
mod versions_ui;
mod viewport;
mod wheel;

use help_window::HelpWindow;
use report::ReportWindow;
use viewport::{ViewportAction, ViewportPanel};

use theme_editor::{EditorAction, ThemeEditor};

use updates::{Decision, Updater};

/// What the window starts with.
#[derive(Clone)]
pub struct Startup {
    /// `None` when the folders of the user are unknown: the window works,
    /// settings are not saved.
    pub paths: Option<Paths>,
    pub settings: Settings,
    pub load_notice: Option<LoadNotice>,
    /// `--software-render` on the command line.
    pub software_render: bool,
    /// `--measure <file>`: measure start and idle, then close.
    pub measure: Option<measure::Measure>,
    /// The assets folder of this copy, see [`locate_assets`].
    pub assets: Option<std::path::PathBuf>,
    /// A .shapeit file to open at once: given on the command line, or by
    /// a double click on the file.
    pub open: Option<std::path::PathBuf>,
}

/// The assets folder next to the running program.
pub fn locate_assets() -> Option<std::path::PathBuf> {
    shapeit_assets::locate(&std::env::current_exe().ok()?)
}

/// The language a setting selects: `ru`, `en`, or the system's.
pub fn language_of(settings: &Settings) -> Language {
    match settings.language.as_str() {
        "ru" => Language::Russian,
        "en" => Language::English,
        _ => Language::from_system(),
    }
}

/// The icon of the window and the task bar.
fn window_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../shapeit/icons/128x128@2x.png"))
        .unwrap_or_default()
}

/// Picks the software rasteriser of the system if there is one, else any
/// adapter: WARP on Windows, llvmpipe or lavapipe on Linux.
fn software_adapter(
    adapters: &[eframe::wgpu::Adapter],
    _surface: Option<&eframe::wgpu::Surface<'_>>,
) -> Result<eframe::wgpu::Adapter, String> {
    adapters
        .iter()
        .find(|a| a.get_info().device_type == eframe::wgpu::DeviceType::Cpu)
        .or_else(|| adapters.first())
        .cloned()
        .ok_or_else(|| "no graphics adapter, not even a software one".to_owned())
}

fn wgpu_options(software: bool) -> eframe::egui_wgpu::WgpuConfiguration {
    let mut options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        // WGPU_BACKEND still overrides, for diagnosing a driver.
        if std::env::var_os("WGPU_BACKEND").is_none() {
            setup.instance_descriptor.backends = shapeit_render::backends();
        }
    }
    if software && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        setup.native_adapter_selector = Some(std::sync::Arc::new(software_adapter));
    }
    options
}

/// Opens the window and returns when it is closed. If the graphics card
/// cannot be used, the window opens again with software rendering.
pub fn run(startup: Startup) -> eframe::Result {
    if let Some(paths) = &startup.paths {
        report::install_crash_hook(report::crash_dir(&paths.data));
    }
    let software = startup.software_render || startup.settings.software_render;
    if software {
        return run_window(startup, true, false);
    }
    match run_window(startup.clone(), false, false) {
        Err(eframe::Error::Wgpu(_)) => run_window(startup, true, true),
        other => other,
    }
}

fn run_window(startup: Startup, software: bool, fell_back: bool) -> eframe::Result {
    let tr = Localizer::new(language_of(&startup.settings));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr.tr("app-title"))
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 480.0])
            .with_icon(window_icon()),
        wgpu_options: wgpu_options(software),
        // The window's place and size and the width of the panels are as
        // they were left; kept with the settings, so a portable copy too.
        persist_window: startup.paths.is_some() && startup.measure.is_none(),
        persistence_path: startup.paths.as_ref().map(|p| p.config.join("window.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "ShapeIt",
        options,
        Box::new(move |cc| {
            let open = startup.open.clone();
            let mut app = ShapeItApp::new(tr, startup);
            app.animations_allowed = true;
            app.render = cc.wgpu_render_state.clone();
            if fell_back {
                app.notices.push(app.tr.tr("render-fell-back"));
            }
            app.tell_about_crash();
            app.find_orphans();
            app.read_system_look();
            app.apply_theme(&cc.egui_ctx);
            if let Some(path) = &open {
                app.open_file(path);
            }
            // A measurement must not depend on the network.
            if app.measuring.is_none() {
                app.start_update_check(&cc.egui_ctx);
                app.start_bridge(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}

struct ShapeItApp {
    tr: Localizer,
    paths: Option<Paths>,
    settings: Settings,
    settings_open: bool,
    /// Messages for the user, shown at the top until dismissed.
    notices: Vec<String>,
    fixing: fix_ui::Fixing,
    /// Set by the window itself: the headless tests and pictures jump.
    animations_allowed: bool,
    /// The objects last copied.
    clipboard: Vec<shapeit_document::StepId>,
    /// Clicks pick the two things to measure between.
    ruler: bool,
    /// The thread tool waits for a round face; with the pick filter it
    /// took over from.
    thread_waits: Option<picking::Filter>,
    /// The note with "Undo" after something was taken away.
    toast: Option<toast::Toast>,
    diagnostics: diagnostics::Diagnostics,
    frames: frames::Frames,
    sketch_places: sketch_places::Places,
    /// The interface size being dragged in the settings.
    scale_draft: Option<u32>,
    shortcuts_open: bool,
    /// The command waiting for a new key.
    capturing: Option<CommandId>,
    /// Everything under the pointer, listed to choose from.
    under: Option<(
        egui::Pos2,
        Vec<(shapeit_document::StepId, shapeit_document::commands::Part)>,
    )>,
    about_open: bool,
    updater: Updater,
    /// Themes from the `themes` folder of the settings.
    user_themes: Vec<ThemeSpec>,
    system_look: SystemLook,
    theme_editor: Option<ThemeEditor>,
    /// Whether the window had focus last frame: the system look is read
    /// again when it comes back, instead of polling.
    focused: bool,
    /// Characters of the current keyboard layout, for shortcut labels.
    layout: LayoutMap,
    /// `--measure`: the measurement under way.
    measuring: Option<measure::Measuring>,
    help: Option<HelpWindow>,
    report: Option<ReportWindow>,
    viewport: ViewportPanel,
    /// The window's GPU; `None` in tests.
    render: Option<eframe::egui_wgpu::RenderState>,
    /// The start card was closed.
    start_closed: bool,
    start: start_ui::StartUi,
    workspace: document::Workspace,
    /// What waits for the answer to "Save changes?".
    unsaved: Option<model_ui::Pending>,
    /// The user chose to close without saving: let the window go.
    quitting: bool,
    /// Fit the view to the bodies once the next rebuild arrives.
    frame_after_build: bool,
    assets: Option<std::path::PathBuf>,
    /// The examples, read the first time the start card shows.
    examples: Option<Result<examples::Examples, String>>,
    /// The lessons, read the first time they are needed.
    lesson_list: Option<Vec<shapeit_learn::Lesson>>,
    /// The lesson under way.
    lesson: Option<lessons::Running>,
    lessons_open: bool,
    /// The title last sent to the window.
    title: String,
    /// MCP clients of this window, and its chat's tools.
    bridge: bridge::Bridge,
    chat: chat::ChatPanel,
    /// Where keys are kept: the system keyring, or memory in tests.
    secrets: std::sync::Arc<dyn shapeit_secrets::SecretStore>,
    /// Drawn without a window (`serve`): no system dialogs.
    headless: bool,
    path_dialog: Option<path_dialog::PathDialog>,
    /// The chat key as typed, until it is saved.
    chat_key: String,
    /// Whether a chat key is saved, read once.
    chat_key_saved: Option<bool>,
    /// The local chat model (plan Д-29); `None` inside until looked for.
    local_model: Option<Option<std::sync::Arc<shapeit_chat::local::LocalModel>>>,
    /// Sketch mode, while a sketch is being drawn.
    sketch: Option<sketch_mode::SketchMode>,
    /// The view as it was before the sketch turned it to its plane; it is
    /// gone back to when the sketch is done.
    before_sketch: Option<shapeit_render::camera::Camera>,
    /// An extrusion or revolution being set.
    /// The step being renamed, its new name, and whether the field is new.
    pub(crate) naming_step: Option<(shapeit_document::StepId, String, bool)>,
    feature: Option<feature_card::FeatureCard>,
    /// Typing that waits for the field a click in the same frame goes to.
    held: input_order::Held,
    /// The history step whose numbers are being changed.
    edited: Option<step_edit::Edited>,
    /// The history further back than the kept steps is shown too.
    timeline_older: bool,
    /// The run of like steps shown one by one, by its first.
    timeline_group: Option<shapeit_document::StepId>,
    /// The history of the part picked, shown instead of the whole.
    part_history: timeline::PartHistory,
    side_tab: sidebar::SideTab,
    /// The "why is it slow" window (plan Д-35).
    slow_open: bool,
    variables_ui: sidebar::VariablesUi,
    requirements_ui: requirements_ui::RequirementsUi,
    recovery: recovery::Recovery,
    versions_ui: versions_ui::VersionsUi,
    parts: parts_ui::PartsUi,
    blanks: blanks_ui::BlanksUi,
    scripts: scripts_ui::ScriptsUi,
    variants_ui: variants_ui::VariantsUi,
    objects_ui: objects_ui::ObjectsUi,
    /// What the handle being dragged does, and whether its last value
    /// waits for the rebuild before it.
    grip: Option<handles::Grip>,
    grip_pending: bool,
    /// A drag ended: apply its card once the rebuild shows no error.
    grip_closing: bool,
    /// A body dragged by the manipulator, shown where it will be until the
    /// model is made with it: the body, the mesh it had and the matrix.
    live: Option<(shapeit_document::StepId, Arc<shapeit_core::Mesh>, DMat4)>,
    thread_seen: model_ui::ThreadSeen,
    /// The body whose name is being typed, and what is typed so far.
    naming: Option<(shapeit_document::StepId, String)>,
    /// The field it is typed into.
    naming_field: Option<egui::Id>,
    /// The panel being carried to another side.
    moving_panel: Option<layout::PanelId>,
    /// Changed when the layout is reset, so that egui forgets the widths
    /// it holds for the panels.
    layout_epoch: u32,
    /// Files in and out (phase 7).
    exchange: exchange_ui::ExchangeUi,
    /// A picture being traced into a sketch (Д-12).
    trace: Option<trace_ui::TraceDialog>,
    /// An enclosure being set for a board (Д-3).
    enclosure: Option<trace_ui::EnclosureDialog>,
    /// The flat pattern and nesting windows (phase 8).
    sheet: sheet_ui::SheetUi,
    show: show_ui::ShowUi,
    make: make_ui::MakeUi,
    drawing: Option<drawing_ui::DrawingUi>,
    from_drawing: Option<from_drawing_ui::FromDrawingUi>,
    assembly: assembly_ui::AssemblyUi,
    clash: clash_ui::ClashUi,
    building: building_ui::BuildingUi,
    machining: machining_ui::MachiningUi,
    subd: subd_ui::SubdUi,
    strength: strength_ui::StrengthUi,
    /// A file to open, once unsaved changes are answered.
    pending_open: Option<std::path::PathBuf>,
    /// The export waiting for the path dialog of `serve`.
    pending_export: Option<exchange_ui::ExportCard>,
    /// The window's context, for threads that finish work to wake it.
    repaint: std::sync::Arc<std::sync::OnceLock<egui::Context>>,
}

/// The submenu a command is kept in; none: in the menu itself.
fn submenu_key(id: CommandId) -> Option<&'static str> {
    use CommandId as C;
    match id {
        C::AddBox | C::AddCylinder | C::AddSphere | C::AddCone | C::AddTorus => {
            Some("menu-group-shapes")
        }
        C::Parts | C::Frame | C::Enclosure => Some("menu-group-parts"),
        C::Extrude | C::Revolve | C::Sweep | C::Loft => Some("menu-group-from-sketch"),
        C::Fillet
        | C::Chamfer
        | C::Shell
        | C::Hole
        | C::Thread
        | C::Draft
        | C::PushPull
        | C::OffsetFaces
        | C::DeleteFaces
        | C::MoveHole => Some("menu-group-faces"),
        C::Union
        | C::Subtract
        | C::Intersect
        | C::Copy
        | C::MoveBody
        | C::RotateBody
        | C::Scale
        | C::Split
        | C::Mirror
        | C::Pattern => Some("menu-group-objects"),
        C::ConstructionPlane | C::ConstructionAxis => Some("menu-group-construction"),
        C::SheetBase | C::Flange | C::Hem | C::Fold | C::SheetCut | C::FlatPattern | C::Nesting => {
            Some("menu-group-sheet")
        }
        C::PrintOrientation | C::PrintEstimate | C::Lattice | C::Relief | C::Mold => {
            Some("menu-group-print")
        }
        C::Assembly | C::Clashes | C::Building | C::Machining | C::Smooth | C::Strength => {
            Some("menu-group-engineering")
        }
        C::Import
        | C::Export
        | C::QuickExport
        | C::SaveImage
        | C::Record
        | C::ExportViewer
        | C::ExportAr
        | C::CompareFiles => Some("menu-group-exchange"),
        C::SlicerExport | C::SendToPrinter => Some("menu-group-print"),
        C::ExportSettings | C::ImportSettings => Some("menu-group-settings"),
        _ => None,
    }
}

/// The name of a picture button of the top bar.
fn top_key(id: CommandId) -> &'static str {
    match id {
        CommandId::OpenSettings => "top-settings",
        CommandId::ToggleChat => "top-chat",
        CommandId::Redo => "top-redo",
        _ => "top-undo",
    }
}

impl ShapeItApp {
    fn new(tr: Localizer, startup: Startup) -> Self {
        let mut notices = Vec::new();
        let scripts_dir = startup
            .paths
            .as_ref()
            .map(shapeit_settings::Paths::scripts_dir);
        // The first window of the process says where blanks are kept.
        if shapeit_document::blanks::folder().is_none() {
            shapeit_document::blanks::set_folder(
                startup
                    .paths
                    .as_ref()
                    .map(shapeit_settings::Paths::blanks_dir),
            );
        }
        let user_themes = match &startup.paths {
            Some(paths) => {
                let (themes, problems) = shapeit_ui_kit::user::load_dir(&paths.themes_dir());
                for (path, e) in problems {
                    notices.push(format!(
                        "{} {}",
                        tr.tr_args(
                            "theme-import-failed",
                            &[("reason", &format!("{}: {e}", path.display()))]
                        ),
                        tr.tr("theme-import-failed-next")
                    ));
                }
                themes
            }
            None => Vec::new(),
        };
        if let Some(LoadNotice::SetAside(path)) = &startup.load_notice {
            notices.push(tr.tr_args(
                "settings-set-aside",
                &[("path", &path.display().to_string())],
            ));
        }
        Self {
            tr,
            paths: startup.paths,
            settings: startup.settings,
            settings_open: false,
            notices,
            fixing: Default::default(),
            animations_allowed: false,
            clipboard: Vec::new(),
            ruler: false,
            thread_waits: None,
            toast: None,
            diagnostics: diagnostics::Diagnostics::default(),
            frames: frames::Frames::default(),
            sketch_places: sketch_places::Places::default(),
            scale_draft: None,
            shortcuts_open: false,
            capturing: None,
            under: None,
            about_open: false,
            updater: Updater::new(),
            user_themes,
            system_look: SystemLook::default(),
            theme_editor: None,
            focused: true,
            layout: LayoutMap::default(),
            help: None,
            report: None,
            viewport: ViewportPanel::default(),
            render: None,
            start_closed: false,
            start: start_ui::StartUi::default(),
            workspace: document::Workspace::new(),
            unsaved: None,
            quitting: false,
            frame_after_build: false,
            assets: startup.assets,
            examples: None,
            lesson_list: None,
            lesson: None,
            lessons_open: false,
            title: String::new(),
            bridge: bridge::Bridge::new(),
            chat: chat::ChatPanel::default(),
            secrets: std::sync::Arc::new(shapeit_secrets::SystemStore),
            headless: false,
            path_dialog: None,
            chat_key: String::new(),
            chat_key_saved: None,
            local_model: None,
            sketch: None,
            before_sketch: None,
            naming_step: None,
            feature: None,
            held: input_order::Held::default(),
            timeline_older: false,
            timeline_group: None,
            part_history: timeline::PartHistory::default(),
            edited: None,
            side_tab: sidebar::SideTab::default(),
            slow_open: false,
            variables_ui: sidebar::VariablesUi::default(),
            requirements_ui: requirements_ui::RequirementsUi::default(),
            recovery: recovery::Recovery::default(),
            versions_ui: versions_ui::VersionsUi::default(),
            parts: parts_ui::PartsUi::default(),
            blanks: blanks_ui::BlanksUi::default(),
            scripts: scripts_ui::ScriptsUi::new(scripts_dir),
            variants_ui: variants_ui::VariantsUi::default(),
            objects_ui: objects_ui::ObjectsUi::default(),
            grip: None,
            grip_pending: false,
            grip_closing: false,
            live: None,
            thread_seen: Default::default(),
            naming: None,
            naming_field: None,
            moving_panel: None,
            layout_epoch: 0,
            exchange: exchange_ui::ExchangeUi::default(),
            trace: None,
            enclosure: None,
            sheet: sheet_ui::SheetUi::default(),
            show: show_ui::ShowUi::default(),
            make: make_ui::MakeUi::default(),
            drawing: None,
            from_drawing: None,
            assembly: assembly_ui::AssemblyUi::default(),
            clash: clash_ui::ClashUi::default(),
            building: building_ui::BuildingUi::default(),
            machining: machining_ui::MachiningUi::default(),
            subd: subd_ui::SubdUi::default(),
            strength: strength_ui::StrengthUi::default(),
            pending_open: None,
            pending_export: None,
            repaint: std::sync::Arc::default(),
            measuring: startup.measure.clone().map(measure::Measuring::new),
        }
    }

    /// The palette on screen, like [`Self::apply_theme`].
    fn palette(&self, ctx: &egui::Context) -> shapeit_ui_kit::Palette {
        match &self.theme_editor {
            Some(editor) => shapeit_ui_kit::active_palette(
                ctx,
                &editor.draft.id,
                &self.settings.accent,
                self.system_look,
                std::slice::from_ref(&editor.draft),
            ),
            None => shapeit_ui_kit::active_palette(
                ctx,
                &self.settings.theme,
                &self.settings.accent,
                self.system_look,
                &self.user_themes,
            ),
        }
    }

    fn open_help(&mut self, article: &'static str) {
        match &mut self.help {
            Some(help) => help.article = article,
            None => self.help = Some(HelpWindow::new(article)),
        }
    }

    /// After a crash, the next start says so once.
    fn tell_about_crash(&mut self) {
        let Some(paths) = &self.paths else { return };
        if let Some((time, _)) = report::latest_crash(&report::crash_dir(&paths.data))
            && self.settings.crash_seen.is_none_or(|seen| seen < time)
        {
            self.notices.push(self.tr.tr("crash-last-time"));
            self.settings.crash_seen = Some(time);
            self.save_settings();
        }
    }

    /// The help article for what is on the screen.
    fn context_article(&self) -> &'static str {
        if self.theme_editor.is_some() {
            "themes"
        } else if self.settings_open {
            "settings"
        } else if self.updater.is_checking() {
            "updates"
        } else if self.sketch.is_some() {
            "sketch"
        } else if self.scripts.editor.is_some()
            || self.scripts.card.is_some()
            || self.blanks.card.is_some()
            || self.blanks.save.is_some()
            || self.parts.open
        {
            "parts"
        } else if self.start_closed {
            "viewport"
        } else {
            shapeit_help::DEFAULT
        }
    }

    fn open_report(&mut self) {
        let crash = self
            .paths
            .as_ref()
            .and_then(|p| report::latest_crash(&report::crash_dir(&p.data)))
            .map(|(_, text)| text);
        let facts = report::Facts {
            install: format!("{:?}", self.updater.kind),
            software_render: self.settings.software_render,
            language: match self.tr.language() {
                Language::Russian => "ru".to_owned(),
                Language::English => "en".to_owned(),
            },
            theme: self.settings.theme.clone(),
            crash,
            log: self.paths.as_ref().and_then(|p| diagnostics::tail(&p.data)),
        };
        let text = report::report_text(&facts, &shapeit_redact::Redactor::for_current_user());
        self.report = Some(ReportWindow::new(text));
    }

    fn export_settings(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(self.tr.tr("settings-file-filter"), &["toml"])
            .set_file_name("ShapeIt-settings.toml")
            .save_file()
        else {
            return;
        };
        let text = transfer::export(&self.settings, &self.user_themes);
        let message = match std::fs::write(&path, text) {
            Ok(()) => self.tr.tr_args(
                "settings-exported",
                &[("path", &path.display().to_string())],
            ),
            Err(e) => self
                .tr
                .tr_args("settings-export-failed", &[("reason", &e.to_string())]),
        };
        self.notices.push(message);
    }

    fn import_settings(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(self.tr.tr("settings-file-filter"), &["toml"])
            .pick_file()
        else {
            return;
        };
        let result = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| transfer::import(&text, &self.settings));
        match result {
            Ok(bundle) => {
                if let Some(paths) = &self.paths {
                    for theme in &bundle.themes {
                        let _ = shapeit_ui_kit::user::save(&paths.themes_dir(), theme);
                    }
                }
                for theme in bundle.themes {
                    self.user_themes.retain(|t| t.id != theme.id);
                    self.user_themes.push(theme);
                }
                self.user_themes.sort_by(|a, b| a.id.cmp(&b.id));
                self.settings = bundle.settings;
                self.tr = Localizer::new(language_of(&self.settings));
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.tr.tr("app-title")));
                self.save_settings();
                self.apply_theme(ctx);
                self.notices.push(self.tr.tr("settings-imported"));
            }
            Err(reason) => self.notices.push(format!(
                "{} {}",
                self.tr
                    .tr_args("settings-import-failed", &[("reason", &reason)]),
                self.tr.tr("settings-import-failed-next")
            )),
        }
    }

    fn read_system_look(&mut self) {
        let a = shapeit_system::appearance();
        self.system_look = SystemLook::new(a.accent.map(|c| (c.0, c.1, c.2)), a.high_contrast);
    }

    /// The automatic check on start: at most once a day, only if the user
    /// did not turn it off. A portable copy checks too, but only reports.
    fn start_update_check(&mut self, ctx: &egui::Context) {
        let now = updates::now();
        let due = shapeit_update::check_due(
            self.settings.updates.check,
            self.settings.updates.last_check,
            now,
        );
        if due && self.paths.is_some() {
            self.settings.updates.last_check = Some(now);
            self.save_settings();
            let skipped = self.settings.updates.skipped_version.clone();
            self.updater.check(ctx, skipped, false);
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        match &self.theme_editor {
            // The editor previews its draft.
            Some(editor) => shapeit_ui_kit::apply(
                ctx,
                &editor.draft.id,
                &self.settings.accent,
                self.system_look,
                std::slice::from_ref(&editor.draft),
            ),
            None => shapeit_ui_kit::apply(
                ctx,
                &self.settings.theme,
                &self.settings.accent,
                self.system_look,
                &self.user_themes,
            ),
        }
        self.apply_density(ctx);
    }

    /// Compact, usual or spacious controls, over the theme's style.
    fn apply_density(&self, ctx: &egui::Context) {
        let (height, gap, pad) = match self.settings.density {
            0 => (18.0, 4.0, 1.0),
            2 => (32.0, 10.0, 6.0),
            _ => return,
        };
        ctx.all_styles_mut(|style| {
            style.spacing.interact_size.y = height;
            style.spacing.item_spacing = egui::vec2(gap, gap);
            style.spacing.button_padding.y = pad;
        });
    }

    fn all_themes(&self) -> impl Iterator<Item = &ThemeSpec> {
        shapeit_ui_kit::builtin_themes()
            .iter()
            .chain(self.user_themes.iter())
    }

    /// The theme the editor starts from: the chosen one, or Light/Dark for
    /// `system`.
    fn editable_theme(&self, ctx: &egui::Context) -> Option<ThemeSpec> {
        let fallback = if ctx.theme() == egui::Theme::Dark {
            "dark"
        } else {
            "light"
        };
        self.all_themes()
            .find(|t| t.id == self.settings.theme)
            .or_else(|| self.all_themes().find(|t| t.id == fallback))
            .cloned()
    }

    fn theme_editor(&mut self, ctx: &egui::Context) {
        let Some(editor) = &mut self.theme_editor else {
            return;
        };
        let before = editor.draft.clone();
        let action = editor.show(ctx, &self.tr, &self.settings.accent);
        let changed = editor.draft != before;
        match action {
            EditorAction::None => {
                if changed {
                    self.apply_theme(ctx);
                }
            }
            EditorAction::Cancel => {
                self.theme_editor = None;
                self.apply_theme(ctx);
            }
            EditorAction::Save(theme) => {
                let Some(paths) = &self.paths else { return };
                match shapeit_ui_kit::user::save(&paths.themes_dir(), &theme) {
                    Ok(_) => {
                        self.user_themes.retain(|t| t.id != theme.id);
                        self.settings.theme = theme.id.clone();
                        self.user_themes.push(*theme);
                        self.user_themes.sort_by(|a, b| a.id.cmp(&b.id));
                        self.theme_editor = None;
                        self.save_settings();
                        self.apply_theme(ctx);
                    }
                    Err(e) => self.notices.push(
                        self.tr
                            .tr_args("theme-save-failed", &[("reason", &e.to_string())]),
                    ),
                }
            }
            EditorAction::Delete(id) => {
                if let Some(paths) = &self.paths
                    && let Err(e) = shapeit_ui_kit::user::delete(&paths.themes_dir(), &id)
                {
                    self.notices.push(
                        self.tr
                            .tr_args("theme-save-failed", &[("reason", &e.to_string())]),
                    );
                    return;
                }
                self.user_themes.retain(|t| t.id != id);
                if self.settings.theme == id {
                    self.settings.theme = SYSTEM_THEME.to_owned();
                    self.save_settings();
                }
                self.theme_editor = None;
                self.apply_theme(ctx);
            }
        }
    }

    fn import_theme(&mut self, ctx: &egui::Context) {
        let Some(result) = theme_editor::import(&self.tr) else {
            return;
        };
        let saved = result.and_then(|mut theme| {
            theme.id = shapeit_ui_kit::user::new_id(&theme.name_en, &self.user_themes);
            let paths = self.paths.as_ref().ok_or_else(String::new)?;
            shapeit_ui_kit::user::save(&paths.themes_dir(), &theme)
                .map(|_| theme)
                .map_err(|e| e.to_string())
        });
        match saved {
            Ok(theme) => {
                self.notices.push(
                    self.tr
                        .tr_args("theme-imported", &[("name", &self.theme_name(&theme))]),
                );
                self.settings.theme = theme.id.clone();
                self.user_themes.push(theme);
                self.user_themes.sort_by(|a, b| a.id.cmp(&b.id));
                self.save_settings();
                self.apply_theme(ctx);
            }
            Err(reason) => self.notices.push(format!(
                "{} {}",
                self.tr
                    .tr_args("theme-import-failed", &[("reason", &reason)]),
                self.tr.tr("theme-import-failed-next")
            )),
        }
    }

    fn save_settings(&mut self) {
        let Some(paths) = &self.paths else { return };
        let file = paths.settings_file();
        if let Err(e) = shapeit_settings::save(&file, &self.settings) {
            let folder = paths.config.display().to_string();
            self.notices.push(format!(
                "{} {}",
                self.tr
                    .tr_args("settings-save-failed", &[("reason", &e.to_string())]),
                self.tr
                    .tr_args("settings-save-failed-next", &[("path", &folder)]),
            ));
        }
    }

    pub(crate) fn viewport_action(&mut self, ctx: &egui::Context, action: ViewportAction) {
        match action {
            ViewportAction::Help => self.open_help("viewport"),
            ViewportAction::Pick { .. } if self.shelling() => {
                if let Some(at) = ctx.input(|i| i.pointer.interact_pos()) {
                    self.toggle_opening(at);
                }
            }
            ViewportAction::Pick { hit, add } => self.pick(hit, add),
            // Faces of the shell are opened one by one.
            ViewportAction::PickMany { .. } if self.shelling() => {}
            ViewportAction::ListUnder { at, hits } => self.list_under(at, hits),
            ViewportAction::PickMany { hits, add } => self.workspace.pick_many(&hits, add),
            ViewportAction::Command(id) => self.run_command(ctx, id),
            ViewportAction::Script(path) => {
                self.run_found(ctx, scripts_ui::Found::Script(path));
            }
            ViewportAction::Filter(filter) => self.workspace.filter = filter,
            ViewportAction::Island(places) => self.place_islands(&places),
            ViewportAction::SetSize(target, value) => self.set_size(target, value),
            ViewportAction::Handle(event) => self.handle_event(event),
            ViewportAction::Place(at, normal) => self.place(Some((at, normal))),
            ViewportAction::PathPoint(at) => self.path_point(at),
            ViewportAction::PickCurve(pick) => self.pick_curve(pick),
            ViewportAction::FitScan { scan, at } => self.fit_scan(scan, at),
            // Pinned sizes are kept in the document, not in its history.
            ViewportAction::PinSizes => {
                let pins = crate::size_labels::pins_of_selection(&self.workspace);
                self.workspace.editor.pins_mut().extend(pins);
            }
            ViewportAction::Unpin(n) => {
                let pins = self.workspace.editor.pins_mut();
                if n < pins.len() {
                    pins.remove(n);
                }
            }
            ViewportAction::UnpinAll => self.workspace.editor.pins_mut().clear(),
            // Showing and hiding is not a step of the history.
            ViewportAction::HideSelected => {
                for id in std::mem::take(&mut self.workspace.selection) {
                    self.workspace.editor.look_mut(id).hidden = true;
                }
                self.workspace.parts.clear();
            }
            ViewportAction::ShowAll => {
                let ids: Vec<_> = self.workspace.built.meshes.keys().copied().collect();
                for id in ids {
                    self.workspace.editor.look_mut(id).hidden = false;
                }
            }
        }
    }

    fn run_command(&mut self, ctx: &egui::Context, id: CommandId) {
        // Most commands work on the model: the start screen makes way.
        if !matches!(
            id,
            CommandId::Open
                | CommandId::OpenSettings
                | CommandId::ExportSettings
                | CommandId::ImportSettings
                | CommandId::Help
                | CommandId::About
                | CommandId::FindCommand
                | CommandId::CheckUpdates
                | CommandId::ReportProblem
                | CommandId::Lessons
                | CommandId::Cancel
                | CommandId::Quit
        ) {
            self.start_closed = true;
        }
        if self.run_document_command(ctx, id) {
            return;
        }
        match id {
            CommandId::OpenSettings => self.settings_open = true,
            CommandId::Lessons => self.lessons_open = true,
            CommandId::ToggleChat => self.chat.open = !self.chat.open,
            CommandId::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            CommandId::CheckUpdates => {
                let skipped = self.settings.updates.skipped_version.clone();
                self.updater.check(ctx, skipped, true);
            }
            CommandId::About => self.about_open = true,
            CommandId::Help => self.open_help(self.context_article()),
            CommandId::FindCommand => self.open_finder(),
            CommandId::ViewFrame => self.viewport.frame_all(self.workspace.frame_bounds()),
            CommandId::ViewFront => self.viewport.set_view(StandardView::Front),
            CommandId::ViewBack => self.viewport.set_view(StandardView::Back),
            CommandId::ViewRight => self.viewport.set_view(StandardView::Right),
            CommandId::ViewLeft => self.viewport.set_view(StandardView::Left),
            CommandId::ViewTop => self.viewport.set_view(StandardView::Top),
            CommandId::ViewBottom => self.viewport.set_view(StandardView::Bottom),
            CommandId::ViewIsometric => self.viewport.set_view(StandardView::Isometric),
            CommandId::ViewProjection => self.viewport.toggle_projection(),
            CommandId::ViewSection => self.toggle_section(),
            CommandId::Shortcuts => self.shortcuts_open = !self.shortcuts_open,
            CommandId::Measure => self.toggle_ruler(),
            CommandId::CopyObjects => self.copy_objects(ctx),
            CommandId::PasteObjects => self.paste_objects(),
            CommandId::ViewIsolate => self.isolate(false),
            CommandId::ViewSeeThrough => self.isolate(true),
            CommandId::FixBody => self.ask_to_fix(None),
            CommandId::ViewXray => self.workspace.xray = !self.workspace.xray,
            CommandId::ViewManipulator => {
                self.settings.manipulator = !self.settings.manipulator;
                // Turned on again it is the whole of it.
                self.viewport.body_tool = None;
                self.save_settings();
            }
            CommandId::ViewElements => self.viewport.elements = !self.viewport.elements,
            CommandId::ViewSizes => {
                self.settings.show_sizes = !self.settings.show_sizes;
                self.save_settings();
            }
            CommandId::ViewNormalTo => self.look_at_face(),
            CommandId::ReportProblem => self.open_report(),
            CommandId::ExportSettings => self.export_settings(),
            CommandId::ImportSettings => self.import_settings(ctx),
            // The document's commands, handled above.
            _ => {}
        }
    }

    fn theme_name(&self, theme: &ThemeSpec) -> String {
        match self.tr.language() {
            Language::Russian => theme.name_ru.clone(),
            Language::English => theme.name_en.clone(),
        }
    }

    /// Keys and mouse of the chosen preset.
    pub(crate) fn preset(&self) -> shapeit_commands::Preset {
        shapeit_commands::Preset::from_id(&self.settings.preset)
    }

    /// The choice of key preset, in the settings and on the start card.
    fn preset_choice(&mut self, ui: &mut egui::Ui, label: egui::Id) -> bool {
        let current = self.tr.tr(self.preset().label_key());
        let mut changed = false;
        egui::ComboBox::from_id_salt(("preset", label))
            .selected_text(current)
            .show_ui(ui, |ui| {
                for preset in shapeit_commands::Preset::ALL {
                    changed |= ui
                        .selectable_value(
                            &mut self.settings.preset,
                            preset.id().to_owned(),
                            self.tr.tr(preset.label_key()),
                        )
                        .changed();
                }
            })
            .response
            .labelled_by(label);
        changed
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        // A lesson step lights up its command and the menu holding it.
        let lit = self.lesson_highlight();
        let ring = egui::Stroke::new(2.0, self.palette(ui.ctx()).accent);
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in Menu::ALL {
                let response = ui.menu_button(self.tr.tr(menu.label_key()), |ui| {
                    let room = (ui.ctx().content_rect().height() - 90.0).max(160.0);
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .show(ui, |ui| {
                            let mut shown = Vec::new();
                            for command in COMMANDS.iter().filter(|c| c.menu == menu) {
                                let Some(group) = submenu_key(command.id) else {
                                    chosen = self
                                        .menu_item(ui, command, lit.as_deref(), ring)
                                        .or(chosen);
                                    continue;
                                };
                                // The whole group stands where its first
                                // command would.
                                if shown.contains(&group) {
                                    continue;
                                }
                                shown.push(group);
                                let holds_lit = COMMANDS.iter().any(|c| {
                                    lit.as_deref() == Some(c.id.name())
                                        && submenu_key(c.id) == Some(group)
                                });
                                let sub = ui.menu_button(self.tr.tr(group), |ui| {
                                    for command in COMMANDS.iter().filter(|c| {
                                        c.menu == menu && submenu_key(c.id) == Some(group)
                                    }) {
                                        chosen = self
                                            .menu_item(ui, command, lit.as_deref(), ring)
                                            .or(chosen);
                                    }
                                });
                                if holds_lit {
                                    ui.painter().rect_stroke(
                                        sub.response.rect.expand(1.0),
                                        4.0,
                                        ring,
                                        egui::StrokeKind::Outside,
                                    );
                                }
                            }
                        });
                    if menu == Menu::View {
                        ui.separator();
                        self.units_menu(ui);
                    }
                });
                if COMMANDS
                    .iter()
                    .any(|c| c.menu == menu && lit.as_deref() == Some(c.id.name()))
                {
                    ui.painter().rect_stroke(
                        response.response.rect.expand(1.0),
                        4.0,
                        ring,
                        egui::StrokeKind::Outside,
                    );
                }
            }
        });
        if let Some(id) = chosen {
            self.run_command(ui.ctx(), id);
        }
    }

    fn menu_item(
        &self,
        ui: &mut egui::Ui,
        command: &shapeit_commands::Command,
        lit: Option<&str>,
        ring: egui::Stroke,
    ) -> Option<CommandId> {
        let mac = cfg!(target_os = "macos");
        let mut button = egui::Button::new(self.tr.tr(command.label_key));
        if let Some(s) = self.shortcut(command.id) {
            button = button.shortcut_text(s.label_in(mac, &self.layout));
        }
        let item = ui.add(button);
        if lit == Some(command.id.name()) {
            ui.painter()
                .rect_stroke(item.rect.expand(1.0), 4.0, ring, egui::StrokeKind::Outside);
        }
        item.clicked().then_some(command.id)
    }

    /// Plan Д-41: the tool rail; a column at a side, a row above or below.
    fn toolbar(&mut self, ui: &mut egui::Ui, palette: &shapeit_ui_kit::Palette, upright: bool) {
        let mut chosen = None;
        let mut groups = |app: &mut Self, ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            for (n, group) in toolbar::RAIL.iter().enumerate() {
                if n > 0 {
                    ui.separator();
                }
                for entry in *group {
                    if app.hidden_on_rail(entry) {
                        continue;
                    }
                    chosen = app.rail_entry(ui, palette, entry).or(chosen);
                }
            }
        };
        if upright {
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(
                    egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden,
                )
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| groups(self, ui));
                });
        } else {
            ui.horizontal_wrapped(|ui| groups(self, ui));
        }
        if let Some(id) = chosen {
            self.run_command(ui.ctx(), id);
        }
    }

    /// Whether the user took the entry off the rail.
    fn hidden_on_rail(&self, entry: &toolbar::Entry) -> bool {
        matches!(entry, toolbar::Entry::One(id)
            if self.settings.hidden_tools.iter().any(|n| n == id.name()))
    }

    fn rail_show_all(&mut self, ui: &mut egui::Ui) {
        if !self.settings.hidden_tools.is_empty()
            && ui.button(self.tr.tr("rail-show-all")).clicked()
        {
            self.settings.hidden_tools.clear();
            self.save_settings();
            ui.close();
        }
    }

    /// Whether a command of the rail can run now.
    fn runs_now(&self, id: CommandId) -> bool {
        match id {
            CommandId::Union | CommandId::Subtract | CommandId::Intersect => {
                self.workspace.selection.len() >= 2
            }
            _ => true,
        }
    }

    fn rail_entry(
        &mut self,
        ui: &mut egui::Ui,
        palette: &shapeit_ui_kit::Palette,
        entry: &toolbar::Entry,
    ) -> Option<CommandId> {
        let mac = cfg!(target_os = "macos");
        let lit = self.lesson_highlight();
        let labels = self.settings.rail_labels;
        let mut chosen = None;
        match entry {
            toolbar::Entry::One(id) => {
                let id = *id;
                let command = shapeit_commands::find(id)?;
                let name = self.tr.tr(command.label_key);
                let tip = match self.shortcut(id) {
                    Some(s) => format!("{name}  ({})", s.label_in(mac, &self.layout)),
                    None => name.clone(),
                };
                let response = toolbar::button(
                    ui,
                    palette,
                    id,
                    &name,
                    &self.tr.tr(toolbar::short_key(id)),
                    &tip,
                    self.runs_now(id),
                    labels,
                    lit.as_deref() == Some(id.name()),
                );
                if response.clicked() {
                    chosen = Some(id);
                }
                response.context_menu(|ui| {
                    if ui.button(self.tr.tr("rail-hide")).clicked() {
                        self.settings.hidden_tools.push(id.name().to_owned());
                        self.save_settings();
                        ui.close();
                    }
                    self.rail_show_all(ui);
                });
            }
            toolbar::Entry::Many {
                icon,
                name_key,
                short_key,
                commands,
            } => {
                let name = self.tr.tr(name_key);
                let holds_lit = commands.iter().any(|c| lit.as_deref() == Some(c.name()))
                    || (self.viewport.realistic && commands.contains(&CommandId::ViewRealistic));
                let response = toolbar::button(
                    ui,
                    palette,
                    *icon,
                    &name,
                    &self.tr.tr(short_key),
                    &name,
                    true,
                    labels,
                    holds_lit,
                );
                // A corner mark: more behind.
                let corner = response.rect.right_bottom() - egui::vec2(3.0, 3.0);
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![
                        corner,
                        corner - egui::vec2(6.0, 0.0),
                        corner - egui::vec2(0.0, 6.0),
                    ],
                    palette.text_muted,
                    egui::Stroke::NONE,
                ));
                egui::Popup::menu(&response).show(|ui| {
                    for &id in *commands {
                        let Some(command) = shapeit_commands::find(id) else {
                            continue;
                        };
                        let mut button = egui::Button::new(self.tr.tr(command.label_key));
                        if let Some(s) = self.shortcut(id) {
                            button = button.shortcut_text(s.label_in(mac, &self.layout));
                        }
                        if ui.add_enabled(self.runs_now(id), button).clicked() {
                            chosen = Some(id);
                        }
                    }
                });
            }
        }
        chosen
    }

    /// The row above everything: menus, the document, finding a command,
    /// undo and redo, the chat and the settings.
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let size = egui::vec2(ui.available_width(), 30.0);
        // Laid from the right, so that the menus, which take all the width
        // left to them, come last.
        ui.allocate_ui_with_layout(
            size,
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let can_undo = self.workspace.editor.undo_label().is_some();
                let can_redo = self.workspace.editor.redo_label().is_some();
                let palette = self.palette(ui.ctx());
                for (on, id) in [
                    (true, CommandId::OpenSettings),
                    (true, CommandId::ToggleChat),
                    (can_redo, CommandId::Redo),
                    (can_undo, CommandId::Undo),
                ] {
                    let name = self.tr.tr(top_key(id));
                    if toolbar::small_button(ui, &palette, id, &name, on).clicked() {
                        chosen = Some(id);
                    }
                }
                // In a narrow window the menus come first.
                let room = ui.available_width() - 320.0;
                if room > 120.0 {
                    let text = self.tr.tr("top-search");
                    let search = egui::Button::new(egui::RichText::new(&text).weak())
                        .min_size(egui::vec2(240.0_f32.min(room), 28.0));
                    if ui.add(search).clicked() {
                        chosen = Some(CommandId::FindCommand);
                    }
                }
                let room = ui.available_width() - 320.0;
                if room > 80.0 {
                    ui.add_space(8.0);
                    ui.scope(|ui| {
                        ui.set_max_width(room);
                        ui.add(
                            egui::Label::new(egui::RichText::new(&self.title).strong()).truncate(),
                        );
                    });
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    self.menu_bar(ui);
                });
            },
        );
        if let Some(id) = chosen {
            self.run_command(ui.ctx(), id);
        }
    }

    /// Plan §2.7: a file of a newer ShapeIt is shown read-only, with why and
    /// a way to update.
    fn newer_file_bar(&mut self, ui: &mut egui::Ui) {
        let Some(newer) = &self.workspace.newer else {
            return;
        };
        let version = newer
            .application
            .strip_prefix("ShapeIt ")
            .filter(|v| !v.is_empty())
            .map_or_else(
                || format!("{} {}", self.tr.tr("file-newer-schema"), newer.schema),
                str::to_owned,
            );
        let text = self
            .tr
            .tr_args("file-newer-opened", &[("version", &version)]);
        let mut check = false;
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(ui.visuals().warn_fg_color, text);
            check = ui.button(self.tr.tr("file-newer-check")).clicked();
        });
        if check {
            self.run_command(ui.ctx(), CommandId::CheckUpdates);
        }
    }

    /// The notices lie over the view, so that one coming or going does not
    /// move the picture.
    fn notices_over(&mut self, ctx: &egui::Context, view: egui::Rect) {
        if self.notices.is_empty() && self.fixing.offer.is_none() {
            return;
        }
        // Below the bar of a sketch and the «show all» button.
        let mut at = egui::pos2(view.center().x, view.top() + 56.0);
        // Under the card of a long rebuild, which stands in the same place.
        let progress =
            egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("progress-card"));
        if let Some(rect) = ctx.memory(|m| {
            (m.areas().visible_last_frame(&progress))
                .then(|| m.area_rect(progress.id))
                .flatten()
        }) {
            at.y = rect.bottom() + 8.0;
        }
        egui::Area::new(egui::Id::unique("notices"))
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((view.width() - 48.0).clamp(240.0, 640.0));
                    self.notices(ui);
                });
            });
    }

    fn notices(&mut self, ui: &mut egui::Ui) {
        if let Some(body) = self.fixing.offer {
            let name = self.object_name(body);
            ui.horizontal_wrapped(|ui| {
                ui.label(self.tr.tr_args("fix-offer", &[("name", &name)]));
                if ui.button(self.tr.tr("fix-do-ask")).clicked() {
                    self.ask_to_fix(Some(body));
                }
                if ui.button(self.tr.tr("fix-later")).clicked() {
                    self.fixing.offer = None;
                }
            });
        }
        // The same complaint again is shown once.
        let mut said = std::collections::HashSet::new();
        let mut dismissed = None;
        for text in self.notices.iter().filter(|text| said.insert(*text)) {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, text);
                if ui.button(self.tr.tr("notice-dismiss")).clicked() {
                    dismissed = Some(text.clone());
                }
            });
        }
        if let Some(gone) = dismissed {
            self.notices.retain(|text| *text != gone);
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut changed = false;
        let mut language_changed = false;
        let mut changed_updates = false;
        let mut edit_theme = false;
        let mut import_theme = false;
        crate::modal::window(ctx, self.tr.tr("settings-title"), &mut open)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("settings-grid")
                    .num_columns(2)
                    .spacing([16.0, 12.0])
                    .show(ui, |ui| {
                        let theme_label = ui.label(self.tr.tr("settings-theme")).id;
                        let current = self
                            .all_themes()
                            .find(|t| t.id == self.settings.theme)
                            .map_or_else(|| self.tr.tr("theme-system"), |t| self.theme_name(t));
                        let themes: Vec<(String, String)> = self
                            .all_themes()
                            .map(|t| (t.id.clone(), self.theme_name(t)))
                            .collect();
                        let system_name = self.tr.tr("theme-system");
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.settings.theme,
                                        SYSTEM_THEME.to_owned(),
                                        system_name,
                                    )
                                    .changed();
                                for (id, name) in themes {
                                    changed |= ui
                                        .selectable_value(&mut self.settings.theme, id, name)
                                        .changed();
                                }
                            })
                            .response
                            .labelled_by(theme_label);
                        ui.end_row();

                        ui.label("");
                        ui.horizontal(|ui| {
                            if ui.button(self.tr.tr("theme-edit")).clicked() {
                                edit_theme = true;
                            }
                            if ui.button(self.tr.tr("theme-import")).clicked() {
                                import_theme = true;
                            }
                        });
                        ui.end_row();

                        ui.label(self.tr.tr("settings-accent"));
                        let fixed = self
                            .all_themes()
                            .any(|t| t.id == self.settings.theme && t.colors.accent.is_some());
                        let system_accent = self.tr.tr("accent-system");
                        ui.add_enabled_ui(!fixed, |ui| {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.settings.accent,
                                        SYSTEM_ACCENT.to_owned(),
                                        system_accent,
                                    )
                                    .changed();
                                for accent in shapeit_ui_kit::accents() {
                                    let name = match self.tr.language() {
                                        Language::Russian => &accent.name_ru,
                                        Language::English => &accent.name_en,
                                    };
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.settings.accent,
                                            accent.id.clone(),
                                            name,
                                        )
                                        .changed();
                                }
                            });
                        })
                        .response
                        .on_disabled_hover_text(self.tr.tr("settings-accent-fixed"));
                        ui.end_row();

                        ui.label(self.tr.tr("settings-language"));
                        ui.horizontal(|ui| {
                            let options = [
                                (String::new(), self.tr.tr("language-system")),
                                ("ru".to_owned(), Language::Russian.native_name().to_owned()),
                                ("en".to_owned(), Language::English.native_name().to_owned()),
                            ];
                            for (value, label) in options {
                                language_changed |= ui
                                    .selectable_value(&mut self.settings.language, value, label)
                                    .changed();
                            }
                        });
                        ui.end_row();

                        let label = ui
                            .label(self.tr.tr("settings-preset"))
                            .on_hover_text(self.tr.tr("settings-preset-hint"))
                            .id;
                        changed_updates |= self.preset_choice(ui, label);
                        ui.end_row();

                        let label = ui.label(self.tr.tr("settings-decimals"));
                        changed_updates |= ui
                            .add(egui::Slider::new(&mut self.settings.decimals, 0..=6))
                            .labelled_by(label.id)
                            .changed();
                        ui.end_row();

                        let label = ui.label(self.tr.tr("settings-scale")).id;
                        // Applied when the slider is let go: resizing the
                        // window under the pointer would fight the drag.
                        let mut scale = self.scale_draft.unwrap_or(self.settings.ui_scale);
                        let slider = ui
                            .add(
                                egui::Slider::new(&mut scale, 75..=200)
                                    .step_by(5.0)
                                    .suffix(" %"),
                            )
                            .labelled_by(label);
                        if slider.dragged() {
                            self.scale_draft = Some(scale);
                        } else if scale != self.settings.ui_scale {
                            self.scale_draft = None;
                            self.settings.ui_scale = scale;
                            changed_updates = true;
                        }
                        ui.end_row();

                        ui.label(self.tr.tr("settings-density"));
                        ui.horizontal(|ui| {
                            for (value, text) in [
                                (0, self.tr.tr("density-compact")),
                                (1, self.tr.tr("density-usual")),
                                (2, self.tr.tr("density-spacious")),
                            ] {
                                if ui
                                    .selectable_value(&mut self.settings.density, value, text)
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();

                        let label = ui
                            .label(self.tr.tr("settings-history"))
                            .on_hover_text(self.tr.tr("settings-history-hint"))
                            .id;
                        ui.vertical(|ui| {
                            changed_updates |= ui
                                .add(egui::Slider::new(&mut self.settings.history_steps, 5..=200))
                                .labelled_by(label)
                                .changed();
                            if self.settings.history_steps > 20 {
                                ui.label(
                                    egui::RichText::new(self.tr.tr("settings-history-slow"))
                                        .small(),
                                );
                            }
                        });
                        ui.end_row();

                        let label = ui.label(self.tr.tr("settings-frames")).id;
                        changed_updates |= ui
                            .checkbox(&mut self.settings.show_frames, "")
                            .labelled_by(label)
                            .changed();
                        ui.end_row();

                        for (key, value, range) in [
                            (
                                self.tr.tr("settings-handle-size"),
                                &mut self.settings.handle_size,
                                60..=200,
                            ),
                            (
                                self.tr.tr("settings-handle-width"),
                                &mut self.settings.handle_width,
                                50..=250,
                            ),
                        ] {
                            let label = ui
                                .label(key)
                                .on_hover_text(self.tr.tr("settings-handle-hint"))
                                .id;
                            changed_updates |= ui
                                .add(egui::Slider::new(value, range).suffix(" %"))
                                .labelled_by(label)
                                .changed();
                            ui.end_row();
                        }

                        ui.label(self.tr.tr("settings-union-history"));
                        ui.horizontal(|ui| {
                            for (value, text) in [
                                ("", self.tr.tr("union-history-ask")),
                                (fix_ui::REMOVE, self.tr.tr("union-history-remove")),
                                (fix_ui::KEEP, self.tr.tr("union-history-keep")),
                            ] {
                                let on = self.settings.union_history == value;
                                if ui.selectable_label(on, text).clicked() && !on {
                                    self.settings.union_history = value.to_owned();
                                    changed_updates = true;
                                }
                            }
                        });
                        ui.end_row();

                        let label = ui
                            .label(self.tr.tr("settings-fix-after"))
                            .on_hover_text(self.tr.tr("settings-fix-after-hint"))
                            .id;
                        changed_updates |= ui
                            .add(egui::Slider::new(
                                &mut self.settings.fix_after_seconds,
                                0..=300,
                            ))
                            .labelled_by(label)
                            .changed();
                        ui.end_row();

                        ui.label(self.tr.tr("settings-graphics"));
                        changed_updates |= ui
                            .checkbox(
                                &mut self.settings.software_render,
                                self.tr.tr("settings-software-render"),
                            )
                            .on_hover_text(self.tr.tr("settings-software-render-hint"))
                            .changed();
                        ui.end_row();

                        let label = ui.label(self.tr.tr("settings-chat-address"));
                        changed_updates |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.settings.chat.address)
                                    .hint_text("https://api.openai.com/v1")
                                    .desired_width(260.0),
                            )
                            .labelled_by(label.id)
                            .on_hover_text(self.tr.tr("settings-chat-address-hint"))
                            .changed();
                        ui.end_row();

                        let label = ui.label(self.tr.tr("settings-chat-model"));
                        changed_updates |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.settings.chat.model)
                                    .desired_width(260.0),
                            )
                            .labelled_by(label.id)
                            .changed();
                        ui.end_row();

                        let label = ui.label(self.tr.tr("settings-chat-key"));
                        self.chat_key_row(ui, label.id);
                        ui.end_row();

                        ui.label(self.tr.tr("settings-mcp"));
                        changed_updates |= ui
                            .checkbox(
                                &mut self.settings.accept_external,
                                self.tr.tr("settings-accept-external"),
                            )
                            .on_hover_text(self.tr.tr("settings-accept-external-hint"))
                            .changed();
                        ui.end_row();

                        ui.label(self.tr.tr("menu-help"));
                        changed_updates |= ui
                            .checkbox(
                                &mut self.settings.updates.check,
                                self.tr.tr("settings-check-updates"),
                            )
                            .changed();
                        ui.end_row();
                    });
                if let Some(paths) = &self.paths {
                    ui.add_space(8.0);
                    ui.weak(self.tr.tr_args(
                        "settings-saved-elsewhere",
                        &[("path", &paths.settings_file().display().to_string())],
                    ));
                }
            });
        self.settings_open = open;

        if language_changed {
            self.tr = Localizer::new(language_of(&self.settings));
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.tr.tr("app-title")));
        }
        if changed {
            self.apply_theme(ctx);
        }
        if changed || language_changed || changed_updates {
            self.save_settings();
        }
        if edit_theme && let Some(base) = self.editable_theme(ctx) {
            self.theme_editor = Some(ThemeEditor::new(&base, &self.tr, &self.user_themes));
            self.apply_theme(ctx);
        }
        if import_theme {
            self.import_theme(ctx);
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let mut open = self.about_open;
        crate::modal::window(ctx, self.tr.tr("about-title"), &mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.heading(self.tr.tr("app-title"));
                ui.label(
                    self.tr
                        .tr_args("about-version", &[("version", env!("CARGO_PKG_VERSION"))]),
                );
                ui.add_space(8.0);
                ui.label(self.tr.tr("about-license"));
                ui.label(self.tr.tr("about-privacy"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let base = "https://github.com/Crazymoralfreak/ShapeIt/blob/master/";
                    let link = |file: &str| format!("{base}{file}");
                    ui.hyperlink_to(self.tr.tr("about-link-privacy"), link("PRIVACY.md"));
                    ui.hyperlink_to(self.tr.tr("about-link-license"), link("LICENSE"));
                    ui.hyperlink_to(self.tr.tr("about-link-notice"), link("NOTICE"));
                });
            });
        self.about_open = open;
    }
}

impl eframe::App for ShapeItApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.held.order(input) {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(seconds) = frame.info().cpu_usage {
            let now = ui.input(|i| i.time);
            self.note_frame(now, seconds);
        }
        self.draw(ui);
        self.note_doing(ui.ctx());
    }
}

impl ShapeItApp {
    /// One frame of the whole window; separate from `eframe::App` so tests
    /// can drive it without a real window.
    fn draw(&mut self, ui: &mut egui::Ui) {
        self.viewport.animate = self.animations_allowed && self.settings.animations;
        // A sketch done with, however it ended, gives the view back.
        if self.sketch.is_none()
            && let Some(before) = self.before_sketch.take()
        {
            self.viewport.return_to(before);
        }
        let look =
            handles::Look::from_settings(self.settings.handle_size, self.settings.handle_width);
        self.viewport.handle_look = look;
        self.viewport.manipulator = self.settings.manipulator;
        self.viewport.filter_slot = islands::Slot::of(&self.settings, islands::Isle::Filter);
        self.viewport.switch_slot = islands::Slot::of(&self.settings, islands::Isle::Switches);
        // The drag is shown on the old picture only: the frame the new mesh
        // is in, it stands there by itself.
        if let Some((body, mesh, _)) = &self.live {
            let same = self
                .workspace
                .built
                .meshes
                .get(body)
                .is_some_and(|m| Arc::ptr_eq(m, mesh));
            if !same || (self.grip.is_none() && !self.workspace.busy()) {
                self.live = None;
            }
        }
        self.viewport.moved = self.live.as_ref().map(|(body, _, matrix)| {
            // Its children go along, as they will in the step.
            let family = self.workspace.document().family(&[*body]);
            shapeit_render::viewport::Moved {
                bodies: (family.into_iter())
                    .map(|id| canvas::key(id, canvas::BODY))
                    .collect(),
                matrix: matrix.as_mat4().to_cols_array_2d(),
            }
        });
        self.viewport.manipulator_free = self.feature.as_ref().is_none_or(|card| {
            use feature_card::Kind;
            matches!(
                card.kind,
                Kind::Move { .. } | Kind::Rotate { .. } | Kind::Scale { .. }
            )
        });
        if let Some(sketch) = &mut self.sketch {
            sketch.handle_look = look;
        }
        let zoom = self.settings.ui_scale.clamp(75, 200) as f32 / 100.0;
        if (ui.ctx().zoom_factor() - zoom).abs() > 1e-3 {
            ui.ctx().set_zoom_factor(zoom);
        }
        let ctx = ui.ctx().clone();
        let _ = self.repaint.set(ctx.clone());
        self.take_dropped(&ctx);
        self.poll_exchange();
        if let Some(path) = self.pending_open.take() {
            self.ask_or(model_ui::Pending::Open(path), &ctx);
        }
        if let Some(done) = self.measuring.as_mut().and_then(|m| m.frame(&ctx)) {
            let (out, results) = done;
            if let Err(e) = std::fs::write(&out, results.to_json()) {
                eprintln!("{}: {e}", out.display());
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && !self.focused {
            self.read_system_look();
            self.apply_theme(&ctx);
        }
        self.focused = focused;
        ctx.input(|i| self.layout.observe(&i.events));
        self.guard_close(&ctx);
        self.workspace
            .keep_steps(self.settings.history_steps as usize);
        let built = self.workspace.poll(&ctx);
        if let Some(e) = self.workspace.take_save_error() {
            self.file_error(&e);
        }
        // A union waits for its body, however the result was taken up.
        if !self.workspace.busy() {
            self.joined_built();
        }
        if built && !self.workspace.busy() {
            self.offer_to_fix();
        }
        if built && self.frame_after_build && !self.workspace.busy() {
            self.frame_after_build = false;
            self.viewport.frame_all(self.workspace.bounds());
        }
        self.note_diagnostics();
        self.serve_clients(&ctx);
        let title = self.workspace.title();
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        let typing = ctx.egui_wants_keyboard_input()
            || self
                .sketch
                .as_ref()
                .is_some_and(sketch_mode::SketchMode::wants_keys);
        let preset = self.preset();
        self.viewport.navigation = preset.navigation();
        self.capture_keys(&ctx);
        let typing = typing || self.capturing.is_some();
        let hits = ctx.input(|i| shapeit_commands::triggered_by(i, typing, |id| self.shortcut(id)));
        // With the manipulator on its keys serve whatever is picked of a
        // body; with it off, only bodies taken whole.
        let bodies = self.sketch.is_none()
            && !self.workspace.selection.is_empty()
            && (self.workspace.parts.is_empty()
                || (self.settings.manipulator
                    && handles::body_of_selection(&self.workspace).is_some()));
        for id in shapeit_commands::chosen(hits, bodies) {
            // W means nothing else, so it brings the manipulator even for a
            // part picked while the manipulator is off.
            let asked = bodies || (id == CommandId::MoveBody && self.sketch.is_none());
            if !(asked && id.for_whole_bodies() && self.manipulator_key(id)) {
                self.run_command(&ctx, id);
            }
        }
        // The window hands Ctrl+C and Ctrl+V over as copy and paste, not as
        // keys.
        if !typing && self.sketch.is_none() {
            let (copy, paste) = ctx.input(|i| {
                (
                    i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                    i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))),
                )
            });
            if copy && !(self.workspace.selection.is_empty() && self.workspace.parts.is_empty()) {
                self.run_command(&ctx, CommandId::CopyObjects);
            }
            if paste {
                self.run_command(&ctx, CommandId::PasteObjects);
            }
        }
        // Another tool taken up: the thread no longer waits for a face.
        if self.sketch.is_some()
            || self.feature.is_some()
            || self.viewport.placing.is_some()
            || self.ruler
        {
            self.stop_waiting_for_thread();
        }
        // Enter puts a primitive being placed beside the other bodies.
        if self.viewport.placing.is_some()
            && !typing
            && ctx.input(|i| i.key_pressed(egui::Key::Enter))
        {
            self.place(None);
        }
        if self.viewport.path.is_some() && !typing && ctx.input(|i| i.key_pressed(egui::Key::Enter))
        {
            self.finish_path(false);
        }
        let palette = self.palette(&ctx);
        egui::Panel::top("menu").show(ui, |ui| {
            self.top_bar(ui);
            self.newer_file_bar(ui);
            self.proposal_bar(ui, &palette);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_line(ui));
        let start = self.start_screen_shown();
        if start {
            self.start_screen(ui, &palette);
        }
        if !start && self.settings.toolbar {
            self.dock(ui, &palette, layout::PanelId::Tools);
        }
        if !start {
            self.dock(ui, &palette, layout::PanelId::Objects);
        }
        if !start && self.chat.open {
            self.dock(ui, &palette, layout::PanelId::Chat);
        }
        // Both stay while a sketch is drawn and while nothing is chosen: a
        // panel that came and went moved the picture in the view each time.
        if !start {
            self.dock(ui, &palette, layout::PanelId::Properties);
        }
        if !start && self.settings.timeline {
            self.dock(ui, &palette, layout::PanelId::History);
        }
        // Where the cards go while the start screen stands in for the view.
        let mut viewport_rect = ctx.content_rect();
        let mut actions = Vec::new();
        self.viewport.scripts = self.saved_scripts();
        if !start {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    viewport_rect = ui.max_rect();
                    let sizes = units::Sizes {
                        units: self.workspace.document().units,
                        decimals: usize::from(self.settings.decimals.min(6)),
                        tr: &self.tr,
                    };
                    self.viewport.grid_plane = self.sketch_grid();
                    actions = self.viewport.show(
                        ui,
                        self.render.as_ref(),
                        &palette,
                        &self.tr,
                        &self.workspace,
                        self.sketch.is_some(),
                        self.settings.show_sizes.then_some(&sizes),
                    );
                    self.sketch_frame(ui, &palette);
                    self.feature_frame(ui, &palette);
                    self.context_bar(ui, viewport_rect, &palette);
                    self.progress_card(ui, viewport_rect, &palette);
                });
        }
        for action in actions {
            self.viewport_action(&ctx, action);
        }
        if !start {
            self.view_cards(&ctx, viewport_rect, &palette);
            self.hint_overlay(&ctx, viewport_rect, &palette);
            self.toast_overlay(&ctx, viewport_rect);
        }
        self.notices_over(&ctx, viewport_rect);
        self.shortcuts_window(&ctx);
        self.parts_window(&ctx, viewport_rect);
        self.export_card(&ctx, viewport_rect);
        self.import_report(&ctx, viewport_rect);
        self.fit_card(&ctx, viewport_rect);
        self.compare_window(&ctx);
        self.flat_window(&ctx);
        self.nest_window(&ctx);
        self.show_frame(&ctx, viewport_rect);
        self.make_frame(&ctx, viewport_rect);
        self.assembly_card(&ctx, viewport_rect);
        self.clash_card(&ctx, viewport_rect);
        self.building_card(&ctx, viewport_rect);
        self.machining_card(&ctx, viewport_rect);
        self.subd_card(&ctx, viewport_rect);
        self.strength_card(&ctx, viewport_rect);
        let shown = self.workspace.heat.as_ref().map(|h| h.run);
        self.show_heat();
        if shown != self.workspace.heat.as_ref().map(|h| h.run) {
            ctx.request_repaint();
        }
        self.drawing_window(&ctx);
        self.drawing_check_window(&ctx);
        self.trace_window(&ctx);
        self.enclosure_window(&ctx);
        self.part_card(&ctx, viewport_rect);
        self.frame_card(&ctx, viewport_rect);
        self.blank_card(&ctx, viewport_rect);
        self.save_blank_dialog(&ctx);
        self.blank_delete_dialog(&ctx);
        self.script_card(&ctx, viewport_rect);
        self.script_editor(&ctx);
        self.command_finder(&ctx);
        self.lesson_card(&ctx, viewport_rect);
        self.lessons_window(&ctx);
        self.slow_window(&ctx);
        self.recovery_card(&ctx, &palette);
        self.versions_window(&ctx);
        self.autosave(&ctx);
        self.unsaved_dialog(&ctx);
        self.fix_dialog(&ctx);
        self.joined_dialog(&ctx);
        let palette = self.palette(&ctx);
        self.frame_figures(&ctx, &palette);
        self.carry_panel(&ctx, &palette);
        self.settings_window(&ctx);
        self.path_dialog_window(&ctx);
        self.about_window(&ctx);
        self.theme_editor(&ctx);
        if let Some(help) = &mut self.help
            && !help.show(&ctx, &self.tr)
        {
            self.help = None;
        }
        if let Some(report) = &mut self.report
            && !report.show(&ctx, &self.tr)
        {
            self.report = None;
        }
        if let Some(Decision::Skip(version)) = self.updater.show(&ctx, &self.tr) {
            self.settings.updates.skipped_version = Some(version);
            self.save_settings();
        }
    }
}

/// The document's units and whether sizes are shown.
impl ShapeItApp {
    fn units_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button(self.tr.tr("menu-reset-layout")).clicked() {
            self.reset_layout();
        }
        let mut changed = ui
            .checkbox(&mut self.settings.toolbar, self.tr.tr("menu-toolbar"))
            .changed();
        changed |= ui
            .add_enabled(
                self.settings.toolbar,
                egui::Checkbox::new(
                    &mut self.settings.rail_labels,
                    self.tr.tr("menu-toolbar-labels"),
                ),
            )
            .changed();
        changed |= ui
            .add(egui::Checkbox::new(
                &mut self.settings.timeline,
                self.tr.tr("menu-timeline"),
            ))
            .changed();
        changed |= ui
            .checkbox(
                &mut self.settings.animations,
                self.tr.tr("setting-animations"),
            )
            .changed();
        if ui.button(self.tr.tr("menu-slow")).clicked() {
            self.slow_open = true;
            ui.close();
        }
        if changed {
            self.save_settings();
        }
        if ui
            .checkbox(&mut self.settings.show_sizes, self.tr.tr("menu-show-sizes"))
            .changed()
        {
            self.save_settings();
        }
        ui.menu_button(self.tr.tr("menu-units"), |ui| {
            let current = self.workspace.document().units;
            for units in shapeit_document::Units::ALL {
                let name = match units {
                    shapeit_document::Units::Mm => self.tr.tr("units-mm"),
                    shapeit_document::Units::Cm => self.tr.tr("units-cm"),
                    shapeit_document::Units::M => self.tr.tr("units-m"),
                    shapeit_document::Units::In => self.tr.tr("units-in"),
                };
                if ui.radio(current == units, name).clicked() && current != units {
                    self.set_units(units);
                    ui.close();
                }
            }
        });
    }

    /// Changes a size where it is shown: one step of the history.
    pub(crate) fn set_size(&mut self, target: crate::size_edit::Target, value: f64) {
        if self.refuse_read_only() {
            return;
        }
        let label = self.tr.tr("size-change");
        let mut copy = self.workspace.document().clone();
        if crate::size_edit::apply(&mut copy, target, value) {
            self.workspace.change(&label, |d| *d = copy);
        } else {
            self.notices.push(self.tr.tr("size-refused"));
        }
    }

    pub(crate) fn set_units(&mut self, units: shapeit_document::Units) {
        if self.refuse_read_only() {
            return;
        }
        let label = self.tr.tr("menu-units");
        self.workspace.change(&label, |d| d.units = units);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod media;
#[cfg(test)]
mod tests;
