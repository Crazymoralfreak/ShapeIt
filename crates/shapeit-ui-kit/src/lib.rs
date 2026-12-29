//! Design tokens and themes of ShapeIt.
//!
//! Interface code takes colours only from a [`Palette`], never from
//! literals (`cargo xtask theme-check` enforces it outside this crate). A
//! theme is a TOML file in `themes/`; the built-in ones are embedded in the
//! executable. The tests check every theme with every accent for contrast
//! (WCAG 2.x: 4.5:1 for text, 3:1 for borders and marks, 7:1 for text of the
//! high contrast themes) and the comparison colours for colour blindness.

pub mod color;
mod material;
pub mod user;

use std::sync::OnceLock;

use egui::{Color32, Stroke, Theme, ThemePreference, Visuals};
use serde::{Deserialize, Serialize};

pub use color::{contrast_ratio, parse_hex, to_hex};
pub use material::{Sample, heat_colour, material_ball, material_colour};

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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeSpec {
    pub id: String,
    pub name_en: String,
    pub name_ru: String,
    pub dark: bool,
    pub high_contrast: bool,
    pub colors: ThemeColors,
    /// Colours of the 3D view. Themes written before it existed get the
    /// ones of the built-in light or dark theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<ViewportColors>,
}

/// The colour tokens of the 3D view, as `#RRGGBB`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewportColors {
    pub background_top: String,
    pub background_bottom: String,
    pub grid_minor: String,
    pub grid_major: String,
    pub axis_x: String,
    pub axis_y: String,
    pub axis_z: String,
    pub edges: String,
    pub faces: String,
}

/// A drawing is shown as it prints, in every theme.
pub const PAPER: Color32 = Color32::from_rgb(250, 250, 248);
pub const INK: Color32 = Color32::from_rgb(20, 20, 24);
/// Hidden and centre lines.
pub const PENCIL: Color32 = Color32::from_rgb(110, 110, 120);

/// The resolved colours of the 3D view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportPalette {
    pub background_top: Color32,
    pub background_bottom: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub axis_x: Color32,
    pub axis_y: Color32,
    pub axis_z: Color32,
    pub edges: Color32,
    pub faces: Color32,
    /// Selected things: the accent.
    pub selection: Color32,
}

/// Minimal contrast of the major grid lines with the background; the minor
/// lines are only a hint and have no minimum.
pub const GRID_CONTRAST: f32 = 1.6;

impl ViewportColors {
    /// The viewport colours of the built-in light or dark theme.
    pub fn fallback(dark: bool) -> Self {
        let id = if dark { "dark" } else { "light" };
        builtin_themes()
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.viewport.clone())
            .unwrap_or_else(|| Self {
                background_top: "#808080".into(),
                background_bottom: "#808080".into(),
                grid_minor: "#909090".into(),
                grid_major: "#C0C0C0".into(),
                axis_x: "#FF0000".into(),
                axis_y: "#00A000".into(),
                axis_z: "#0000FF".into(),
                edges: "#000000".into(),
                faces: "#C0C0C0".into(),
            })
    }

    fn resolve(&self, selection: Color32) -> Option<ViewportPalette> {
        Some(ViewportPalette {
            background_top: parse_hex(&self.background_top)?,
            background_bottom: parse_hex(&self.background_bottom)?,
            grid_minor: parse_hex(&self.grid_minor)?,
            grid_major: parse_hex(&self.grid_major)?,
            axis_x: parse_hex(&self.axis_x)?,
            axis_y: parse_hex(&self.axis_y)?,
            axis_z: parse_hex(&self.axis_z)?,
            edges: parse_hex(&self.edges)?,
            faces: parse_hex(&self.faces)?,
            selection,
        })
    }
}

/// The colour tokens of a theme file, as `#RRGGBB`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    pub viewport: ViewportPalette,
}

