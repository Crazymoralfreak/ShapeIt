//! Repository checks of ShapeIt, run by CI and by hand:
//!
//! ```text
//! cargo xtask i18n-check    every text key exists in Russian and English,
//!                           every key is used, no text literals in the UI
//! cargo xtask theme-check   no colour literals outside shapeit-ui-kit
//! cargo xtask asset-check   assets/ matches assets/catalog.json: sizes,
//!                           SHA-256, allowed licences, no unlisted folders
//! cargo xtask asset-catalog recomputes sizes and SHA-256 in catalog.json
//! cargo xtask icons        renders crates/shapeit/icons/icon.svg to the PNG
//!                           sizes and the .ico the packages need
//! cargo xtask portable <target-triple>
//!                           dist/ShapeIt-<version>-<target>-portable.zip from
//!                           target/<triple>/release: the program, assets/,
//!                           LICENSE, NOTICE and the `portable` marker that
//!                           keeps settings next to the program
//! cargo xtask manifest <dir> writes <dir>/latest.json for the update
//!                           files ShapeIt-<version>-<platform>… in <dir> and
//!                           their .sig files; notes from <dir>/notes.md
//! cargo xtask keygen <secret-key-file>
//!                           new update signing key pair: the public key
//!                           goes to crates/shapeit-update/updater.pub, the
//!                           secret key to the given file outside the
//!                           repository (never commit it)
//! cargo xtask sign <file>   signs a release file with the secret key in the
//!                           SHAPEIT_UPDATER_KEY environment variable; writes
//!                           <file>.sig in the form latest.json uses
//! ```

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use regex::Regex;

