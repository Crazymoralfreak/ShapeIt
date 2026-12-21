//! Repository checks of ShapeIt, run by CI and by hand:
//!
//! ```text
//! cargo xtask i18n-check    every text key exists in Russian and English,
//!                           every key is used, no text literals in the UI
//! cargo xtask theme-check   no colour literals outside shapeit-ui-kit
//! ```

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use regex::Regex;

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let task = std::env::args().nth(1).unwrap_or_default();
    let problems = match task.as_str() {
        "i18n-check" => i18n_check(&root),
        "theme-check" => theme_check(&root),
        _ => {
            eprintln!("usage: cargo xtask <i18n-check | theme-check>");
            return ExitCode::from(2);
        }
    };
    if problems.is_empty() {
        println!("{task}: ok");
        ExitCode::SUCCESS
    } else {
        for p in &problems {
            eprintln!("{p}");
        }
        eprintln!("{task}: {} problem(s)", problems.len());
        ExitCode::FAILURE
    }
}

/// Rust files under `crates/`, with their crate name, test modules left out.
fn sources(root: &Path) -> Vec<(String, PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(crates) = fs::read_dir(root.join("crates")) else {
        return out;
    };
    for entry in crates.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut stack = vec![entry.path().join("src")];
        while let Some(dir) = stack.pop() {
            let Ok(items) = fs::read_dir(&dir) else {
                continue;
            };
            for item in items.flatten() {
                let path = item.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && path.file_name().is_some_and(|f| f != "tests.rs")
                    && let Ok(text) = fs::read_to_string(&path)
                {
                    out.push((name.clone(), path, strip_tests(&text)));
                }
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// The text before the first `#[cfg(test)]`: test modules sit at the end
/// of a file in this repository.
fn strip_tests(text: &str) -> String {
    match text.find("#[cfg(test)]") {
        Some(i) => text[..i].to_owned(),
        None => text.to_owned(),
    }
}

fn ftl_keys(path: &Path) -> BTreeSet<String> {
    let id = Regex::new(r"(?m)^([a-z][a-z0-9-]*)\s*=").unwrap_or_else(|_| unreachable!());
    fs::read_to_string(path)
        .map(|t| id.captures_iter(&t).map(|c| c[1].to_owned()).collect())
        .unwrap_or_default()
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
        .replace('\\', "/")
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count() + 1
}

fn i18n_check(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let locales = root.join("crates/shapeit-i18n/locales");
    let en = ftl_keys(&locales.join("en.ftl"));
    let ru = ftl_keys(&locales.join("ru.ftl"));
    for k in en.difference(&ru) {
        problems.push(format!("ru.ftl: missing key {k}"));
    }
    for k in ru.difference(&en) {
        problems.push(format!("en.ftl: missing key {k}"));
    }

    // Keys used by code: arguments of tr()/tr_args(), `label_key: "..."`,
    // and the string results of functions named `*_key`.
    let call =
        Regex::new(r#"\btr(?:_args)?\(\s*"([a-z][a-z0-9-]*)""#).unwrap_or_else(|_| unreachable!());
    let field =
        Regex::new(r#"label_key:\s*"([a-z][a-z0-9-]*)""#).unwrap_or_else(|_| unreachable!());
    let key_fn = Regex::new(r"(?s)fn \w+_key\(.*?\n    \}").unwrap_or_else(|_| unreachable!());
    let literal = Regex::new(r#""([a-z][a-z0-9]*-[a-z0-9-]+)""#).unwrap_or_else(|_| unreachable!());
    // Text literals handed to widgets in interface crates.
    let widget = Regex::new(
        r#"\.(label|heading|button|weak|small|strong|colored_label|menu_button|hyperlink_to|on_hover_text|on_disabled_hover_text|shortcut_text)\((?:[^()"]*,\s*)?"([^"]*\p{L}[^"]*)""#,
    )
    .unwrap_or_else(|_| unreachable!());
    let constructor = Regex::new(r#"(Button|Window|Label|RichText)::new\(\s*"([^"]*\p{L}[^"]*)""#)
        .unwrap_or_else(|_| unreachable!());

    let mut used = BTreeSet::new();
    for (krate, path, text) in sources(root) {
        for c in call.captures_iter(&text).chain(field.captures_iter(&text)) {
            used.insert(c[1].to_owned());
        }
        for f in key_fn.find_iter(&text) {
            for c in literal.captures_iter(f.as_str()) {
                used.insert(c[1].to_owned());
            }
        }
        if krate == "shapeit-app" || krate == "shapeit-ui-kit" {
            for re in [&widget, &constructor] {
                for c in re.captures_iter(&text) {
                    let at = c.get(0).map_or(0, |m| m.start());
                    problems.push(format!(
                        "{}:{}: text literal \"{}\" in the interface; put it in the .ftl files",
                        rel(root, &path),
                        line_of(&text, at),
                        &c[2]
                    ));
                }
            }
        }
    }
    for k in used.difference(&en) {
        problems.push(format!("code uses key {k}, which is not in the .ftl files"));
    }
    for k in en.difference(&used) {
        problems.push(format!("key {k} is in the .ftl files but no code uses it"));
    }
    problems
}

fn theme_check(root: &Path) -> Vec<String> {
    let colour =
        Regex::new(r"\b(Color32::(from_\w+|[A-Z][A-Z_]+)|Rgba::from_\w+|ecolor::|Hsva::new)")
            .unwrap_or_else(|_| unreachable!());
    let mut problems = Vec::new();
    for (krate, path, text) in sources(root) {
        if krate == "shapeit-ui-kit" {
            continue;
        }
        for m in colour.find_iter(&text) {
            problems.push(format!(
                "{}:{}: colour literal {}; take colours from the theme palette",
                rel(root, &path),
                line_of(&text, m.start()),
                m.as_str()
            ));
        }
    }
    problems
}