impl Palette {
    /// The palette of `theme` with `accent_id`; an unknown accent falls back
    /// to the first one.
    pub fn resolve(theme: &ThemeSpec, accent_id: &str) -> Option<Self> {
        Self::resolve_with(theme, accent_id, None)
    }

    /// Like [`Palette::resolve`]; the accent `system` takes `system_accent`,
    /// fitted to the theme like any other accent.
    pub fn resolve_with(
        theme: &ThemeSpec,
        accent_id: &str,
        system_accent: Option<Color32>,
    ) -> Option<Self> {
        let c = &theme.colors;
        let surface = parse_hex(&c.surface)?;
        let surface_sunken = parse_hex(&c.surface_sunken)?;
        let surface_raised = parse_hex(&c.surface_raised)?;
        let surfaces = [surface, surface_sunken, surface_raised];

        let base_accent = match (&c.accent, system_accent) {
            (Some(fixed), _) => parse_hex(fixed)?,
            (None, Some(system)) if accent_id == SYSTEM_ACCENT => system,
            (None, _) => {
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
        let viewport = match &theme.viewport {
            Some(v) => v.resolve(accent)?,
            None => ViewportColors::fallback(theme.dark).resolve(accent)?,
        };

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
            viewport,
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
        // The rail of a slider and the box of a tick: on the surface's own
        // colour neither could be seen.
        v.widgets.inactive.bg_fill = self.border;
        v.slider_trailing_fill = true;
        v.widgets.hovered.bg_stroke = Stroke::new(line + 1.0, self.accent);
        v.widgets.active.bg_stroke = Stroke::new(line + 1.0, self.accent);
        v.widgets.open.bg_stroke = Stroke::new(line, self.accent);
        v.text_cursor.stroke = Stroke::new(2.0, self.accent);
        let card = egui::CornerRadius::same(CARD_RADIUS);
        v.window_corner_radius = card;
        v.menu_corner_radius = card;
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = egui::CornerRadius::same(RADIUS);
        }
        v
    }
}

/// The theme setting: one of the built-in ids, or `system`.
pub const SYSTEM_THEME: &str = "system";

/// A pair of colours of a palette whose contrast is below its minimum.
#[derive(Clone, Debug, PartialEq)]
pub struct ContrastProblem {
    /// Token names, e.g. `text_muted` and `surface_raised`.
    pub foreground: &'static str,
    pub background: &'static str,
    pub ratio: f32,
    pub minimum: f32,
}

/// Every pair of `palette` that is below its minimum contrast: text and
/// marks on each surface, and text on the accent.
pub fn contrast_problems(p: &Palette) -> Vec<ContrastProblem> {
    let text_min = if p.high_contrast {
        HIGH_TEXT_CONTRAST
    } else {
        TEXT_CONTRAST
    };
    let mut problems = Vec::new();
    let surfaces = [
        ("surface", p.surface),
        ("surface_sunken", p.surface_sunken),
        ("surface_raised", p.surface_raised),
    ];
    for (background, bg) in surfaces {
        for (foreground, fg, minimum) in [
            ("text", p.text, text_min),
            ("text_muted", p.text_muted, text_min),
            ("accent", p.accent, text_min),
            ("danger", p.danger, text_min),
            ("warning", p.warning, text_min),
            ("success", p.success, text_min),
            ("border", p.border, UI_CONTRAST),
            ("diff_added", p.diff_added, UI_CONTRAST),
            ("diff_removed", p.diff_removed, UI_CONTRAST),
            ("diff_changed", p.diff_changed, UI_CONTRAST),
        ] {
            let ratio = contrast_ratio(fg, bg);
            if ratio < minimum {
                problems.push(ContrastProblem {
                    foreground,
                    background,
                    ratio,
                    minimum,
                });
            }
        }
    }
    let v = &p.viewport;
    let grid_min = if p.high_contrast {
        UI_CONTRAST
    } else {
        GRID_CONTRAST
    };
    for (background, bg) in [
        ("background_top", v.background_top),
        ("background_bottom", v.background_bottom),
    ] {
        for (foreground, fg, minimum) in [
            ("axis_x", v.axis_x, UI_CONTRAST),
            ("axis_y", v.axis_y, UI_CONTRAST),
            ("axis_z", v.axis_z, UI_CONTRAST),
            ("grid_major", v.grid_major, grid_min),
        ] {
            let ratio = contrast_ratio(fg, bg);
            if ratio < minimum {
                problems.push(ContrastProblem {
                    foreground,
                    background,
                    ratio,
                    minimum,
                });
            }
        }
    }
    let ratio = contrast_ratio(v.edges, v.faces);
    if ratio < UI_CONTRAST {
        problems.push(ContrastProblem {
            foreground: "edges",
            background: "faces",
            ratio,
            minimum: UI_CONTRAST,
        });
    }
    let ratio = contrast_ratio(p.on_accent, p.accent);
    if ratio < text_min {
        problems.push(ContrastProblem {
            foreground: "on_accent",
            background: "accent",
            ratio,
            minimum: text_min,
        });
    }
    problems
}

/// The accent id that follows the accent colour of the system.
pub const SYSTEM_ACCENT: &str = "system";

/// What the system says about appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemLook {
    pub accent: Option<Color32>,
    /// With the `system` theme, the high-contrast themes are used.
    pub high_contrast: bool,
}

