//! Where ShapeIt keeps its data, and the settings file.
//!
//! The installed copy uses the folders of the system (`%APPDATA%`,
//! `~/Library/Application Support`, `~/.config` and friends). A copy with a
//! file named `portable` next to the executable keeps everything in a `data`
//! folder next to itself, so it can live on a USB stick and leave nothing on
//! the computer.
//!
//! Settings are TOML. Unknown keys are ignored and missing keys take their
//! defaults, so a file of an older or newer version still loads. A file that
//! cannot be read is set aside as `settings.toml.bak` and the defaults are
//! used; the window tells the user so. Saving writes a temporary file and
//! renames it, so a crash never leaves half a file. Secrets never go here:
//! they live in the system keyring.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Name of the marker file that turns a copy into a portable one.
pub const PORTABLE_MARKER: &str = "portable";
const SETTINGS_FILE: &str = "settings.toml";

/// The folders of one copy of ShapeIt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub portable: bool,
    /// Settings, themes, keymaps.
    pub config: PathBuf,
    /// Autosaves, logs, crash dumps.
    pub data: PathBuf,
    /// Anything that can be rebuilt: thumbnails, tessellation caches.
    pub cache: PathBuf,
}

impl Paths {
    /// The folders for the running executable.
    pub fn detect() -> Result<Self, PathsError> {
        let exe = std::env::current_exe().map_err(PathsError::NoExecutable)?;
        let exe_dir = exe.parent().ok_or(PathsError::NoHome)?;
        if exe_dir.join(PORTABLE_MARKER).is_file() {
            return Ok(Self::portable_in(exe_dir));
        }
        let dirs = directories::ProjectDirs::from("", "", "ShapeIt").ok_or(PathsError::NoHome)?;
        Ok(Self {
            portable: false,
            config: dirs.config_dir().to_path_buf(),
            data: dirs.data_local_dir().to_path_buf(),
            cache: dirs.cache_dir().to_path_buf(),
        })
    }

    /// The folders of a portable copy whose executable is in `exe_dir`.
    pub fn portable_in(exe_dir: &Path) -> Self {
        let root = exe_dir.join("data");
        Self {
            portable: true,
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
        }
    }

    /// The user's own themes.
    pub fn themes_dir(&self) -> PathBuf {
        self.config.join("themes")
    }

    /// The user's own blanks (plan Д-4).
    pub fn blanks_dir(&self) -> PathBuf {
        self.config.join("blanks")
    }

    /// The user's scripts, run as commands (plan Д-15).
    pub fn scripts_dir(&self) -> PathBuf {
        self.config.join("scripts")
    }

    /// The user's own lighting environments, `.hdr` files (plan фаза 9).
    pub fn environments_dir(&self) -> PathBuf {
        self.config.join("environments")
    }

    /// The user's own materials, `.shapeit-material` files (plan фаза 9).
    pub fn materials_dir(&self) -> PathBuf {
        self.config.join("materials")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join(SETTINGS_FILE)
    }
}

#[derive(Debug)]
pub enum PathsError {
    NoExecutable(io::Error),
    /// The system reports no home folder for the user.
    NoHome,
}

impl std::fmt::Display for PathsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PathsError::NoExecutable(e) => write!(f, "the path of the program is unknown: {e}"),
            PathsError::NoHome => f.write_str("the system reports no home folder"),
        }
    }
}

impl std::error::Error for PathsError {}

