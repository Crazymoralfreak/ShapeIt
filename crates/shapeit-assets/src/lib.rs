//! The content ShapeIt ships with — examples, lessons, materials, HDRI,
//! drawing fonts, OCR models — kept as files in `assets/` next to the
//! executable, never inside it (ADR-001, plan §4.2).
//!
//! `assets/catalog.json` lists every package: its folder, size, licence,
//! source and SHA-256. A package is checked the first time the program
//! reads it; a damaged package gives an error whose next step is to
//! reinstall or repair the program. Nothing is downloaded.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Name of the catalogue inside the assets folder.
pub const CATALOG: &str = "catalog.json";

/// Licences an asset may have (plan §4.2): public domain, attribution, and
/// permissive code licences.
pub const ALLOWED_LICENSES: &[&str] = &[
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-3.0",
    "OFL-1.1",
    "Apache-2.0",
    "MIT",
    "BSD-3-Clause",
];

/// `catalog.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub packages: Vec<Package>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    /// Folder of the package inside `assets/`, and its id.
    pub name: String,
    /// Total size of its files, in bytes.
    pub size: u64,
    /// SPDX id of the licence.
    pub license: String,
    /// Where it comes from: an address or "ShapeIt".
    pub source: String,
    /// Authors to credit, if the licence asks for it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub attribution: String,
    /// SHA-256 of the package, see [`digest`].
    pub sha256: String,
}

#[derive(Debug)]
pub enum AssetError {
    /// The assets folder or the catalogue is missing.
    Missing(PathBuf),
    /// The catalogue cannot be read.
    BadCatalog(String),
    /// The package is not in the catalogue.
    Unknown(String),
    /// The files differ from the catalogue.
    Damaged(String),
    Io(io::Error),
}

impl std::fmt::Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssetError::Missing(p) => write!(f, "{} is missing", p.display()),
            AssetError::BadCatalog(e) => write!(f, "the asset catalogue is invalid: {e}"),
            AssetError::Unknown(n) => write!(f, "no asset package named {n:?}"),
            AssetError::Damaged(n) => write!(f, "the asset package {n:?} is damaged"),
            AssetError::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for AssetError {}

impl From<io::Error> for AssetError {
    fn from(e: io::Error) -> Self {
        AssetError::Io(e)
    }
}

impl AssetError {
    /// Fluent keys of the message and of the next step.
    pub fn message_keys(&self) -> (&'static str, &'static str) {
        ("assets-damaged", "assets-damaged-next")
    }
}

/// The files of a package, relative paths with `/`, sorted.
pub fn files(dir: &Path) -> io::Result<Vec<String>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(root, &path, out)?;
            } else if let Ok(rel) = path.strip_prefix(root) {
                let rel: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(rel.join("/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// SHA-256 over each file's relative path and contents, in path order, and
/// the total size. Line endings are not changed: `.gitattributes` keeps
/// asset files binary.
pub fn digest(dir: &Path) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut size = 0;
    let mut buffer = vec![0u8; 64 * 1024];
    for rel in files(dir)? {
        hasher.update(rel.as_bytes());
        hasher.update([0]);
        let mut file = fs::File::open(dir.join(&rel))?;
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            hasher.update(&buffer[..n]);
        }
        hasher.update([0]);
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((hex, size))
}

pub fn read_catalog(root: &Path) -> Result<Catalog, AssetError> {
    let path = root.join(CATALOG);
    let text = fs::read_to_string(&path).map_err(|_| AssetError::Missing(path))?;
    serde_json::from_str(&text).map_err(|e| AssetError::BadCatalog(e.to_string()))
}

pub fn write_catalog(root: &Path, catalog: &Catalog) -> io::Result<()> {
    let text = serde_json::to_string_pretty(catalog).map_err(io::Error::other)?;
    fs::write(root.join(CATALOG), text + "\n")
}

/// Where the assets folder of this copy is, as the packages lay it out:
/// next to the executable (NSIS, portable), in `Contents/Resources` of a
/// macOS bundle, in `usr/lib/shapeit` of a `.deb` or AppImage; in a source
/// tree, the `assets` folder of the workspace.
pub fn locate(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let mut candidates = vec![
        dir.join("assets"),
        dir.join("../Resources/assets"),
        dir.join("../lib/shapeit/assets"),
    ];
    // target/debug/shapeit → workspace/assets
    candidates.extend(dir.ancestors().skip(1).take(3).map(|a| a.join("assets")));
    candidates.into_iter().find(|c| c.join(CATALOG).is_file())
}

/// The assets of this copy; each package is checked once, on first use.
pub struct Assets {
    root: PathBuf,
    catalog: Catalog,
    checked: Mutex<HashMap<String, bool>>,
}

impl Assets {
    pub fn open(root: &Path) -> Result<Self, AssetError> {
        Ok(Self {
            catalog: read_catalog(root)?,
            root: root.to_path_buf(),
            checked: Mutex::new(HashMap::new()),
        })
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The folder of package `name`, after checking its files.
    pub fn package(&self, name: &str) -> Result<PathBuf, AssetError> {
        let package = self
            .catalog
            .packages
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| AssetError::Unknown(name.to_owned()))?;
        let dir = self.root.join(&package.name);
        let known = self.checked.lock().ok().and_then(|c| c.get(name).copied());
        let good = match known {
            Some(good) => good,
            None => {
                let good = digest(&dir)
                    .is_ok_and(|(sha, size)| sha == package.sha256 && size == package.size);
                if let Ok(mut c) = self.checked.lock() {
                    c.insert(name.to_owned(), good);
                }
                good
            }
        };
        if good {
            Ok(dir)
        } else {
            Err(AssetError::Damaged(name.to_owned()))
        }
    }

    /// Reads a file of a package.
    pub fn read(&self, package: &str, file: &str) -> Result<Vec<u8>, AssetError> {
        Ok(fs::read(self.package(package)?.join(file))?)
    }
}

/// Differences between the folders under `root` and the catalogue, for
/// `cargo xtask asset-check`.
pub fn check(root: &Path) -> Vec<String> {
    let catalog = match read_catalog(root) {
        Ok(c) => c,
        Err(e) => return vec![e.to_string()],
    };
    let mut problems = Vec::new();
    let mut listed = std::collections::HashSet::new();
    for p in &catalog.packages {
        listed.insert(p.name.clone());
        if !ALLOWED_LICENSES.contains(&p.license.as_str()) {
            problems.push(format!("{}: licence {} is not allowed", p.name, p.license));
        }
        if p.license.starts_with("CC-BY") && p.attribution.is_empty() {
            problems.push(format!("{}: {} needs an attribution", p.name, p.license));
        }
        match digest(&root.join(&p.name)) {
            Ok((sha, size)) if sha == p.sha256 && size == p.size => {}
            Ok(_) => problems.push(format!(
                "{}: files differ from catalog.json; run cargo xtask asset-catalog",
                p.name
            )),
            Err(e) => problems.push(format!("{}: {e}", p.name)),
        }
    }
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() && !listed.contains(&name) {
                problems.push(format!("{name}: folder is not in catalog.json"));
            }
        }
    }
    problems
}