impl SystemLook {
    /// From the accent of the system as sRGB bytes.
    pub fn new(accent: Option<(u8, u8, u8)>, high_contrast: bool) -> Self {
        Self {
            accent: accent.map(|(r, g, b)| Color32::from_rgb(r, g, b)),
            high_contrast,
        }
    }
}

/// Arrows, marks and signs such as ⌀ are not in the text font: the
/// monospace one, which has them, stands behind it.
fn add_symbol_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mono = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .and_then(|names| names.first().cloned());
    if let (Some(mono), Some(text)) = (
        mono,
        fonts.families.get_mut(&egui::FontFamily::Proportional),
    ) {
        text.push(mono);
    }
    ctx.set_fonts(fonts);
}

/// Corner radius of buttons, fields and segments.
pub const RADIUS: u8 = 8;
/// Corner radius of windows and cards.
/// The tint that leaves a picture's own colours.
pub const UNTINTED: egui::Color32 = egui::Color32::WHITE;

pub const CARD_RADIUS: u8 = 12;

/// The one shape of every control: the same sizes, spacing and corners in
/// all themes.
fn apply_shape(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        use egui::{CornerRadius, FontId, TextStyle};
        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.button_padding = egui::vec2(10.0, 4.0);
        spacing.interact_size.y = 28.0;
        spacing.window_margin = egui::Margin::same(14);
        spacing.menu_margin = egui::Margin::same(8);
        // A label over a card must not take the card's click. Text that is
        // worth copying asks for it itself.
        style.interaction.selectable_labels = false;
        // A strip that only goes sideways goes with the ordinary wheel: few
        // mice have another.
        style.always_scroll_the_only_direction = true;
        // The edge of a side panel is easy to take hold of.
        style.interaction.resize_grab_radius_side = 8.0;
        for (name, size) in [
            (TextStyle::Heading, 18.0),
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
            (TextStyle::Small, 12.0),
        ] {
            style.text_styles.insert(name, FontId::proportional(size));
        }
        let radius = CornerRadius::same(RADIUS);
        let visuals = &mut style.visuals;
        visuals.window_corner_radius = CornerRadius::same(CARD_RADIUS);
        visuals.menu_corner_radius = CornerRadius::same(CARD_RADIUS);
        for w in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            w.corner_radius = radius;
        }
    });
}

