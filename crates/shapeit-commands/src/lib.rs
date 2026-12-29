//! The command registry of ShapeIt.
//!
//! Everything the window can do is a command with an id, a label and an
//! optional shortcut. The keyboard, menus, the command palette, the chat,
//! MCP and scripts all go through this registry, so they offer the same
//! things under the same names.
//!
//! Shortcuts are bound to physical keys, not to the characters they type:
//! Ctrl+Q is the key in the place of Q on a US keyboard, so it also works
//! with the Russian layout, where that key types Й.

use std::collections::HashMap;

use egui::{Key, Modifiers};

/// A keyboard shortcut on a physical key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// Ctrl on Windows and Linux, ⌘ on macOS.
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    /// The key by its position on a US keyboard.
    pub key: Key,
}

impl Shortcut {
    pub const fn key(key: Key) -> Self {
        Self {
            command: false,
            shift: false,
            alt: false,
            key,
        }
    }

    pub const fn command(key: Key) -> Self {
        Self {
            command: true,
            shift: false,
            alt: false,
            key,
        }
    }

    pub const fn command_shift(key: Key) -> Self {
        Self {
            command: true,
            shift: true,
            alt: false,
            key,
        }
    }

    /// As kept in the settings: `ctrl+shift+K`.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for (held, name) in [
            (self.command, "ctrl+"),
            (self.shift, "shift+"),
            (self.alt, "alt+"),
        ] {
            if held {
                text.push_str(name);
            }
        }
        text + self.key.name()
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = Key::from_name(parts.pop()?)?;
        Some(Self {
            command: parts.contains(&"ctrl"),
            shift: parts.contains(&"shift"),
            alt: parts.contains(&"alt"),
            key,
        })
    }

    /// Whether `modifiers` match exactly.
    pub fn matches_modifiers(&self, modifiers: Modifiers) -> bool {
        modifiers.command == self.command
            && modifiers.shift == self.shift
            && modifiers.alt == self.alt
    }

    /// The label with the key named by `layout`: the character the key
    /// types in the current layout, once the program has seen it.
    pub fn label_in(&self, mac: bool, layout: &LayoutMap) -> String {
        let mut out = self.label(mac);
        if let Some(c) = layout.char_of(self.key) {
            let latin = self.key.symbol_or_name();
            out.truncate(out.len() - latin.len());
            out.extend(c.to_uppercase());
        }
        out
    }

    /// Text for menus and tooltips, e.g. `Ctrl+Q` or `⌘Q`.
    pub fn label(&self, mac: bool) -> String {
        let mut out = String::new();
        if mac {
            if self.alt {
                out.push('⌥');
            }
            if self.shift {
                out.push('⇧');
            }
            if self.command {
                out.push('⌘');
            }
        } else {
            for (on, name) in [
                (self.command, "Ctrl+"),
                (self.alt, "Alt+"),
                (self.shift, "Shift+"),
            ] {
                if on {
                    out.push_str(name);
                }
            }
        }
        out.push_str(self.key.symbol_or_name());
        out
    }
}

/// Which character each physical key types in the current layout, learnt
/// from typing: a key press followed in the same frame by the text it
/// produced. Nothing asks the system, so this works the same on every
/// platform; until a key has been typed its label stays Latin.
#[derive(Clone, Debug, Default)]
pub struct LayoutMap {
    chars: HashMap<Key, char>,
}

impl LayoutMap {
    pub fn char_of(&self, key: Key) -> Option<char> {
        self.chars.get(&key).copied()
    }

    /// Learns from the events of one frame. Returns whether a label changed.
    pub fn observe(&mut self, events: &[egui::Event]) -> bool {
        let mut changed = false;
        let mut pending: Option<Key> = None;
        for event in events {
            match event {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => {
                    pending = Some(physical_key.unwrap_or(*key));
                }
                egui::Event::Text(text) => {
                    let mut chars = text.chars();
                    if let (Some(key), Some(c), None) = (pending.take(), chars.next(), chars.next())
                        && c.is_alphanumeric()
                    {
                        // Shift may be held: keep the unshifted form.
                        let c = c.to_lowercase().next().unwrap_or(c);
                        changed |= self.chars.insert(key, c) != Some(c);
                    }
                }
                _ => pending = None,
            }
        }
        changed
    }
}

/// A command of the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    /// The menu the command is in.
    pub menu: Menu,
    /// Fluent key of the label.
    pub label_key: &'static str,
    pub shortcut: Option<Shortcut>,
}

/// The menus of the menu bar, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Menu {
    File,
    Edit,
    Model,
    View,
    Help,
}

impl Menu {
    pub const ALL: [Menu; 5] = [Menu::File, Menu::Edit, Menu::Model, Menu::View, Menu::Help];

    /// Fluent key of the menu title.
    pub fn label_key(self) -> &'static str {
        match self {
            Menu::File => "menu-file",
            Menu::Edit => "menu-edit",
            Menu::Model => "menu-model",
            Menu::View => "menu-view",
            Menu::Help => "menu-help",
        }
    }
}