/// Everything the user chose in the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Id of the interface theme, see `shapeit_ui_kit::ThemeId`.
    pub theme: String,
    /// Id of the accent colour.
    pub accent: String,
    /// `ru`, `en`, or empty for the language of the system.
    pub language: String,
    pub updates: UpdateSettings,
    /// Draw without the graphics card, with the software rasteriser of the
    /// system (WARP, llvmpipe). Slower; for machines whose driver fails.
    pub software_render: bool,
    /// Time of the newest crash note the user was told about.
    pub crash_seen: Option<u64>,
    /// Documents opened or saved lately, newest first.
    pub recent: Vec<String>,
    /// MCP clients of the open window may accept their own proposals.
    /// Off: the person accepts in the window.
    pub accept_external: bool,
    pub chat: ChatSettings,
    /// Digits after the separator in the sizes the view shows.
    pub decimals: u8,
    /// Sizes of what is selected and under the pointer, in the view.
    pub show_sizes: bool,
    /// The toolbar under the menu (plan Д-41), and names under its icons.
    pub toolbar: bool,
    pub rail_labels: bool,
    /// Views and panels move smoothly instead of jumping.
    pub animations: bool,
    /// The size of the interface, per cent (75–200).
    pub ui_scale: u32,
    /// Room between controls: 0 compact, 1 usual, 2 spacious (touch, pen).
    pub density: u8,
    /// Keys changed by the user: command name to keys, empty for none.
    pub keys: std::collections::BTreeMap<String, String>,
    /// Commands taken off the tool rail.
    pub hidden_tools: Vec<String>,
    /// The history timeline along the bottom of the view (plan phase 5).
    pub timeline: bool,
    /// How many of the last history steps are shown one by one and stay
    /// quick to change.
    pub history_steps: u32,
    /// What a union does with the history of the bodies joined: `""` asks,
    /// `remove` gives it up, `keep` leaves it.
    pub union_history: String,
    /// Show how many frames a second the window draws.
    pub show_frames: bool,
    /// The arrows and rings of the view: their size and the thickness of
    /// their lines, per cent.
    /// The manipulator of what is selected is shown in the view.
    pub manipulator: bool,
    pub handle_size: u32,
    pub handle_width: u32,
    /// A body whose steps take longer than this to build is offered to be
    /// fixed as it is; 0 never offers.
    pub fix_after_seconds: u32,
    /// How far each lesson went, by its id.
    pub lessons: std::collections::BTreeMap<String, LessonProgress>,
    /// Keys and mouse like another CAD (`shapeit`, `fusion`, `solidworks`,
    /// `kompas`, `blender`, `shapr3d`).
    pub preset: String,
    /// Printers to send to (plan Д-19); their keys are in the keyring.
    pub printers: Vec<PrinterSettings>,
    /// The value each tool was last confirmed with, by the tool's name.
    pub last: std::collections::BTreeMap<String, String>,
    /// Where the panels were put, by name; the rest are at home.
    pub layout: std::collections::BTreeMap<String, PanelPlace>,
    /// Where the islands of buttons over the view were carried, by name.
    pub islands: std::collections::BTreeMap<String, IslandPlace>,
    /// What the pointer lands on while drawing.
    pub snap: SnapSettings,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandPlace {
    /// `left`, `right`, `top` or `bottom`.
    pub side: String,
    /// How far along the side its middle was let go, in thousandths.
    pub at: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapSettings {
    /// Points, middles, centres, crossings and curves.
    pub objects: bool,
    /// Level with and upright over other points.
    pub guides: bool,
    pub grid: bool,
    /// The grid step, in thousandths of a millimetre.
    pub grid_step: u32,
    /// Lines and turns land on multiples of this many degrees; 0: any.
    pub angle: u32,
    /// The grid drawn on the plane of the sketch.
    pub show_grid: bool,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            objects: true,
            guides: true,
            grid: false,
            grid_step: 1000,
            angle: 15,
            show_grid: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelPlace {
    /// `left`, `right`, `top` or `bottom`.
    pub side: String,
    pub folded: bool,
    /// The width it was pulled to, points; nothing keeps its usual one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrinterSettings {
    pub id: String,
    pub name: String,
    /// `moonraker`, `octoprint` or `prusalink`.
    pub kind: String,
    pub address: String,
}

/// How far a lesson went: the step to go on from, and whether it was
/// passed to the end once.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LessonProgress {
    pub step: usize,
    pub passed: bool,
}

/// The chat model. Its key is in the keyring, never here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSettings {
    /// Base address of an OpenAI-compatible API, such as
    /// `https://api.openai.com/v1` or `http://localhost:11434/v1`. Empty:
    /// no chat model.
    pub address: String,
    /// The model's name at that address.
    pub model: String,
}