/// Installs the theme `theme_id` with `accent_id` into `ctx`. `system`
/// follows the light or dark setting of the system with the Light and Dark
/// themes, or the high-contrast ones when the system asks for high
/// contrast. An unknown id falls back to `system`. Switching needs no
/// restart. `extra` are the user's own themes.
pub fn apply(
    ctx: &egui::Context,
    theme_id: &str,
    accent_id: &str,
    system: SystemLook,
    extra: &[ThemeSpec],
) {
    add_symbol_font(ctx);
    apply_shape(ctx);
    let find = |id: &str| extra.iter().chain(builtin_themes()).find(|t| t.id == id);
    let palette =
        |id: &str| find(id).and_then(|t| Palette::resolve_with(t, accent_id, system.accent));
    let (light_id, dark_id) = if system.high_contrast {
        ("high-contrast-light", "high-contrast-dark")
    } else {
        ("light", "dark")
    };

    match palette(theme_id) {
        Some(p) if theme_id != SYSTEM_THEME => {
            let slot = if p.dark { Theme::Dark } else { Theme::Light };
            ctx.set_visuals_of(slot, p.visuals());
            ctx.set_theme(slot);
        }
        _ => {
            if let Some(light) = palette(light_id) {
                ctx.set_visuals_of(Theme::Light, light.visuals());
            }
            if let Some(dark) = palette(dark_id) {
                ctx.set_visuals_of(Theme::Dark, dark.visuals());
            }
            ctx.set_theme(ThemePreference::System);
        }
    }
}

/// The palette in use: that of `theme_id`, or for the `system` theme the
/// light or dark one egui currently shows. Same arguments as [`apply`].
pub fn active_palette(
    ctx: &egui::Context,
    theme_id: &str,
    accent_id: &str,
    system: SystemLook,
    extra: &[ThemeSpec],
) -> Palette {
    let find = |id: &str| extra.iter().chain(builtin_themes()).find(|t| t.id == id);
    let palette =
        |id: &str| find(id).and_then(|t| Palette::resolve_with(t, accent_id, system.accent));
    if theme_id != SYSTEM_THEME
        && let Some(p) = palette(theme_id)
    {
        return p;
    }
    let dark = ctx.theme() == Theme::Dark;
    let id = match (system.high_contrast, dark) {
        (true, true) => "high-contrast-dark",
        (true, false) => "high-contrast-light",
        (false, true) => "dark",
        (false, false) => "light",
    };
    palette(id)
        .or_else(|| palette("light"))
        .unwrap_or_else(fallback_palette)
}

/// Only reached if the built-in themes failed to load, which the tests
/// rule out; keeps the window drawable anyway.
fn fallback_palette() -> Palette {
    let grey = Color32::from_gray;
    Palette {
        dark: false,
        high_contrast: false,
        surface: grey(250),
        surface_sunken: grey(240),
        surface_raised: grey(255),
        border: grey(110),
        text: grey(20),
        text_muted: grey(70),
        accent: grey(40),
        on_accent: grey(255),
        danger: grey(20),
        warning: grey(20),
        success: grey(20),
        diff_added: grey(20),
        diff_removed: grey(20),
        diff_changed: grey(20),
        viewport: ViewportPalette {
            background_top: grey(235),
            background_bottom: grey(215),
            grid_minor: grey(200),
            grid_major: grey(150),
            axis_x: grey(60),
            axis_y: grey(60),
            axis_z: grey(60),
            edges: grey(20),
            faces: grey(190),
            selection: grey(40),
        },
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod selected_text {
    use super::*;

    /// A picked button writes in the colour made for the accent: nothing may
    /// force the ordinary text colour over it.
    #[test]
    fn a_selected_widget_keeps_its_own_text_colour() {
        for theme in builtin_themes() {
            let Some(palette) = Palette::resolve_with(theme, "blue", None) else {
                continue;
            };
            let visuals = palette.visuals();
            assert_eq!(visuals.override_text_color, None, "{}", theme.id);
            assert_eq!(visuals.selection.stroke.color, palette.on_accent);
        }
    }
}