/// Ids of the commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    New,
    Open,
    Save,
    SaveAs,
    SaveBlank,
    Recover,
    Versions,
    Import,
    Export,
    QuickExport,
    CompareFiles,
    TracePicture,
    Enclosure,
    FitScan,
    SheetBase,
    Flange,
    Hem,
    Fold,
    SheetCut,
    FlatPattern,
    Nesting,
    PrintOrientation,
    PrintEstimate,
    Lattice,
    Relief,
    Mold,
    SlicerExport,
    SendToPrinter,
    Material,
    ViewRealistic,
    Environment,
    SaveImage,
    Record,
    ExportViewer,
    ExportAr,
    Drawing,
    FromDrawing,
    Assembly,
    Clashes,
    Building,
    Machining,
    Smooth,
    Strength,
    Undo,
    Redo,
    Delete,
    Rename,
    CopyObjects,
    PasteObjects,
    SelectSimilar,
    NextFace,
    PreviousFace,
    Cancel,
    AddBox,
    AddCylinder,
    AddSphere,
    AddCone,
    AddTorus,
    Union,
    Subtract,
    Intersect,
    NewSketch,
    /// A line in space drawn by clicks: a path or a frame.
    SpaceLine,
    Extrude,
    Revolve,
    Sweep,
    Loft,
    Fillet,
    Chamfer,
    Shell,
    Hole,
    Thread,
    Mirror,
    Pattern,
    FixBody,
    Parts,
    Frame,
    Script,
    FindCommand,
    Scale,
    Copy,
    Split,
    RotateBody,
    PushPull,
    MoveBody,
    OffsetFaces,
    DeleteFaces,
    MoveHole,
    Draft,
    ConstructionPlane,
    ConstructionAxis,
    OpenSettings,
    Quit,
    CheckUpdates,
    Lessons,
    About,
    Help,
    ReportProblem,
    ExportSettings,
    ImportSettings,
    ViewFrame,
    ViewFront,
    ViewBack,
    ViewRight,
    ViewLeft,
    ViewTop,
    ViewBottom,
    ViewIsometric,
    ViewProjection,
    ViewSection,
    ViewIsolate,
    ViewSeeThrough,
    ViewXray,
    ViewManipulator,
    ViewElements,
    ViewSizes,
    ViewNormalTo,
    Shortcuts,
    Measure,
    ToggleChat,
}

impl CommandId {
    /// The stable name used by MCP, scripts and keymap files.
    pub fn name(self) -> &'static str {
        match self {
            CommandId::New => "file.new",
            CommandId::Open => "file.open",
            CommandId::Save => "file.save",
            CommandId::SaveAs => "file.save-as",
            CommandId::SaveBlank => "file.save-blank",
            CommandId::Recover => "file.recover",
            CommandId::Versions => "file.versions",
            CommandId::Import => "file.import",
            CommandId::Export => "file.export",
            CommandId::QuickExport => "file.quick-export",
            CommandId::CompareFiles => "file.compare",
            CommandId::TracePicture => "sketch.from-picture",
            CommandId::Enclosure => "model.enclosure",
            CommandId::FitScan => "model.fit-scan",
            CommandId::SheetBase => "sheet.base",
            CommandId::Flange => "sheet.flange",
            CommandId::Hem => "sheet.hem",
            CommandId::Fold => "sheet.fold",
            CommandId::SheetCut => "sheet.cut",
            CommandId::FlatPattern => "sheet.flat",
            CommandId::Nesting => "sheet.nesting",
            CommandId::PrintOrientation => "make.orientation",
            CommandId::PrintEstimate => "make.estimate",
            CommandId::Lattice => "make.lattice",
            CommandId::Relief => "make.relief",
            CommandId::Mold => "make.mold",
            CommandId::SlicerExport => "make.slicer-export",
            CommandId::SendToPrinter => "make.send",
            CommandId::Material => "body.material",
            CommandId::ViewRealistic => "view.realistic",
            CommandId::Environment => "view.environment",
            CommandId::SaveImage => "file.save-image",
            CommandId::Record => "file.record",
            CommandId::ExportViewer => "file.export-viewer",
            CommandId::ExportAr => "file.export-ar",
            CommandId::Drawing => "drawing.sheet",
            CommandId::FromDrawing => "drawing.from",
            CommandId::Assembly => "assembly.open",
            CommandId::Clashes => "assembly.clashes",
            CommandId::Building => "building.open",
            CommandId::Machining => "cam.open",
            CommandId::Smooth => "subd.open",
            CommandId::Strength => "fea.open",
            CommandId::Undo => "edit.undo",
            CommandId::Redo => "edit.redo",
            CommandId::Delete => "edit.delete",
            CommandId::Rename => "edit.rename",
            CommandId::CopyObjects => "edit.copy",
            CommandId::PasteObjects => "edit.paste",
            CommandId::SelectSimilar => "select.similar",
            CommandId::NextFace => "select.next-face",
            CommandId::PreviousFace => "select.previous-face",
            CommandId::Cancel => "edit.cancel",
            CommandId::AddBox => "model.box",
            CommandId::AddCylinder => "model.cylinder",
            CommandId::AddSphere => "model.sphere",
            CommandId::AddCone => "model.cone",
            CommandId::AddTorus => "model.torus",
            CommandId::Union => "model.union",
            CommandId::Subtract => "model.subtract",
            CommandId::Intersect => "model.intersect",
            CommandId::NewSketch => "sketch.new",
            CommandId::SpaceLine => "sketch.space-line",
            CommandId::Extrude => "model.extrude",
            CommandId::Revolve => "model.revolve",
            CommandId::Sweep => "model.sweep",
            CommandId::Loft => "model.loft",
            CommandId::Fillet => "model.fillet",
            CommandId::Chamfer => "model.chamfer",
            CommandId::Shell => "model.shell",
            CommandId::Hole => "model.hole",
            CommandId::Thread => "model.thread",
            CommandId::Mirror => "model.mirror",
            CommandId::Pattern => "model.pattern",
            CommandId::FixBody => "model.fix",
            CommandId::Parts => "model.parts",
            CommandId::Frame => "model.frame",
            CommandId::Script => "model.script",
            CommandId::FindCommand => "app.find-command",
            CommandId::Scale => "model.scale",
            CommandId::Copy => "model.copy",
            CommandId::Split => "model.split",
            CommandId::RotateBody => "model.rotate",
            CommandId::PushPull => "model.push_pull",
            CommandId::MoveBody => "model.move",
            CommandId::OffsetFaces => "model.offset_faces",
            CommandId::DeleteFaces => "model.delete_faces",
            CommandId::MoveHole => "model.move_hole",
            CommandId::Draft => "model.draft",
            CommandId::ConstructionPlane => "model.plane",
            CommandId::ConstructionAxis => "model.axis",
            CommandId::OpenSettings => "app.settings",
            CommandId::Quit => "app.quit",
            CommandId::CheckUpdates => "app.check-updates",
            CommandId::About => "app.about",
            CommandId::Help => "app.help",
            CommandId::Shortcuts => "app.shortcuts",
            CommandId::Lessons => "app.lessons",
            CommandId::ReportProblem => "app.report-problem",
            CommandId::ExportSettings => "app.export-settings",
            CommandId::ImportSettings => "app.import-settings",
            CommandId::ViewFrame => "view.frame",
            CommandId::ViewFront => "view.front",
            CommandId::ViewBack => "view.back",
            CommandId::ViewRight => "view.right",
            CommandId::ViewLeft => "view.left",
            CommandId::ViewTop => "view.top",
            CommandId::ViewBottom => "view.bottom",
            CommandId::ViewIsometric => "view.isometric",
            CommandId::ViewProjection => "view.projection",
            CommandId::ViewSection => "view.section",
            CommandId::ViewIsolate => "view.isolate",
            CommandId::ViewSeeThrough => "view.see-through",
            CommandId::ViewXray => "view.xray",
            CommandId::ViewManipulator => "view.manipulator",
            CommandId::ViewElements => "view.elements",
            CommandId::ViewSizes => "view.sizes",
            CommandId::ViewNormalTo => "view.normal-to",
            CommandId::Measure => "view.measure",
            CommandId::ToggleChat => "view.chat",
        }
    }
}

