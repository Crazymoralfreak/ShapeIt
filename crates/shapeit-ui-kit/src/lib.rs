//! Design tokens and themes of ShapeIt.
//!
//! Interface code takes colours only from a [`Tokens`] value, never from
//! literals; a new theme is a new set of tokens. The built-in light and dark
//! themes are checked for contrast by the tests below (WCAG AA: 4.5:1 for
//! text, 3:1 for large elements and focus marks).

use egui::{Color32, Stroke, Theme, ThemePreference, Visuals};

/// The colours of one theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    /// Background of the window and side panels.
    pub surface: Color32,
    /// Background of text fields and lists.
    pub surface_sunken: Color32,
    /// Background of cards and raised panels.
    pub surface_raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    /// Text on an accent-coloured background.
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
}

impl Tokens {
    pub fn light() -> Self {
        Self {
            dark: false,
            surface: Color32::from_rgb(0xF6, 0xF7, 0xF9),
            surface_sunken: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            border: Color32::from_rgb(0x80, 0x87, 0x92),
            text: Color32::from_rgb(0x1B, 0x1F, 0x24),
            text_muted: Color32::from_rgb(0x55, 0x5D, 0x68),
            accent: Color32::from_rgb(0x1F, 0x5F, 0xD1),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            danger: Color32::from_rgb(0xB4, 0x23, 0x18),
            warning: Color32::from_rgb(0x8A, 0x4B, 0x00),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            surface: Color32::from_rgb(0x1E, 0x20, 0x24),
            surface_sunken: Color32::from_rgb(0x15, 0x17, 0x1A),
            surface_raised: Color32::from_rgb(0x2A, 0x2D, 0x33),
            border: Color32::from_rgb(0x7A, 0x82, 0x8E),
            text: Color32::from_rgb(0xE8, 0xEA, 0xED),
            text_muted: Color32::from_rgb(0xAE, 0xB4, 0xBD),
            accent: Color32::from_rgb(0x6E, 0xA8, 0xFF),
            on_accent: Color32::from_rgb(0x0B, 0x14, 0x24),
            danger: Color32::from_rgb(0xFF, 0x8A, 0x80),
            warning: Color32::from_rgb(0xF5, 0xC2, 0x6B),
        }
    }

    /// egui visuals built from these tokens.
    pub fn visuals(&self) -> Visuals {
        let mut v = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        v.override_text_color = Some(self.text);
        v.panel_fill = self.surface;
        v.window_fill = self.surface_raised;
        v.window_stroke = Stroke::new(1.0, self.border);
        v.extreme_bg_color = self.surface_sunken;
        v.faint_bg_color = self.surface_raised;
        v.hyperlink_color = self.accent;
        v.error_fg_color = self.danger;
        v.warn_fg_color = self.warning;
        v.selection.bg_fill = self.accent;
        v.selection.stroke = Stroke::new(1.0, self.on_accent);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.fg_stroke = Stroke::new(1.0, self.text);
        }
        v.widgets.inactive.bg_fill = self.surface_raised;
        v.widgets.inactive.weak_bg_fill = self.surface_raised;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        v.widgets.active.bg_stroke = Stroke::new(2.0, self.accent);
        v
    }
}

/// The theme the user chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    Light,
    Dark,
    /// Follow the system.
    #[default]
    System,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System];

    /// The Fluent key of the theme name.
    pub fn label_key(self) -> &'static str {
        match self {
            ThemeChoice::Light => "theme-light",
            ThemeChoice::Dark => "theme-dark",
            ThemeChoice::System => "theme-system",
        }
    }
}

/// Installs both themes into `ctx` and selects `choice`. Switching needs no
/// restart.
pub fn apply(ctx: &egui::Context, choice: ThemeChoice) {
    ctx.set_visuals_of(Theme::Light, Tokens::light().visuals());
    ctx.set_visuals_of(Theme::Dark, Tokens::dark().visuals());
    ctx.set_theme(match choice {
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
        ThemeChoice::System => ThemePreference::System,
    });
}

/// Contrast ratio of two opaque colours by WCAG 2.x, from 1 to 21.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(c: Color32) -> f32 {
    fn channel(v: u8) -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT_MIN: f32 = 4.5;
    const UI_MIN: f32 = 3.0;

    fn check(name: &str, t: &Tokens) {
        let backgrounds = [
            ("surface", t.surface),
            ("surface_sunken", t.surface_sunken),
            ("surface_raised", t.surface_raised),
        ];
        for (bg_name, bg) in backgrounds {
            for (fg_name, fg, min) in [
                ("text", t.text, TEXT_MIN),
                ("text_muted", t.text_muted, TEXT_MIN),
                ("accent", t.accent, TEXT_MIN),
                ("danger", t.danger, TEXT_MIN),
                ("warning", t.warning, TEXT_MIN),
                ("border", t.border, UI_MIN),
            ] {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= min,
                    "{name}: {fg_name} on {bg_name} is {ratio:.2}:1, needs {min}:1"
                );
            }
        }
        let ratio = contrast_ratio(t.on_accent, t.accent);
        assert!(
            ratio >= TEXT_MIN,
            "{name}: on_accent on accent is {ratio:.2}:1"
        );
    }

    #[test]
    fn light_theme_has_enough_contrast() {
        check("light", &Tokens::light());
    }

    #[test]
    fn dark_theme_has_enough_contrast() {
        check("dark", &Tokens::dark());
    }

    #[test]
    fn contrast_of_black_and_white_is_21() {
        let r = contrast_ratio(Color32::BLACK, Color32::WHITE);
        assert!((r - 21.0).abs() < 0.01);
    }
}
