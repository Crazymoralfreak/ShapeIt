//! Design tokens and themes of ShapeIt.
//!
//! Interface code takes colours only from a [`Palette`], never from
//! literals (`cargo xtask theme-check` enforces it outside this crate). A
//! theme is a TOML file in `themes/`; the built-in ones are embedded in the
//! executable. The tests check every theme with every accent for contrast
//! (WCAG 2.x: 4.5:1 for text, 3:1 for borders and marks, 7:1 for text of the
//! high contrast themes) and the comparison colours for colour blindness.

pub mod color;

use std::sync::OnceLock;

use egui::{Color32, Stroke, Theme, ThemePreference, Visuals};
use serde::Deserialize;

pub use color::{contrast_ratio, parse_hex};

const BUILTIN_SOURCES: [&str; 8] = [
    include_str!("../themes/light.toml"),
    include_str!("../themes/dark.toml"),
    include_str!("../themes/high-contrast-light.toml"),
    include_str!("../themes/high-contrast-dark.toml"),
    include_str!("../themes/graphite.toml"),
    include_str!("../themes/drafting.toml"),
    include_str!("../themes/blueprint.toml"),
    include_str!("../themes/warm.toml"),
];
const ACCENTS_SOURCE: &str = include_str!("../themes/accents.toml");

/// Minimal contrast of text, by WCAG AA.
pub const TEXT_CONTRAST: f32 = 4.5;
/// Minimal contrast of text in high contrast themes, by WCAG AAA.
pub const HIGH_TEXT_CONTRAST: f32 = 7.0;
/// Minimal contrast of borders, focus marks and other non-text elements.
pub const UI_CONTRAST: f32 = 3.0;

/// A theme as written in its TOML file.
#[derive(Clone, Debug, Deserialize)]
pub struct ThemeSpec {
    pub id: String,
    pub name_en: String,
    pub name_ru: String,
    pub dark: bool,
    pub high_contrast: bool,
    pub colors: ThemeColors,
}

/// The colour tokens of a theme file, as `#RRGGBB`.
#[derive(Clone, Debug, Deserialize)]
pub struct ThemeColors {
    pub surface: String,
    pub surface_sunken: String,
    pub surface_raised: String,
    pub border: String,
    pub text: String,
    pub text_muted: String,
    pub danger: String,
    pub warning: String,
    pub success: String,
    pub diff_added: String,
    pub diff_removed: String,
    pub diff_changed: String,
    /// A fixed accent; themes that have one ignore the accent setting.
    pub accent: Option<String>,
}

/// An accent colour, with variants for light and dark themes.
#[derive(Clone, Debug, Deserialize)]
pub struct AccentSpec {
    pub id: String,
    pub name_en: String,
    pub name_ru: String,
    pub light: String,
    pub dark: String,
}

#[derive(Deserialize)]
struct AccentFile {
    accent: Vec<AccentSpec>,
}

/// The built-in themes, in menu order.
pub fn builtin_themes() -> &'static [ThemeSpec] {
    static THEMES: OnceLock<Vec<ThemeSpec>> = OnceLock::new();
    THEMES.get_or_init(|| {
        BUILTIN_SOURCES
            .iter()
            .filter_map(|source| toml::from_str(source).ok())
            .collect()
    })
}

/// The accent colours, in menu order.
pub fn accents() -> &'static [AccentSpec] {
    static ACCENTS: OnceLock<Vec<AccentSpec>> = OnceLock::new();
    ACCENTS.get_or_init(|| {
        toml::from_str::<AccentFile>(ACCENTS_SOURCE)
            .map(|file| file.accent)
            .unwrap_or_default()
    })
}

/// The colours the interface draws with, resolved from a theme and an
/// accent.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub high_contrast: bool,
    pub surface: Color32,
    pub surface_sunken: Color32,
    pub surface_raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    /// Text and icons on an accent-coloured background.
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub diff_added: Color32,
    pub diff_removed: Color32,
    pub diff_changed: Color32,
}