/// All commands, in menu order.
pub const COMMANDS: &[Command] = &[
    Command {
        id: CommandId::New,
        menu: Menu::File,
        label_key: "cmd-new",
        shortcut: Some(Shortcut::command(Key::N)),
    },
    Command {
        id: CommandId::Open,
        menu: Menu::File,
        label_key: "cmd-open",
        shortcut: Some(Shortcut::command(Key::O)),
    },
    Command {
        id: CommandId::Save,
        menu: Menu::File,
        label_key: "cmd-save",
        shortcut: Some(Shortcut::command(Key::S)),
    },
    Command {
        id: CommandId::SaveAs,
        menu: Menu::File,
        label_key: "cmd-save-as",
        shortcut: Some(Shortcut::command_shift(Key::S)),
    },
    Command {
        id: CommandId::Recover,
        menu: Menu::File,
        label_key: "cmd-recover",
        shortcut: None,
    },
    Command {
        id: CommandId::SaveBlank,
        menu: Menu::File,
        label_key: "cmd-save-blank",
        shortcut: None,
    },
    Command {
        id: CommandId::Versions,
        menu: Menu::File,
        label_key: "cmd-versions",
        shortcut: None,
    },
    Command {
        id: CommandId::Import,
        menu: Menu::File,
        label_key: "cmd-import",
        shortcut: Some(Shortcut::command(Key::I)),
    },
    Command {
        id: CommandId::Export,
        menu: Menu::File,
        label_key: "cmd-export",
        shortcut: Some(Shortcut::command(Key::E)),
    },
    Command {
        id: CommandId::QuickExport,
        menu: Menu::File,
        label_key: "cmd-quick-export",
        shortcut: Some(Shortcut::command_shift(Key::E)),
    },
    Command {
        id: CommandId::SaveImage,
        menu: Menu::File,
        label_key: "cmd-save-image",
        shortcut: None,
    },
    Command {
        id: CommandId::Record,
        menu: Menu::File,
        label_key: "cmd-record",
        shortcut: None,
    },
    Command {
        id: CommandId::ExportViewer,
        menu: Menu::File,
        label_key: "cmd-export-viewer",
        shortcut: None,
    },
    Command {
        id: CommandId::Assembly,
        menu: Menu::Model,
        label_key: "cmd-assembly",
        shortcut: None,
    },
    Command {
        id: CommandId::Clashes,
        menu: Menu::Model,
        label_key: "cmd-clashes",
        shortcut: None,
    },
    Command {
        id: CommandId::Building,
        menu: Menu::Model,
        label_key: "cmd-building",
        shortcut: None,
    },
    Command {
        id: CommandId::Machining,
        menu: Menu::Model,
        label_key: "cmd-machining",
        shortcut: None,
    },
    Command {
        id: CommandId::Smooth,
        menu: Menu::Model,
        label_key: "cmd-smooth",
        shortcut: None,
    },
    Command {
        id: CommandId::Strength,
        menu: Menu::Model,
        label_key: "cmd-strength",
        shortcut: None,
    },
    Command {
        id: CommandId::FromDrawing,
        menu: Menu::File,
        label_key: "cmd-from-drawing",
        shortcut: None,
    },
    Command {
        id: CommandId::Drawing,
        menu: Menu::File,
        label_key: "cmd-drawing",
        shortcut: None,
    },
    Command {
        id: CommandId::ExportAr,
        menu: Menu::File,
        label_key: "cmd-export-ar",
        shortcut: None,
    },
    Command {
        id: CommandId::CompareFiles,
        menu: Menu::File,
        label_key: "cmd-compare-files",
        shortcut: None,
    },
    Command {
        id: CommandId::OpenSettings,
        menu: Menu::File,
        label_key: "cmd-settings",
        shortcut: Some(Shortcut::command(Key::Comma)),
    },
    Command {
        id: CommandId::ExportSettings,
        menu: Menu::File,
        label_key: "cmd-export-settings",
        shortcut: None,
    },
    Command {
        id: CommandId::ImportSettings,
        menu: Menu::File,
        label_key: "cmd-import-settings",
        shortcut: None,
    },
    Command {
        id: CommandId::Quit,
        menu: Menu::File,
        label_key: "cmd-quit",
        shortcut: Some(Shortcut::command(Key::Q)),
    },
    Command {
        id: CommandId::Undo,
        menu: Menu::Edit,
        label_key: "cmd-undo",
        shortcut: Some(Shortcut::command(Key::Z)),
    },
    Command {
        id: CommandId::Redo,
        menu: Menu::Edit,
        label_key: "cmd-redo",
        shortcut: Some(Shortcut::command_shift(Key::Z)),
    },
    Command {
        id: CommandId::Delete,
        menu: Menu::Edit,
        label_key: "cmd-delete",
        shortcut: Some(Shortcut::key(Key::Delete)),
    },
    Command {
        id: CommandId::CopyObjects,
        menu: Menu::Edit,
        label_key: "cmd-copy-objects",
        shortcut: Some(Shortcut::command(Key::C)),
    },
    Command {
        id: CommandId::PasteObjects,
        menu: Menu::Edit,
        label_key: "cmd-paste-objects",
        shortcut: Some(Shortcut::command(Key::V)),
    },
    Command {
        id: CommandId::Rename,
        menu: Menu::Edit,
        label_key: "cmd-rename",
        shortcut: Some(Shortcut::key(Key::F2)),
    },
    Command {
        id: CommandId::SelectSimilar,
        menu: Menu::Edit,
        label_key: "cmd-select-similar",
        shortcut: None,
    },
    Command {
        id: CommandId::NextFace,
        menu: Menu::Edit,
        label_key: "cmd-next-face",
        shortcut: Some(Shortcut::key(Key::CloseBracket)),
    },
    Command {
        id: CommandId::PreviousFace,
        menu: Menu::Edit,
        label_key: "cmd-previous-face",
        shortcut: Some(Shortcut::key(Key::OpenBracket)),
    },
    Command {
        id: CommandId::Cancel,
        menu: Menu::Edit,
        label_key: "cmd-cancel",
        shortcut: Some(Shortcut::key(Key::Escape)),
    },
    Command {
        id: CommandId::AddBox,
        menu: Menu::Model,
        label_key: "cmd-add-box",
        shortcut: None,
    },
    Command {
        id: CommandId::AddCylinder,
        menu: Menu::Model,
        label_key: "cmd-add-cylinder",
        shortcut: None,
    },
    Command {
        id: CommandId::AddSphere,
        menu: Menu::Model,
        label_key: "cmd-add-sphere",
        shortcut: None,
    },
    Command {
        id: CommandId::AddCone,
        menu: Menu::Model,
        label_key: "cmd-add-cone",
        shortcut: None,
    },
    Command {
        id: CommandId::AddTorus,
        menu: Menu::Model,
        label_key: "cmd-add-torus",
        shortcut: None,
    },
    Command {
        id: CommandId::Union,
        menu: Menu::Model,
        label_key: "cmd-union",
        shortcut: None,
    },
    Command {
        id: CommandId::Subtract,
        menu: Menu::Model,
        label_key: "cmd-subtract",
        shortcut: None,
    },
    Command {
        id: CommandId::Intersect,
        menu: Menu::Model,
        label_key: "cmd-intersect",
        shortcut: None,
    },
    Command {
        id: CommandId::NewSketch,
        menu: Menu::Model,
        label_key: "cmd-sketch",
        shortcut: Some(Shortcut::key(Key::S)),
    },
    Command {
        id: CommandId::SpaceLine,
        menu: Menu::Model,
        label_key: "cmd-space-line",
        shortcut: None,
    },
    Command {
        id: CommandId::Extrude,
        menu: Menu::Model,
        label_key: "cmd-extrude",
        shortcut: Some(Shortcut::key(Key::E)),
    },
    Command {
        id: CommandId::Revolve,
        menu: Menu::Model,
        label_key: "cmd-revolve",
        shortcut: Some(Shortcut::key(Key::R)),
    },
    Command {
        id: CommandId::Fillet,
        menu: Menu::Model,
        label_key: "cmd-fillet",
        shortcut: None,
    },
    Command {
        id: CommandId::Chamfer,
        menu: Menu::Model,
        label_key: "cmd-chamfer",
        shortcut: None,
    },
    Command {
        id: CommandId::Shell,
        menu: Menu::Model,
        label_key: "cmd-shell",
        shortcut: None,
    },
    Command {
        id: CommandId::Sweep,
        menu: Menu::Model,
        label_key: "cmd-sweep",
        shortcut: None,
    },
    Command {
        id: CommandId::Loft,
        menu: Menu::Model,
        label_key: "cmd-loft",
        shortcut: None,
    },
    Command {
        id: CommandId::Hole,
        menu: Menu::Model,
        label_key: "cmd-hole",
        shortcut: None,
    },
    Command {
        id: CommandId::Thread,
        menu: Menu::Model,
        label_key: "cmd-thread",
        shortcut: None,
    },
    Command {
        id: CommandId::Mirror,
        menu: Menu::Model,
        label_key: "cmd-mirror",
        shortcut: None,
    },
    Command {
        id: CommandId::Pattern,
        menu: Menu::Model,
        label_key: "cmd-pattern",
        shortcut: None,
    },
    Command {
        id: CommandId::FixBody,
        menu: Menu::Model,
        label_key: "cmd-fix-body",
        shortcut: None,
    },
    Command {
        id: CommandId::Parts,
        menu: Menu::Model,
        label_key: "cmd-parts",
        shortcut: None,
    },
    Command {
        id: CommandId::Frame,
        menu: Menu::Model,
        label_key: "cmd-frame",
        shortcut: None,
    },
    Command {
        id: CommandId::TracePicture,
        menu: Menu::Model,
        label_key: "cmd-trace-picture",
        shortcut: None,
    },
    Command {
        id: CommandId::Enclosure,
        menu: Menu::Model,
        label_key: "cmd-enclosure",
        shortcut: None,
    },
    Command {
        id: CommandId::FitScan,
        menu: Menu::Model,
        label_key: "cmd-fit-scan",
        shortcut: None,
    },
    Command {
        id: CommandId::SheetBase,
        menu: Menu::Model,
        label_key: "cmd-sheet-base",
        shortcut: None,
    },
    Command {
        id: CommandId::Flange,
        menu: Menu::Model,
        label_key: "cmd-flange",
        shortcut: None,
    },
    Command {
        id: CommandId::Hem,
        menu: Menu::Model,
        label_key: "cmd-hem",
        shortcut: None,
    },
    Command {
        id: CommandId::Fold,
        menu: Menu::Model,
        label_key: "cmd-fold",
        shortcut: None,
    },
    Command {
        id: CommandId::SheetCut,
        menu: Menu::Model,
        label_key: "cmd-sheet-cut",
        shortcut: None,
    },
    Command {
        id: CommandId::FlatPattern,
        menu: Menu::Model,
        label_key: "cmd-flat-pattern",
        shortcut: None,
    },
    Command {
        id: CommandId::Nesting,
        menu: Menu::Model,
        label_key: "cmd-nesting",
        shortcut: None,
    },
    Command {
        id: CommandId::PrintOrientation,
        menu: Menu::Model,
        label_key: "cmd-print-orientation",
        shortcut: None,
    },
    Command {
        id: CommandId::PrintEstimate,
        menu: Menu::Model,
        label_key: "cmd-print-estimate",
        shortcut: None,
    },
    Command {
        id: CommandId::Lattice,
        menu: Menu::Model,
        label_key: "cmd-lattice",
        shortcut: None,
    },
    Command {
        id: CommandId::Relief,
        menu: Menu::Model,
        label_key: "cmd-relief",
        shortcut: None,
    },
    Command {
        id: CommandId::Mold,
        menu: Menu::Model,
        label_key: "cmd-mold",
        shortcut: None,
    },
    Command {
        id: CommandId::SlicerExport,
        menu: Menu::File,
        label_key: "cmd-slicer-export",
        shortcut: None,
    },
    Command {
        id: CommandId::SendToPrinter,
        menu: Menu::File,
        label_key: "cmd-send-printer",
        shortcut: None,
    },
    Command {
        id: CommandId::Material,
        menu: Menu::Model,
        label_key: "cmd-material",
        shortcut: Some(Shortcut::key(Key::M)),
    },
    Command {
        id: CommandId::Script,
        menu: Menu::Model,
        label_key: "cmd-script",
        shortcut: None,
    },
    Command {
        id: CommandId::Copy,
        menu: Menu::Model,
        label_key: "cmd-copy",
        shortcut: None,
    },
    Command {
        id: CommandId::RotateBody,
        menu: Menu::Model,
        label_key: "cmd-rotate-body",
        shortcut: Some(Shortcut::key(Key::E)),
    },
    Command {
        id: CommandId::Scale,
        menu: Menu::Model,
        label_key: "cmd-scale",
        shortcut: Some(Shortcut::key(Key::R)),
    },
    Command {
        id: CommandId::Split,
        menu: Menu::Model,
        label_key: "cmd-split",
        shortcut: None,
    },
    Command {
        id: CommandId::PushPull,
        menu: Menu::Model,
        label_key: "cmd-push-pull",
        shortcut: None,
    },
    Command {
        id: CommandId::MoveBody,
        menu: Menu::Model,
        label_key: "cmd-move-along",
        shortcut: Some(Shortcut::key(Key::W)),
    },
    Command {
        id: CommandId::OffsetFaces,
        menu: Menu::Model,
        label_key: "cmd-offset-faces",
        shortcut: None,
    },
    Command {
        id: CommandId::DeleteFaces,
        menu: Menu::Model,
        label_key: "cmd-delete-faces",
        shortcut: None,
    },
    Command {
        id: CommandId::MoveHole,
        menu: Menu::Model,
        label_key: "cmd-move-hole",
        shortcut: None,
    },
    Command {
        id: CommandId::Draft,
        menu: Menu::Model,
        label_key: "cmd-draft",
        shortcut: None,
    },
    Command {
        id: CommandId::ConstructionPlane,
        menu: Menu::Model,
        label_key: "cmd-plane",
        shortcut: None,
    },
    Command {
        id: CommandId::ConstructionAxis,
        menu: Menu::Model,
        label_key: "cmd-axis",
        shortcut: None,
    },
    Command {
        id: CommandId::ViewFrame,
        menu: Menu::View,
        label_key: "cmd-view-frame",
        shortcut: Some(Shortcut::key(Key::F)),
    },
    Command {
        id: CommandId::ViewFront,
        menu: Menu::View,
        label_key: "cmd-view-front",
        shortcut: Some(Shortcut::key(Key::Num1)),
    },
    Command {
        id: CommandId::ViewBack,
        menu: Menu::View,
        label_key: "cmd-view-back",
        shortcut: Some(Shortcut::command(Key::Num1)),
    },
    Command {
        id: CommandId::ViewRight,
        menu: Menu::View,
        label_key: "cmd-view-right",
        shortcut: Some(Shortcut::key(Key::Num3)),
    },
    Command {
        id: CommandId::ViewLeft,
        menu: Menu::View,
        label_key: "cmd-view-left",
        shortcut: Some(Shortcut::command(Key::Num3)),
    },
    Command {
        id: CommandId::ViewTop,
        menu: Menu::View,
        label_key: "cmd-view-top",
        shortcut: Some(Shortcut::key(Key::Num7)),
    },
    Command {
        id: CommandId::ViewBottom,
        menu: Menu::View,
        label_key: "cmd-view-bottom",
        shortcut: Some(Shortcut::command(Key::Num7)),
    },
    Command {
        id: CommandId::ViewIsometric,
        menu: Menu::View,
        label_key: "cmd-view-isometric",
        shortcut: Some(Shortcut::key(Key::Num0)),
    },
    Command {
        id: CommandId::ViewProjection,
        menu: Menu::View,
        label_key: "cmd-view-projection",
        shortcut: Some(Shortcut::key(Key::Num5)),
    },
    Command {
        id: CommandId::ViewSection,
        menu: Menu::View,
        label_key: "cmd-view-section",
        shortcut: Some(Shortcut::key(Key::X)),
    },
    Command {
        id: CommandId::ViewIsolate,
        menu: Menu::View,
        label_key: "cmd-view-isolate",
        shortcut: Some(Shortcut::key(Key::I)),
    },
    Command {
        id: CommandId::ViewSeeThrough,
        menu: Menu::View,
        label_key: "cmd-view-see-through",
        shortcut: Some(Shortcut::key(Key::O)),
    },
    Command {
        id: CommandId::ViewXray,
        menu: Menu::View,
        label_key: "cmd-view-xray",
        shortcut: Some(Shortcut::key(Key::T)),
    },
    Command {
        id: CommandId::ViewManipulator,
        menu: Menu::View,
        label_key: "cmd-view-manipulator",
        shortcut: None,
    },
    Command {
        id: CommandId::ViewElements,
        menu: Menu::View,
        label_key: "cmd-view-elements",
        shortcut: None,
    },
    Command {
        id: CommandId::ViewSizes,
        menu: Menu::View,
        label_key: "cmd-view-sizes",
        shortcut: None,
    },
    Command {
        id: CommandId::ViewNormalTo,
        menu: Menu::View,
        label_key: "cmd-view-normal-to",
        shortcut: Some(Shortcut::key(Key::N)),
    },
    Command {
        id: CommandId::Measure,
        menu: Menu::View,
        label_key: "cmd-measure",
        shortcut: Some(Shortcut::key(Key::U)),
    },
    Command {
        id: CommandId::ViewRealistic,
        menu: Menu::View,
        label_key: "cmd-view-realistic",
        shortcut: Some(Shortcut::key(Key::V)),
    },
    Command {
        id: CommandId::Environment,
        menu: Menu::View,
        label_key: "cmd-environment",
        shortcut: None,
    },
    Command {
        id: CommandId::ToggleChat,
        menu: Menu::View,
        label_key: "cmd-view-chat",
        shortcut: Some(Shortcut::command(Key::L)),
    },
    Command {
        id: CommandId::FindCommand,
        menu: Menu::Help,
        label_key: "cmd-find-command",
        shortcut: Some(Shortcut::command(Key::K)),
    },
    Command {
        id: CommandId::Shortcuts,
        menu: Menu::Help,
        label_key: "cmd-shortcuts",
        shortcut: Some(Shortcut {
            command: false,
            shift: true,
            alt: false,
            key: Key::Slash,
        }),
    },
    Command {
        id: CommandId::Help,
        menu: Menu::Help,
        label_key: "cmd-help",
        shortcut: Some(Shortcut::key(Key::F1)),
    },
    Command {
        id: CommandId::Lessons,
        menu: Menu::Help,
        label_key: "cmd-lessons",
        shortcut: None,
    },
    Command {
        id: CommandId::CheckUpdates,
        menu: Menu::Help,
        label_key: "cmd-check-updates",
        shortcut: None,
    },
    Command {
        id: CommandId::ReportProblem,
        menu: Menu::Help,
        label_key: "cmd-report-problem",
        shortcut: None,
    },
    Command {
        id: CommandId::About,
        menu: Menu::Help,
        label_key: "cmd-about",
        shortcut: None,
    },
];

