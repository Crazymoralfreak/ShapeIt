//! The user's own themes: TOML files in the `themes` folder of the
//! settings, in the same format as the built-in ones. They are made in the
//! theme editor, imported from a file or shared by exporting one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::{Palette, ThemeSpec, builtin_themes};

/// Ids of user themes start with this, so they never take a built-in id.
pub const PREFIX: &str = "user-";

/// Why a theme file was not taken.
#[derive(Debug)]
pub enum ThemeFileError {
    Io(io::Error),
    /// Not TOML of a theme, or a colour that is not `#RRGGBB`.
    Invalid(String),
}

impl std::fmt::Display for ThemeFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThemeFileError::Io(e) => e.fmt(f),
            ThemeFileError::Invalid(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ThemeFileError {}

/// Reads a theme file and makes its id a user id.
pub fn parse(text: &str) -> Result<ThemeSpec, ThemeFileError> {
    let mut theme: ThemeSpec =
        toml::from_str(text).map_err(|e| ThemeFileError::Invalid(e.message().to_owned()))?;
    if Palette::resolve(&theme, "blue").is_none() {
        return Err(ThemeFileError::Invalid(
            "a colour is not in the #RRGGBB form".to_owned(),
        ));
    }
    if !theme.id.starts_with(PREFIX) {
        theme.id = format!("{PREFIX}{}", slug(&theme.id));
    }
    Ok(theme)
}

pub fn to_toml(theme: &ThemeSpec) -> String {
    toml::to_string_pretty(theme).unwrap_or_default()
}

/// A file-name-safe form of `name`: Latin letters and digits, dashes
/// between words; other scripts are kept as their letters.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "theme".to_owned()
    } else {
        out
    }
}

/// A new id for a theme called `name` that no theme in `taken` has.
pub fn new_id(name: &str, taken: &[ThemeSpec]) -> String {
    let base = format!("{PREFIX}{}", slug(name));
    let used = |id: &str| taken.iter().chain(builtin_themes()).any(|t| t.id == id);
    if !used(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !used(id))
        .unwrap_or(base)
}

/// The themes in `dir`, sorted by id, and the files that could not be read.
pub fn load_dir(dir: &Path) -> (Vec<ThemeSpec>, Vec<(PathBuf, ThemeFileError)>) {
    let mut themes = Vec::new();
    let mut problems = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return (themes, problems);
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        match fs::read_to_string(&path)
            .map_err(ThemeFileError::Io)
            .and_then(|t| parse(&t))
        {
            Ok(theme) if !themes.iter().any(|t: &ThemeSpec| t.id == theme.id) => {
                themes.push(theme);
            }
            Ok(_) => {}
            Err(e) => problems.push((path, e)),
        }
    }
    themes.sort_by(|a, b| a.id.cmp(&b.id));
    (themes, problems)
}

/// Writes `theme` to `dir`, named by its id.
pub fn save(dir: &Path, theme: &ThemeSpec) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.toml", theme.id));
    let temporary = path.with_extension("toml.tmp");
    fs::write(&temporary, to_toml(theme))?;
    fs::rename(&temporary, &path)?;
    Ok(path)
}

pub fn delete(dir: &Path, id: &str) -> io::Result<()> {
    match fs::remove_file(dir.join(format!("{id}.toml"))) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("  My Theme! 2 "), "my-theme-2");
        assert_eq!(slug("Моя тема"), "моя-тема");
        assert_eq!(slug("!!!"), "theme");
    }

    #[test]
    fn save_load_round_trip_and_ids() {
        let dir = tempfile::tempdir().unwrap();
        let themes_dir = dir.path().join("темы");
        let mut theme = builtin_themes()[1].clone();
        theme.id = new_id("Night shift", &[]);
        theme.name_en = "Night shift".into();
        save(&themes_dir, &theme).unwrap();
        fs::write(themes_dir.join("broken.toml"), "id = 1").unwrap();
        let (loaded, problems) = load_dir(&themes_dir);
        assert_eq!(loaded, vec![theme.clone()]);
        assert_eq!(problems.len(), 1);
        assert_eq!(new_id("Night shift", &loaded), "user-night-shift-2");
        delete(&themes_dir, &theme.id).unwrap();
        assert!(load_dir(&themes_dir).0.is_empty());
    }

    #[test]
    fn imported_built_in_ids_become_user_ids() {
        let text = to_toml(&builtin_themes()[0]);
        let theme = parse(&text).unwrap();
        assert_eq!(theme.id, "user-light");
        let bad = text.replace("#", "");
        assert!(parse(&bad).is_err());
    }
}