/// Takes the README pictures again from the window itself (plan §3.5).
fn media(root: &Path) -> Vec<String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = std::process::Command::new(cargo)
        .current_dir(root)
        .args(["test", "--release", "-p", "shapeit-app", "make_media"])
        .args(["--", "--ignored"])
        .status();
    match status {
        Ok(s) if s.success() => Vec::new(),
        Ok(s) => vec![format!("the pictures were not taken: {s}")],
        Err(e) => vec![e.to_string()],
    }
}

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let task = std::env::args().nth(1).unwrap_or_default();
    let arg = std::env::args().nth(2).unwrap_or_default();
    let problems = match task.as_str() {
        "i18n-check" => i18n_check(&root),
        "theme-check" => theme_check(&root),
        "asset-check" => shapeit_assets::check(&root.join("assets")),
        "asset-catalog" => match shapeit_assets::refresh(&root.join("assets")) {
            Ok(c) => {
                println!("{} package(s)", c.packages.len());
                Vec::new()
            }
            Err(e) => vec![e.to_string()],
        },
        "icons" => icons(&root),
        "media" => media(&root),
        "portable" => portable(&root, &arg),
        "manifest" => manifest(&root, Path::new(&arg)),
        "keygen" => keygen(&root, Path::new(&arg)),
        "sign" => sign(Path::new(&arg)),
        "measure-size" => {
            let file = std::env::args().nth(3).unwrap_or_default();
            let out = std::env::args().nth(4).unwrap_or_default();
            measure_size(&arg, Path::new(&file), Path::new(&out))
        }
        "budget" => budget(&root, Path::new(&arg)),
        _ => {
            eprintln!(
                "usage: cargo xtask <i18n-check | theme-check | asset-check | asset-catalog | icons | portable <triple> | manifest <dir> | keygen <file> | sign <file> | measure-size <id> <file> <out.json> | budget <dir>>"
            );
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

/// The text before the test module: test modules sit at the end of a file
/// in this repository. A single item kept for tests further up does not cut
/// the file there.
fn strip_tests(text: &str) -> String {
    let module =
        Regex::new(r"#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\(crate\))? )?mod \w+\s*\{")
            .unwrap_or_else(|_| unreachable!());
    match module.find(text) {
        Some(m) => text[..m.start()].to_owned(),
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

    // Keys used by code: arguments of tr()/tr_args()/tr_count(), `label_key: "..."`,
    // and the string results of functions named `*_key`.
    let call = Regex::new(r#"\btr(?:_args|_count)?\(\s*"([a-z][a-z0-9-]*)""#)
        .unwrap_or_else(|_| unreachable!());
    let field = Regex::new(r#"(?:label|name|short)_key:\s*"([a-z][a-z0-9-]*)""#)
        .unwrap_or_else(|_| unreachable!());
    let key_fn = Regex::new(r"(?s)fn \w+_keys?\(.*?\n    \}").unwrap_or_else(|_| unreachable!());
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
        // The parts library names its parameters and results by key in
        // constructor calls: `length("d", "part-diameter", ...)`.
        if krate == "shapeit-library" {
            for c in literal.captures_iter(&text) {
                if c[1].starts_with("part-") || c[1].starts_with("calc-") {
                    used.insert(c[1].to_owned());
                }
            }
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
        // "Nothing" is not a colour of any theme.
        for m in colour
            .find_iter(&text)
            .filter(|m| m.as_str() != "Color32::TRANSPARENT")
        {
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

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn keygen(root: &Path, secret_file: &Path) -> Vec<String> {
    use base64::Engine as _;
    if secret_file.as_os_str().is_empty() {
        return vec!["give the file for the secret key".into()];
    }
    if secret_file.starts_with(root) || secret_file.exists() {
        return vec![format!(
            "{} is inside the repository or exists already; choose a new file outside it",
            secret_file.display()
        )];
    }
    let pair =
        match minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519) {
            Ok(pair) => pair,
            Err(e) => return vec![format!("key generation failed: {e}")],
        };
    let public = match pair.pk.to_box() {
        Ok(b) => B64.encode(b.into_string()),
        Err(e) => return vec![format!("public key: {e}")],
    };
    let secret = match pair.sk.to_box(None) {
        Ok(b) => B64.encode(b.into_string()),
        Err(e) => return vec![format!("secret key: {e}")],
    };
    if let Some(dir) = secret_file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Err(e) = fs::write(secret_file, secret) {
        return vec![format!("{}: {e}", secret_file.display())];
    }
    let pub_path = root.join("crates/shapeit-update/updater.pub");
    if let Err(e) = fs::write(&pub_path, format!("{public}\n")) {
        return vec![format!("{}: {e}", pub_path.display())];
    }
    println!("public key: {}", rel(root, &pub_path));
    println!("secret key: {}", secret_file.display());
    Vec::new()
}

fn sign(file: &Path) -> Vec<String> {
    use base64::Engine as _;
    let Ok(encoded) = std::env::var("SHAPEIT_UPDATER_KEY") else {
        return vec!["SHAPEIT_UPDATER_KEY is not set".into()];
    };
    let text = match B64
        .decode(encoded.trim())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
    {
        Some(t) => t,
        None => return vec!["SHAPEIT_UPDATER_KEY is not base64 of a minisign key".into()],
    };
    let key = match minisign::SecretKeyBox::from_string(&text)
        .and_then(|b| b.into_unencrypted_secret_key())
    {
        Ok(k) => k,
        Err(e) => return vec![format!("secret key: {e}")],
    };
    let data = match fs::File::open(file) {
        Ok(f) => f,
        Err(e) => return vec![format!("{}: {e}", file.display())],
    };
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let trusted = format!("file:{name}");
    let signature = match minisign::sign(None, &key, data, Some(&trusted), None) {
        Ok(s) => B64.encode(s.into_string()),
        Err(e) => return vec![format!("signing failed: {e}")],
    };
    let mut sig_path = file.as_os_str().to_owned();
    sig_path.push(".sig");
    match fs::write(&sig_path, signature) {
        Ok(()) => Vec::new(),
        Err(e) => vec![format!("{}: {e}", Path::new(&sig_path).display())],
    }
}

fn render_icon(tree: &resvg::usvg::Tree, size: u32) -> Option<resvg::tiny_skia::Pixmap> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(pixmap)
}

fn icons(root: &Path) -> Vec<String> {
    let dir = root.join("crates/shapeit/icons");
    let svg = match fs::read(dir.join("icon.svg")) {
        Ok(s) => s,
        Err(e) => return vec![format!("icon.svg: {e}")],
    };
    let tree = match resvg::usvg::Tree::from_data(
        &svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    ) {
        Ok(t) => t,
        Err(e) => return vec![format!("icon.svg: {e}")],
    };
    let mut problems = Vec::new();
    for (name, size) in [
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("512x512.png", 512),
    ] {
        match render_icon(&tree, size).map(|p| p.save_png(dir.join(name))) {
            Some(Ok(())) => {}
            _ => problems.push(format!("{name}: could not render")),
        }
    }
    let mut ico = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16, 24, 32, 48, 64, 128, 256] {
        let Some(pixmap) = render_icon(&tree, size) else {
            problems.push(format!("ico {size}: could not render"));
            continue;
        };
        // tiny-skia keeps premultiplied alpha; ICO wants straight alpha.
        let rgba: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        let image = ico::IconImage::from_rgba_data(size, size, rgba);
        match ico::IconDirEntry::encode(&image) {
            Ok(entry) => ico.add_entry(entry),
            Err(e) => problems.push(format!("ico {size}: {e}")),
        }
    }
    match fs::File::create(dir.join("icon.ico")) {
        Ok(f) => {
            if let Err(e) = ico.write(f) {
                problems.push(format!("icon.ico: {e}"));
            }
        }
        Err(e) => problems.push(format!("icon.ico: {e}")),
    }
    problems
}

fn version(root: &Path) -> String {
    let text = fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    Regex::new(r#"(?m)^version = "([^"]+)""#)
        .ok()
        .and_then(|re| re.captures(&text).map(|c| c[1].to_owned()))
        .unwrap_or_else(|| "0.0.0".to_owned())
}

fn portable(root: &Path, triple: &str) -> Vec<String> {
    use std::io::Write as _;
    if triple.is_empty() {
        return vec!["give the target triple, e.g. x86_64-pc-windows-msvc".into()];
    }
    let exe_name = if triple.contains("windows") {
        "shapeit.exe"
    } else {
        "shapeit"
    };
    let exe = root
        .join("target")
        .join(triple)
        .join("release")
        .join(exe_name);
    if !exe.is_file() {
        return vec![format!(
            "{} is missing; build it with --release --target {triple}",
            exe.display()
        )];
    }
    let dist = root.join("dist");
    if let Err(e) = fs::create_dir_all(&dist) {
        return vec![format!("dist: {e}")];
    }
    let zip_path = dist.join(format!("ShapeIt-{}-{triple}-portable.zip", version(root)));
    let file = match fs::File::create(&zip_path) {
        Ok(f) => f,
        Err(e) => return vec![format!("{}: {e}", zip_path.display())],
    };
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let executable = options.unix_permissions(0o755);
    let mut entries: Vec<(String, PathBuf, bool)> = vec![
        (format!("ShapeIt/{exe_name}"), exe, true),
        ("ShapeIt/LICENSE".into(), root.join("LICENSE"), false),
        ("ShapeIt/NOTICE".into(), root.join("NOTICE"), false),
    ];
    let assets = root.join("assets");
    match shapeit_assets::files(&assets) {
        Ok(files) => entries.extend(
            files
                .into_iter()
                .map(|rel| (format!("ShapeIt/assets/{rel}"), assets.join(&rel), false)),
        ),
        Err(e) => return vec![format!("assets: {e}")],
    }
    let mut problems = Vec::new();
    for (name, path, exec) in entries {
        let data = match fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                problems.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let result = zip
            .start_file(name, if exec { executable } else { options })
            .map_err(|e| e.to_string())
            .and_then(|()| zip.write_all(&data).map_err(|e| e.to_string()));
        if let Err(e) = result {
            problems.push(e);
        }
    }
    // The marker that makes the copy keep its settings in ./data.
    let marker = zip
        .start_file("ShapeIt/portable", options)
        .map_err(|e| e.to_string())
        .and_then(|()| {
            zip.write_all(b"Settings of this copy are kept in the data folder next to it.\n")
                .map_err(|e| e.to_string())
        });
    if let Err(e) = marker {
        problems.push(e);
    }
    if let Err(e) = zip.finish() {
        problems.push(e.to_string());
    }
    if problems.is_empty() {
        println!("{}", rel(root, &zip_path));
    }
    problems
}

/// Update files per platform key of `latest.json`, by file name ending.
const UPDATE_FILES: [(&str, &str); 6] = [
    ("windows-x86_64", "-setup.exe"),
    ("windows-aarch64", "-setup.exe"),
    ("darwin-x86_64", ".app.tar.gz"),
    ("darwin-aarch64", ".app.tar.gz"),
    ("linux-x86_64", ".AppImage"),
    ("linux-aarch64", ".AppImage"),
];

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn manifest(root: &Path, dir: &Path) -> Vec<String> {
    let version = version(root);
    let base = format!("https://github.com/Crazymoralfreak/ShapeIt/releases/download/v{version}");
    let notes = fs::read_to_string(dir.join("notes.md")).unwrap_or_default();
    let mut platforms = Vec::new();
    let mut problems = Vec::new();
    for (platform, ending) in UPDATE_FILES {
        let name = format!("ShapeIt-{version}-{platform}{ending}");
        if !dir.join(&name).is_file() {
            continue;
        }
        match fs::read_to_string(dir.join(format!("{name}.sig"))) {
            Ok(sig) => platforms.push(format!(
                "    {}: {{\n      \"signature\": {},\n      \"url\": {}\n    }}",
                json_string(platform),
                json_string(sig.trim()),
                json_string(&format!("{base}/{name}"))
            )),
            Err(e) => problems.push(format!("{name}.sig: {e}")),
        }
    }
    if platforms.is_empty() {
        problems.push(format!("no update files in {}", dir.display()));
    }
    let date = std::process::Command::new("git")
        .args(["log", "-1", "--format=%cI"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let text = format!(
        "{{\n  \"version\": {},\n  \"notes\": {},\n  \"pub_date\": {},\n  \"platforms\": {{\n{}\n  }}\n}}\n",
        json_string(&version),
        json_string(notes.trim()),
        json_string(&date),
        platforms.join(",\n")
    );
    if problems.is_empty()
        && let Err(e) = fs::write(dir.join("latest.json"), text)
    {
        problems.push(format!("latest.json: {e}"));
    }
    problems
}

/// Writes `{"<id>": <size of file in MB>}` for `budget`.
fn measure_size(id: &str, file: &Path, out: &Path) -> Vec<String> {
    let size = match fs::metadata(file) {
        Ok(m) => m.len() as f64 / (1024.0 * 1024.0),
        Err(e) => return vec![format!("{}: {e}", file.display())],
    };
    let json = serde_json::json!({ id: (size * 10.0).round() / 10.0 });
    match fs::write(out, format!("{json}\n")) {
        Ok(()) => {
            println!("{id} = {size:.1} MB");
            Vec::new()
        }
        Err(e) => vec![format!("{}: {e}", out.display())],
    }
}

/// Measurements of one run: every `*.json` in a folder, merged.
fn read_measurements(dir: &Path) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut all = serde_json::Map::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json") {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(serde_json::Value::Object(map)) => all.extend(map),
                _ => return Err(format!("{}: not a JSON object", path.display())),
            }
        }
    }
    Ok(all)
}

/// Checks the measurements in `dir` against `BUDGET.toml`: an enforced
/// budget fails when it is exceeded, when it was not measured, and when it
/// grew by more than `regression_pct` against `dir/baseline` (master).
fn budget(root: &Path, dir: &Path) -> Vec<String> {
    let text = match fs::read_to_string(root.join("BUDGET.toml")) {
        Ok(t) => t,
        Err(e) => return vec![format!("BUDGET.toml: {e}")],
    };
    let table: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => return vec![format!("BUDGET.toml: {e}")],
    };
    let measured = match read_measurements(dir) {
        Ok(m) => m,
        Err(e) => return vec![e],
    };
    let baseline_dir = dir.join("baseline");
    let baseline = if baseline_dir.is_dir() {
        read_measurements(&baseline_dir).unwrap_or_default()
    } else {
        serde_json::Map::new()
    };
    let pct = table
        .get("regression_pct")
        .and_then(toml::Value::as_float)
        .or_else(|| {
            table
                .get("regression_pct")
                .and_then(toml::Value::as_integer)
                .map(|i| i as f64)
        })
        .unwrap_or(10.0);
    let mut problems = Vec::new();
    let Some(budgets) = table.get("budget").and_then(toml::Value::as_table) else {
        return vec!["BUDGET.toml: no [budget.*] tables".into()];
    };
    for (id, b) in budgets {
        let enforced = b
            .get("enforced")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true);
        // Unit and the slack below which a change is noise.
        let (limit, unit, slack) = if let Some(v) = number(b.get("limit_ms")) {
            (v, "ms", 50.0)
        } else if let Some(v) = number(b.get("limit_mb")) {
            (v, "MB", 2.0)
        } else if let Some(v) = number(b.get("limit")) {
            (v, "", 0.0)
        } else {
            problems.push(format!("{id}: no limit"));
            continue;
        };
        let Some(value) = measured.get(id).and_then(serde_json::Value::as_f64) else {
            if enforced {
                problems.push(format!("{id}: enforced but not measured"));
            } else {
                println!("{id}: not measured (not enforced)");
            }
            continue;
        };
        let mut line = format!("{id}: {value} {unit} (limit {limit} {unit})");
        let mut failed = value > limit;
        if let Some(before) = baseline.get(id).and_then(serde_json::Value::as_f64) {
            line.push_str(&format!(", master {before} {unit}"));
            if value > before * (1.0 + pct / 100.0) && value - before > slack {
                line.push_str(&format!(", grew more than {pct}%"));
                failed = true;
            }
        }
        if failed && enforced {
            problems.push(line);
        } else {
            println!("{line}{}", if enforced { "" } else { " (not enforced)" });
        }
    }
    problems
}

fn number(v: Option<&toml::Value>) -> Option<f64> {
    v.and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
}