pub fn find(id: CommandId) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

impl Shortcut {
    /// Whether the shortcut still works while text is being typed: only
    /// those with Ctrl/⌘ or Alt, and function keys.
    pub fn works_while_typing(&self) -> bool {
        let function_key = self
            .key
            .name()
            .strip_prefix('F')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        self.command || self.alt || function_key
    }
}

/// The commands whose shortcuts were pressed in this frame, by physical key.
/// While `typing` in a text field, keys that type text are left to it.
/// Keys and mouse the way another CAD has them (plan Д-30). The names
/// only describe a layout; nothing of those programs is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    #[default]
    ShapeIt,
    Shapr3d,
    Fusion,
    SolidWorks,
    Kompas,
    Blender,
}

/// A mouse drag: a button with exactly these modifiers held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag {
    pub button: egui::PointerButton,
    pub shift: bool,
    pub command: bool,
}

impl Drag {
    const fn plain(button: egui::PointerButton) -> Self {
        Self {
            button,
            shift: false,
            command: false,
        }
    }

    const fn shift(button: egui::PointerButton) -> Self {
        Self {
            button,
            shift: true,
            command: false,
        }
    }

    const fn command(button: egui::PointerButton) -> Self {
        Self {
            button,
            shift: false,
            command: true,
        }
    }

