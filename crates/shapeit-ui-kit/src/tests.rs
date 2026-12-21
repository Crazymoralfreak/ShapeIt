#![allow(clippy::panic)]

use super::color::{Deficiency, delta_e, linear};
use super::*;

/// Smallest ΔE*76 between two comparison colours, also as seen with each
/// colour vision deficiency. Hatching and labels carry the meaning too
/// (plan §2.3); colour is the quickest cue and must stay distinct.
const DIFF_DISTANCE: f32 = 15.0;

fn all_palettes() -> Vec<(String, Palette)> {
    let mut out = Vec::new();
    for theme in builtin_themes() {
        for accent in accents() {
            let palette = Palette::resolve(theme, &accent.id);
            assert!(palette.is_some(), "{} has an invalid colour", theme.id);
            if let Some(p) = palette {
                out.push((format!("{} + {}", theme.id, accent.id), p));
            }
        }
    }
    out
}

#[test]
fn all_theme_files_parse() {
    assert_eq!(builtin_themes().len(), BUILTIN_SOURCES.len());
    for source in BUILTIN_SOURCES {
        if let Err(e) = toml::from_str::<ThemeSpec>(source) {
            panic!("theme file does not parse: {e}");
        }
    }
    assert_eq!(accents().len(), 5);
}

#[test]
fn ids_are_unique_and_names_present() {
    let mut ids: Vec<&str> = builtin_themes().iter().map(|t| t.id.as_str()).collect();
    ids.extend(accents().iter().map(|a| a.id.as_str()));
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count, "duplicate theme or accent id");
    assert!(!ids.contains(&SYSTEM_THEME));
    for t in builtin_themes() {
        assert!(!t.name_en.is_empty() && !t.name_ru.is_empty(), "{}", t.id);
    }
}

#[test]
fn every_theme_with_every_accent_has_enough_contrast() {
    for (name, p) in all_palettes() {
        let text_min = if p.high_contrast {
            HIGH_TEXT_CONTRAST
        } else {
            TEXT_CONTRAST
        };
        let surfaces = [
            ("surface", p.surface),
            ("surface_sunken", p.surface_sunken),
            ("surface_raised", p.surface_raised),
        ];
        for (bg_name, bg) in surfaces {
            for (fg_name, fg, min) in [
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
                assert!(
                    ratio >= min,
                    "{name}: {fg_name} on {bg_name} is {ratio:.2}:1, needs {min}:1"
                );
            }
        }
        let ratio = contrast_ratio(p.on_accent, p.accent);
        assert!(ratio >= text_min, "{name}: text on accent is {ratio:.2}:1");
    }
}

#[test]
fn comparison_colours_stay_distinct_with_colour_blindness() {
    for theme in builtin_themes() {
        let Some(p) = Palette::resolve(theme, "blue") else {
            panic!("{} does not resolve", theme.id);
        };
        let colours = [
            ("added", p.diff_added),
            ("removed", p.diff_removed),
            ("changed", p.diff_changed),
        ];
        for (i, (a_name, a)) in colours.iter().enumerate() {
            for (b_name, b) in &colours[i + 1..] {
                let normal = delta_e(linear(*a), linear(*b));
                assert!(
                    normal >= DIFF_DISTANCE,
                    "{}: {a_name}/{b_name} ΔE {normal:.1}",
                    theme.id
                );
                for d in Deficiency::ALL {
                    let e = delta_e(d.simulate(*a), d.simulate(*b));
                    assert!(
                        e >= DIFF_DISTANCE,
                        "{}: {a_name}/{b_name} with {d:?} ΔE {e:.1}",
                        theme.id
                    );
                }
            }
        }
    }
}

#[test]
fn high_contrast_themes_ignore_the_accent() {
    for theme in builtin_themes().iter().filter(|t| t.high_contrast) {
        let a = Palette::resolve(theme, "blue").map(|p| p.accent);
        let b = Palette::resolve(theme, "pink").map(|p| p.accent);
        assert_eq!(a, b, "{}", theme.id);
    }
}

#[test]
fn hex_parsing() {
    assert_eq!(
        parse_hex("#1F5FD1"),
        Some(Color32::from_rgb(0x1F, 0x5F, 0xD1))
    );
    for bad in ["1F5FD1", "#1F5FD", "#1F5FDG", "#ЖЖЖ", ""] {
        assert_eq!(parse_hex(bad), None, "{bad}");
    }
}

#[test]
fn contrast_of_black_and_white_is_21() {
    let r = contrast_ratio(Color32::BLACK, Color32::WHITE);
    assert!((r - 21.0).abs() < 0.01);
}