impl Palette {
    /// The palette of `theme` with `accent_id`; an unknown accent falls back
    /// to the first one.
    pub fn resolve(theme: &ThemeSpec, accent_id: &str) -> Option<Self> {
        let c = &theme.colors;
        let surface = parse_hex(&c.surface)?;
        let surface_sunken = parse_hex(&c.surface_sunken)?;
        let surface_raised = parse_hex(&c.surface_raised)?;
        let surfaces = [surface, surface_sunken, surface_raised];

        let base_accent = match &c.accent {
            Some(fixed) => parse_hex(fixed)?,
            None => {
                let all = accents();
                let spec = all
                    .iter()
                    .find(|a| a.id == accent_id)
                    .or_else(|| all.first())?;
                parse_hex(if theme.dark { &spec.dark } else { &spec.light })?
            }
        };
        let min = if theme.high_contrast {
            HIGH_TEXT_CONTRAST
        } else {
            TEXT_CONTRAST
        };
        let (accent, on_accent) = color::fit_accent(base_accent, &surfaces, theme.dark, min);

        Some(Self {
            dark: theme.dark,
            high_contrast: theme.high_contrast,
            surface,
            surface_sunken,
            surface_raised,
            border: parse_hex(&c.border)?,
            text: parse_hex(&c.text)?,
            text_muted: parse_hex(&c.text_muted)?,
            accent,
            on_accent,
            danger: parse_hex(&c.danger)?,
            warning: parse_hex(&c.warning)?,
            success: parse_hex(&c.success)?,
            diff_added: parse_hex(&c.diff_added)?,
            diff_removed: parse_hex(&c.diff_removed)?,
            diff_changed: parse_hex(&c.diff_changed)?,
        })
    }

    /// egui visuals built from this palette.
    pub fn visuals(&self) -> Visuals {
        let mut v = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        let line = if self.high_contrast { 2.0 } else { 1.0 };
        v.override_text_color = Some(self.text);
        v.panel_fill = self.surface;
        v.window_fill = self.surface_raised;
        v.window_stroke = Stroke::new(line, self.border);
        v.extreme_bg_color = self.surface_sunken;
        v.faint_bg_color = self.surface_raised;
        v.hyperlink_color = self.accent;
        v.error_fg_color = self.danger;
        v.warn_fg_color = self.warning;
        v.selection.bg_fill = self.accent;
        v.selection.stroke = Stroke::new(line, self.on_accent);
        v.widgets.noninteractive.bg_fill = self.surface;
        v.widgets.noninteractive.weak_bg_fill = self.surface;
        v.widgets.noninteractive.bg_stroke = Stroke::new(line, self.border);
        v.widgets.noninteractive.fg_stroke = Stroke::new(line, self.text);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.fg_stroke = Stroke::new(line, self.text);
            w.bg_fill = self.surface_raised;
            w.weak_bg_fill = self.surface_raised;
        }
        v.widgets.inactive.bg_stroke = Stroke::new(line, self.border);
        v.widgets.hovered.bg_stroke = Stroke::new(line + 1.0, self.accent);
        v.widgets.active.bg_stroke = Stroke::new(line + 1.0, self.accent);
        v.widgets.open.bg_stroke = Stroke::new(line, self.accent);
        v.text_cursor.stroke = Stroke::new(2.0, self.accent);
        v
    }
}

/// The theme setting: one of the built-in ids, or `system`.
pub const SYSTEM_THEME: &str = "system";

/// Installs the theme `theme_id` with `accent_id` into `ctx`. `system`
/// follows the light or dark setting of the system with the Light and Dark
/// themes. An unknown id falls back to `system`. Switching needs no restart.
pub fn apply(ctx: &egui::Context, theme_id: &str, accent_id: &str) {
    let find = |id: &str| builtin_themes().iter().find(|t| t.id == id);
    let palette = |id: &str| find(id).and_then(|t| Palette::resolve(t, accent_id));

    match find(theme_id).and_then(|t| Palette::resolve(t, accent_id)) {
        Some(p) if theme_id != SYSTEM_THEME => {
            let slot = if p.dark { Theme::Dark } else { Theme::Light };
            ctx.set_visuals_of(slot, p.visuals());
            ctx.set_theme(slot);
        }
        _ => {
            if let Some(light) = palette("light") {
                ctx.set_visuals_of(Theme::Light, light.visuals());
            }
            if let Some(dark) = palette("dark") {
                ctx.set_visuals_of(Theme::Dark, dark.visuals());
            }
            ctx.set_theme(ThemePreference::System);
        }
    }
}

#[cfg(test)]
mod tests;