    /// Whether `button` with `modifiers` is this drag.
    pub fn is(&self, button: egui::PointerButton, modifiers: Modifiers) -> bool {
        self.button == button && self.shift == modifiers.shift && self.command == modifiers.command
    }
}

/// Which drags turn and move the view; the wheel always zooms to the
/// pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Navigation {
    pub orbit: Drag,
    pub pan: [Drag; 2],
}

use egui::PointerButton::{Middle, Secondary};

impl Default for Navigation {
    fn default() -> Self {
        Preset::ShapeIt.navigation()
    }
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::ShapeIt,
        Preset::Shapr3d,
        Preset::Fusion,
        Preset::SolidWorks,
        Preset::Kompas,
        Preset::Blender,
    ];

    /// The id kept in the settings.
    pub fn id(self) -> &'static str {
        match self {
            Preset::ShapeIt => "shapeit",
            Preset::Shapr3d => "shapr3d",
            Preset::Fusion => "fusion",
            Preset::SolidWorks => "solidworks",
            Preset::Kompas => "kompas",
            Preset::Blender => "blender",
        }
    }

    /// The preset of `id`; ShapeIt's own for anything else.
    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|p| p.id() == id)
            .unwrap_or_default()
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Preset::ShapeIt => "preset-shapeit",
            Preset::Shapr3d => "preset-shapr3d",
            Preset::Fusion => "preset-fusion",
            Preset::SolidWorks => "preset-solidworks",
            Preset::Kompas => "preset-kompas",
            Preset::Blender => "preset-blender",
        }
    }

    pub fn navigation(self) -> Navigation {
        match self {
            Preset::ShapeIt | Preset::Shapr3d => Navigation {
                orbit: Drag::plain(Secondary),
                pan: [Drag::plain(Middle), Drag::shift(Secondary)],
            },
            Preset::Fusion => Navigation {
                orbit: Drag::shift(Middle),
                pan: [Drag::plain(Middle), Drag::shift(Secondary)],
            },
            Preset::SolidWorks => Navigation {
                orbit: Drag::plain(Middle),
                pan: [Drag::command(Middle), Drag::shift(Secondary)],
            },
            Preset::Kompas | Preset::Blender => Navigation {
                orbit: Drag::plain(Middle),
                pan: [Drag::shift(Middle), Drag::shift(Secondary)],
            },
        }
    }

    /// Shortcuts this preset puts in place of ShapeIt's own; `None` takes
    /// one away.
    fn changes(self) -> &'static [(CommandId, Option<Shortcut>)] {
        const FUSION: &[(CommandId, Option<Shortcut>)] = &[
            (CommandId::Fillet, Some(Shortcut::key(Key::F))),
            (CommandId::Hole, Some(Shortcut::key(Key::H))),
            (CommandId::ViewFrame, Some(Shortcut::key(Key::F6))),
        ];
        const SOLIDWORKS: &[(CommandId, Option<Shortcut>)] = &[
            (CommandId::ViewFront, Some(Shortcut::command(Key::Num1))),
            (CommandId::ViewBack, Some(Shortcut::command(Key::Num2))),
            (CommandId::ViewLeft, Some(Shortcut::command(Key::Num3))),
            (CommandId::ViewRight, Some(Shortcut::command(Key::Num4))),
            (CommandId::ViewTop, Some(Shortcut::command(Key::Num5))),
            (CommandId::ViewBottom, Some(Shortcut::command(Key::Num6))),
            (CommandId::ViewIsometric, Some(Shortcut::command(Key::Num7))),
            (CommandId::ViewProjection, None),
        ];
        const KOMPAS: &[(CommandId, Option<Shortcut>)] =
            &[(CommandId::ViewFrame, Some(Shortcut::key(Key::F9)))];
        const BLENDER: &[(CommandId, Option<Shortcut>)] =
            &[(CommandId::ViewFrame, Some(Shortcut::key(Key::Home)))];
        match self {
            Preset::ShapeIt | Preset::Shapr3d => &[],
            Preset::Fusion => FUSION,
            Preset::SolidWorks => SOLIDWORKS,
            Preset::Kompas => KOMPAS,
            Preset::Blender => BLENDER,
        }
    }

    /// The shortcut of `id` in this preset.
    pub fn shortcut(self, id: CommandId) -> Option<Shortcut> {
        match self.changes().iter().find(|(c, _)| *c == id) {
            Some((_, s)) => *s,
            None => COMMANDS
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| c.shortcut),
        }
    }
}