/// How many recent documents are kept.
pub const RECENT: usize = 8;

impl Settings {
    /// Puts `path` first among the recent documents.
    pub fn remember(&mut self, path: &std::path::Path) {
        let path = path.display().to_string();
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT);
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".to_owned(),
            accent: "blue".to_owned(),
            language: String::new(),
            updates: UpdateSettings::default(),
            software_render: false,
            crash_seen: None,
            recent: Vec::new(),
            accept_external: false,
            chat: ChatSettings::default(),
            decimals: 2,
            show_sizes: true,
            toolbar: true,
            rail_labels: false,
            animations: true,
            ui_scale: 100,
            density: 1,
            keys: Default::default(),
            hidden_tools: Vec::new(),
            timeline: true,
            history_steps: 20,
            union_history: String::new(),
            show_frames: false,
            manipulator: true,
            handle_size: 100,
            handle_width: 100,
            fix_after_seconds: 30,
            lessons: std::collections::BTreeMap::new(),
            preset: "shapeit".to_owned(),
            printers: Vec::new(),
            last: std::collections::BTreeMap::new(),
            layout: std::collections::BTreeMap::new(),
            islands: std::collections::BTreeMap::new(),
            snap: SnapSettings::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Check for a new version on start, at most once a day.
    pub check: bool,
    /// Unix time of the last check.
    pub last_check: Option<u64>,
    /// The version the user chose to skip.
    pub skipped_version: Option<String>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            check: true,
            last_check: None,
            skipped_version: None,
        }
    }
}

/// What happened while loading the settings, for the window to tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadNotice {
    /// The file could not be read as settings; it was moved to this path
    /// and the defaults are used.
    SetAside(PathBuf),
}

/// Loads the settings from `file`. Never fails: a missing file gives the
/// defaults, a broken one is set aside.
pub fn load(file: &Path) -> (Settings, Option<LoadNotice>) {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Settings::default(), None),
        Err(_) => return (Settings::default(), set_aside(file)),
    };
    match toml::from_str::<Settings>(&text) {
        Ok(settings) => (settings, None),
        Err(_) => (Settings::default(), set_aside(file)),
    }
}

fn set_aside(file: &Path) -> Option<LoadNotice> {
    let backup = file.with_extension("toml.bak");
    fs::rename(file, &backup)
        .ok()
        .map(|()| LoadNotice::SetAside(backup))
}

/// Saves the settings to `file`, creating its folder.
pub fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    let text = toml::to_string_pretty(settings).map_err(io::Error::other)?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = file.with_extension("toml.tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, file)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, notice) = load(&dir.path().join("settings.toml"));
        assert_eq!(settings, Settings::default());
        assert_eq!(notice, None);
    }

    #[test]
    fn saved_settings_load_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("settings.toml");
        let settings = Settings {
            theme: "graphite".into(),
            language: "ru".into(),
            ..Settings::default()
        };
        save(&file, &settings).unwrap();
        assert_eq!(load(&file), (settings, None));
    }

    #[test]
    fn unknown_and_missing_keys_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.toml");
        fs::write(&file, "theme = \"dark\"\nfuture_option = 3\n").unwrap();
        let (settings, notice) = load(&file);
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.accent, "blue");
        assert_eq!(notice, None);
    }

    #[test]
    fn broken_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.toml");
        fs::write(&file, "theme = [unclosed").unwrap();
        let (settings, notice) = load(&file);
        assert_eq!(settings, Settings::default());
        let backup = dir.path().join("settings.toml.bak");
        assert_eq!(notice, Some(LoadNotice::SetAside(backup.clone())));
        assert!(backup.is_file());
        assert!(!file.exists());
    }

    #[test]
    fn paths_with_cyrillic_and_spaces_work() {
        let dir = tempfile::tempdir().unwrap();
        let exe_dir = dir.path().join("Мои программы").join("Shape It");
        let paths = Paths::portable_in(&exe_dir);
        save(&paths.settings_file(), &Settings::default()).unwrap();
        assert_eq!(load(&paths.settings_file()).1, None);
        assert!(paths.config.starts_with(&exe_dir));
    }
}
