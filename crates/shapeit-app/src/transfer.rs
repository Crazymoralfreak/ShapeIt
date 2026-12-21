//! Moving settings to another computer: one TOML file with the settings and
//! the user's own themes. Secrets are not in it — they live only in the
//! system keyring — and neither are machine-specific values such as the
//! time of the last update check.

use serde::{Deserialize, Serialize};
use shapeit_settings::Settings;
use shapeit_ui_kit::ThemeSpec;

/// What the file holds.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    /// The format of the file, for later changes.
    pub format: u32,
    pub settings: Settings,
    #[serde(default)]
    pub themes: Vec<ThemeSpec>,
}

pub const FORMAT: u32 = 1;

pub fn export(settings: &Settings, themes: &[ThemeSpec]) -> String {
    let mut settings = settings.clone();
    settings.updates.last_check = None;
    toml::to_string_pretty(&Bundle {
        format: FORMAT,
        settings,
        themes: themes.to_vec(),
    })
    .unwrap_or_default()
}

/// Reads a bundle; its themes become user themes. `current` keeps the
/// values that belong to this machine.
pub fn import(text: &str, current: &Settings) -> Result<Bundle, String> {
    let mut bundle: Bundle = toml::from_str(text).map_err(|e| e.message().to_owned())?;
    if bundle.format > FORMAT {
        return Err(format!(
            "format {} is newer than this version of ShapeIt",
            bundle.format
        ));
    }
    bundle.settings.updates.last_check = current.updates.last_check;
    let mut themes = Vec::new();
    for theme in bundle.themes {
        let text = shapeit_ui_kit::user::to_toml(&theme);
        themes.push(shapeit_ui_kit::user::parse(&text).map_err(|e| e.to_string())?);
    }
    bundle.themes = themes;
    Ok(bundle)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_choices_and_drops_machine_values() {
        let mut settings = Settings {
            accent: "green".into(),
            language: "ru".into(),
            ..Settings::default()
        };
        settings.updates.last_check = Some(123);
        let mut theme = shapeit_ui_kit::builtin_themes()[1].clone();
        theme.id = "user-night".into();
        let text = export(&settings, std::slice::from_ref(&theme));
        assert!(!text.contains("last_check"));

        let here = Settings {
            updates: shapeit_settings::UpdateSettings {
                last_check: Some(999),
                ..Default::default()
            },
            ..Settings::default()
        };
        let bundle = import(&text, &here).unwrap();
        assert_eq!(bundle.settings.accent, "green");
        assert_eq!(bundle.settings.updates.last_check, Some(999));
        assert_eq!(bundle.themes, vec![theme]);
    }

    #[test]
    fn newer_or_broken_files_are_refused() {
        let s = Settings::default();
        assert!(import("format = 99\n[settings]\n", &s).is_err());
        assert!(import("not toml", &s).is_err());
    }
}