/// Commands whose shortcut was pressed this frame, in ShapeIt's own keys.
pub fn triggered(input: &egui::InputState, typing: bool) -> Vec<CommandId> {
    triggered_in(input, typing, Preset::ShapeIt)
}

/// Commands whose shortcut in `preset` was pressed this frame.
pub fn triggered_in(input: &egui::InputState, typing: bool, preset: Preset) -> Vec<CommandId> {
    triggered_by(input, typing, |id| preset.shortcut(id))
}

/// The commands whose keys, as `keys` gives them, went down this frame.
pub fn triggered_by(
    input: &egui::InputState,
    typing: bool,
    keys: impl Fn(CommandId) -> Option<Shortcut>,
) -> Vec<CommandId> {
    let mut out = Vec::new();
    for event in &input.events {
        if let egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
        {
            let physical = physical_key.unwrap_or(*key);
            out.extend(
                COMMANDS
                    .iter()
                    .filter(|c| {
                        keys(c.id).is_some_and(|s| {
                            s.key == physical
                                && s.matches_modifiers(*modifiers)
                                && (!typing || s.works_while_typing())
                        })
                    })
                    .map(|c| c.id),
            );
        }
    }
    out
}

impl CommandId {
    /// A command for bodies taken whole: its key may be one that means
    /// something else when no whole body is selected (3ds Max's W, E, R
    /// beside extrude and revolve).
    pub fn for_whole_bodies(self) -> bool {
        matches!(self, Self::MoveBody | Self::RotateBody | Self::Scale)
    }
}