/// Recomputes size and SHA-256 of every package in the catalogue.
pub fn refresh(root: &Path) -> Result<Catalog, AssetError> {
    let mut catalog = read_catalog(root)?;
    for p in &mut catalog.packages {
        let (sha, size) = digest(&root.join(&p.name))?;
        p.sha256 = sha;
        p.size = size;
    }
    write_catalog(root, &catalog)?;
    Ok(catalog)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn package(root: &Path) {
        fs::create_dir_all(root.join("examples/детали")).unwrap();
        fs::write(root.join("examples/a.txt"), "one").unwrap();
        fs::write(root.join("examples/детали/b.txt"), "two").unwrap();
        write_catalog(
            root,
            &Catalog {
                packages: vec![Package {
                    name: "examples".into(),
                    size: 0,
                    license: "CC0-1.0".into(),
                    source: "ShapeIt".into(),
                    attribution: String::new(),
                    sha256: String::new(),
                }],
            },
        )
        .unwrap();
        refresh(root).unwrap();
    }

    #[test]
    fn a_fresh_catalogue_checks_clean() {
        let dir = tempfile::tempdir().unwrap();
        package(dir.path());
        assert_eq!(check(dir.path()), Vec::<String>::new());
        let assets = Assets::open(dir.path()).unwrap();
        assert_eq!(assets.read("examples", "детали/b.txt").unwrap(), b"two");
        assert_eq!(assets.catalog().packages[0].size, 6);
    }

    #[test]
    fn damage_and_strays_are_found() {
        let dir = tempfile::tempdir().unwrap();
        package(dir.path());
        fs::write(dir.path().join("examples/a.txt"), "1").unwrap();
        fs::create_dir(dir.path().join("stray")).unwrap();
        let problems = check(dir.path());
        assert_eq!(problems.len(), 2, "{problems:?}");
        let assets = Assets::open(dir.path()).unwrap();
        assert!(matches!(
            assets.package("examples"),
            Err(AssetError::Damaged(_))
        ));
        assert!(matches!(
            assets.package("nope"),
            Err(AssetError::Unknown(_))
        ));
    }

    #[test]
    fn digest_does_not_depend_on_where_the_folder_is() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        package(a.path());
        package(b.path());
        assert_eq!(
            digest(&a.path().join("examples")).unwrap(),
            digest(&b.path().join("examples")).unwrap()
        );
    }

    #[test]
    fn located_next_to_the_executable() {
        let dir = tempfile::tempdir().unwrap();
        package(&dir.path().join("assets"));
        let exe = dir.path().join("shapeit.exe");
        assert_eq!(locate(&exe), Some(dir.path().join("assets")));
    }
}