/// Which of the commands sharing a key it means now; `bodies` when whole
/// bodies, and nothing else, are selected.
pub fn chosen(mut hits: Vec<CommandId>, bodies: bool) -> Vec<CommandId> {
    if hits.iter().any(|c| c.for_whole_bodies()) && hits.iter().any(|c| !c.for_whole_bodies()) {
        hits.retain(|c| c.for_whole_bodies() == bodies);
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_preset_gives_two_commands_one_shortcut_or_one_drag_two_moves() {
        for preset in Preset::ALL {
            let mut seen = std::collections::HashSet::new();
            for c in COMMANDS {
                if let Some(s) = preset.shortcut(c.id) {
                    // Keys for whole bodies are a set of their own.
                    assert!(
                        seen.insert((s, c.id.for_whole_bodies())),
                        "{preset:?}: {} reuses {s:?}",
                        c.id.name()
                    );
                }
            }
            let n = preset.navigation();
            assert!(!n.pan.contains(&n.orbit), "{preset:?}");
            assert_eq!(Preset::from_id(preset.id()), preset);
        }
        assert_eq!(Preset::from_id("nonsense"), Preset::ShapeIt);
    }

    #[test]
    fn shortcuts_do_not_collide() {
        let mut seen = std::collections::HashSet::new();
        for c in COMMANDS {
            if let Some(s) = c.shortcut {
                assert!(
                    seen.insert((s, c.id.for_whole_bodies())),
                    "{} reuses {:?}",
                    c.id.name(),
                    s
                );
            }
        }
    }

    #[test]
    fn names_are_unique_and_dotted() {
        let mut names: Vec<_> = COMMANDS.iter().map(|c| c.id.name()).collect();
        assert!(names.iter().all(|n| n.contains('.') && n.is_ascii()));
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn a_shared_key_means_the_manipulator_only_for_whole_bodies() {
        let shared = vec![CommandId::Extrude, CommandId::RotateBody];
        assert_eq!(chosen(shared.clone(), true), [CommandId::RotateBody]);
        assert_eq!(chosen(shared, false), [CommandId::Extrude]);
        assert_eq!(chosen(vec![CommandId::Scale], false), [CommandId::Scale]);
    }

    fn press(key: Key, physical: Option<Key>, modifiers: Modifiers) -> egui::InputState {
        let mut input = egui::InputState::default();
        input.events.push(egui::Event::Key {
            key,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers,
        });
        input
    }

    #[test]
    fn russian_layout_triggers_by_physical_key() {
        // With the Russian layout the key of Q types Й. egui-winit cannot
        // name Й, so it reports the physical key as the key too.
        let input = press(Key::Q, Some(Key::Q), Modifiers::COMMAND);
        assert_eq!(triggered(&input, false), vec![CommandId::Quit]);
    }

    #[test]
    fn azerty_triggers_by_position_not_by_letter() {
        // On AZERTY the key in the place of Q types A: Ctrl on that key is
        // Quit, Ctrl on the key that types Q is not.
        let input = press(Key::A, Some(Key::Q), Modifiers::COMMAND);
        assert_eq!(triggered(&input, false), vec![CommandId::Quit]);
        let input = press(Key::Q, Some(Key::A), Modifiers::COMMAND);
        assert!(triggered(&input, false).is_empty());
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let input = press(Key::Q, Some(Key::Q), Modifiers::COMMAND | Modifiers::SHIFT);
        assert!(triggered(&input, false).is_empty());
        let input = press(Key::Q, Some(Key::Q), Modifiers::NONE);
        assert!(triggered(&input, false).is_empty());
    }

    #[test]
    fn labels_follow_the_typed_layout() {
        let mut layout = LayoutMap::default();
        let s = Shortcut::command(Key::Q);
        assert_eq!(s.label_in(false, &layout), "Ctrl+Q");
        let typed = |key, physical, text: &str| {
            vec![
                egui::Event::Key {
                    key,
                    physical_key: Some(physical),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Text(text.to_owned()),
            ]
        };
        // Russian: the key of Q types й.
        assert!(layout.observe(&typed(Key::Q, Key::Q, "й")));
        assert_eq!(s.label_in(false, &layout), "Ctrl+Й");
        assert_eq!(s.label_in(true, &layout), "⌘Й");
        assert!(!layout.observe(&typed(Key::Q, Key::Q, "Й")));
        // AZERTY: the key in the place of Q types a.
        let mut azerty = LayoutMap::default();
        azerty.observe(&typed(Key::A, Key::Q, "a"));
        assert_eq!(s.label_in(false, &azerty), "Ctrl+A");
        // Russian: the key of the comma types б, so Ctrl+, reads Ctrl+Б.
        layout.observe(&typed(Key::Comma, Key::Comma, "б"));
        assert_eq!(
            Shortcut::command(Key::Comma).label_in(false, &layout),
            "Ctrl+Б"
        );
        // Punctuation and text from an input method are not learnt.
        let mut other = LayoutMap::default();
        assert!(!other.observe(&typed(Key::Slash, Key::Slash, ".")));
        assert!(!other.observe(&typed(Key::W, Key::W, "ab")));
    }

    #[test]
    fn labels() {
        let s = Shortcut::command(Key::Q);
        assert_eq!(s.label(false), "Ctrl+Q");
        assert_eq!(s.label(true), "⌘Q");
    }

    #[test]
    fn typing_keeps_plain_keys_for_the_text_field() {
        let press = |key, modifiers| {
            let mut input = egui::InputState::default();
            input.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            });
            input
        };
        let f = press(Key::F, Modifiers::NONE);
        assert_eq!(triggered(&f, false), vec![CommandId::ViewFrame]);
        assert!(triggered(&f, true).is_empty());
        let f1 = press(Key::F1, Modifiers::NONE);
        assert_eq!(triggered(&f1, true), vec![CommandId::Help]);
        let quit = press(Key::Q, Modifiers::COMMAND);
        assert_eq!(triggered(&quit, true), vec![CommandId::Quit]);
    }
}
