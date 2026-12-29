//! Blanks of the user (plan Д-4): a document with some of its variables
//! marked as parameters, kept as a `.shapeit` file in the user's folder of
//! blanks and put into another document as one step, `blank`.
//!
//! The step carries a copy of the blank's document, so a file that uses a
//! blank opens on any computer; changing the blank's file later does not
//! change documents it was put into.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shapeit_core::{Body, Boolean, CoreError, ErrorKind};

use crate::commands::{CommandError, Spec, arg, optional};
use crate::model::{Document, Operation};

/// What makes a document a blank: its name and its parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlankInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub params: Vec<BlankParam>,
}

/// A variable of the blank that can be set where it is put.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlankParam {
    pub variable: String,
    #[serde(default)]
    pub kind: ParamKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// How a parameter is shown and typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    /// In the units of the document.
    #[default]
    Length,
    /// Degrees.
    Angle,
    /// A plain number: a count, a ratio.
    Number,
}

impl BlankParam {
    /// Why `value` is not allowed, if it is not.
    pub fn refuse(&self, value: f64) -> Option<String> {
        if !value.is_finite() {
            return Some(format!("{} must be a number", self.variable));
        }
        if let Some(min) = self.min
            && value < min
        {
            return Some(format!("{} must be at least {min}", self.variable));
        }
        if let Some(max) = self.max
            && value > max
        {
            return Some(format!("{} must be at most {max}", self.variable));
        }
        None
    }
}

static FOLDER: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Sets the folder blanks are kept in; the window and `shapeit mcp` set it
/// at start. Without one there are no blanks to put in.
pub fn set_folder(folder: Option<PathBuf>) {
    if let Ok(mut f) = FOLDER.write() {
        *f = folder;
    }
}

/// The folder blanks are kept in, if there is one.
pub fn folder() -> Option<PathBuf> {
    FOLDER.read().ok().and_then(|f| f.clone())
}

/// The command that puts a blank in.
pub const BLANK: &str = "model.blank";

pub(crate) static SPECS: &[Spec] = &[Spec {
    name: BLANK,
    summary: "Puts in a blank the user saved: `name` as `commands` with group part lists it, `params` an object of its parameters (numbers in mm or degrees, or expressions of variables); one body.",
    args: &[
        arg("name", "text", ""),
        optional("params", "values", "", "{}"),
        optional("at", "point", "mm", "[0, 0, 0]"),
    ],
}];

/// A blank found in the folder.
#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub info: BlankInfo,
    pub document: Document,
}

/// The blanks in the folder, by name. Files that do not open, or are not
/// blanks, are left out.
pub fn list() -> Vec<Found> {
    let Some(folder) = folder() else {
        return Vec::new();
    };
    list_in(&folder)
}

/// The blanks in `folder`, by name.
pub fn list_in(folder: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<Found> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "shapeit"))
        .filter_map(|path| {
            let document = crate::file::load(&path).ok()?;
            let info = document.blank.clone()?;
            Some(Found {
                path,
                info,
                document,
            })
        })
        .collect();
    found.sort_by_key(|f| f.info.name.to_lowercase());
    found
}

/// The blank called `name`, case ignored.
pub fn find(name: &str) -> Option<Found> {
    let name = name.trim().to_lowercase();
    list()
        .into_iter()
        .find(|f| f.info.name.to_lowercase() == name)
}

/// A file name for blank `name`: letters, digits, spaces and dashes.
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = clean.trim();
    format!("{}.shapeit", if clean.is_empty() { "blank" } else { clean })
}

/// Why `info` cannot be saved from `document`, if it cannot.
pub fn refuse(document: &Document, info: &BlankInfo) -> Option<String> {
    if info.name.trim().is_empty() {
        return Some("a blank needs a name".into());
    }
    let (known, _) = crate::variables::values(document);
    for p in &info.params {
        let Some(value) = known.get(&p.variable) else {
            return Some(format!("there is no variable {}", p.variable));
        };
        if let (Some(min), Some(max)) = (p.min, p.max)
            && min > max
        {
            return Some(format!("{}: the least is above the most", p.variable));
        }
        if let Some(why) = p.refuse(*value) {
            return Some(why);
        }
    }
    None
}

/// The document a blank is saved as: `document` with `info`, without its
/// versions and autosave-only state.
pub fn blank_of(document: &Document, info: BlankInfo) -> Document {
    let mut blank = document.clone();
    blank.versions.clear();
    blank.rollback = None;
    blank.blank = Some(info);
    blank
}

/// Saves `document` as blank `info` in `folder`; gives the file.
pub fn save_in(folder: &Path, document: &Document, info: BlankInfo) -> Result<PathBuf, String> {
    if let Some(why) = refuse(document, &info) {
        return Err(why);
    }
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(file_name(&info.name));
    crate::file::save(&blank_of(document, info), &path).map_err(|e| e.to_string())?;
    // The copy the atomic save keeps would be listed as a second blank.
    let _ = std::fs::remove_file(crate::file::backup_path(&path));
    Ok(path)
}

/// The step that puts blank `found` in, with `params` set.
pub fn operation(
    found: &Found,
    params: &BTreeMap<String, f64>,
    at: [f64; 3],
) -> Result<Operation, CommandError> {
    let bad = |text: String| CommandError::new("bad_argument", text);
    for name in params.keys() {
        if !found.info.params.iter().any(|p| &p.variable == name) {
            let names: Vec<&str> = found
                .info
                .params
                .iter()
                .map(|p| p.variable.as_str())
                .collect();
            return Err(bad(format!(
                "{} has no parameter {name}; it has {}",
                found.info.name,
                names.join(", ")
            )));
        }
    }
    let (known, _) = crate::variables::values(&found.document);
    let mut set = BTreeMap::new();
    for p in &found.info.params {
        let value = params
            .get(&p.variable)
            .copied()
            .or_else(|| known.get(&p.variable).copied())
            .unwrap_or(0.0);
        if let Some(why) = p.refuse(value) {
            return Err(bad(why));
        }
        set.insert(p.variable.clone(), value);
    }
    shapeit_core::body::check_position(at).map_err(|e| bad(e.detail))?;
    let mut source = found.document.clone();
    source.blank = Some(found.info.clone());
    Ok(Operation::Blank {
        name: found.info.name.clone(),
        source: Box::new(source),
        params: set,
        at,
    })
}

/// The step `model.blank` with resolved `args` makes.
pub(crate) fn command(args: &Value) -> Result<Operation, CommandError> {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let found = find(name).ok_or_else(|| {
        let names: Vec<String> = list().into_iter().map(|f| f.info.name).collect();
        CommandError::new(
            "unknown_blank",
            if names.is_empty() {
                format!("there is no blank {name}: none are saved yet")
            } else {
                format!("there is no blank {name}; there are {}", names.join(", "))
            },
        )
    })?;
    let mut params = BTreeMap::new();
    if let Some(object) = args.get("params").and_then(Value::as_object) {
        for (k, v) in object {
            let n = v.as_f64().ok_or_else(|| {
                CommandError::new("bad_argument", format!("parameter {k} must be a number"))
            })?;
            params.insert(k.clone(), n);
        }
    }
    let at = match args.get("at") {
        None => [0.0; 3],
        Some(v) => serde_json::from_value::<[f64; 3]>(v.clone()).map_err(|_| {
            CommandError::new("bad_argument", "`at` must be a point [x, y, z]".to_owned())
        })?,
    };
    operation(&found, &params, at)
}

/// The body of blank `source` with `params` set, moved by `at`: every
/// shown body of the blank, joined.
pub fn build(
    source: &Document,
    params: &BTreeMap<String, f64>,
    at: [f64; 3],
) -> Result<Body, CoreError> {
    let mut document = source.clone();
    for (name, value) in params {
        document
            .set_variable(name, &value.to_string(), None)
            .map_err(|e| CoreError::new(ErrorKind::InvalidInput, e.to_string()))?;
    }
    joined(&document).map(|b| b.translated(at))
}

/// Every shown body of `document`, joined into one.
pub(crate) fn joined(document: &Document) -> Result<Body, CoreError> {
    let mut model = crate::Model::new();
    model.rebuild_all(document);
    if let Some((step, error)) = model.errors().into_iter().next() {
        return Err(CoreError::new(
            ErrorKind::InvalidInput,
            format!("step s{} failed: {}", step.0, error.detail),
        ));
    }
    let built = model.bodies();
    let mut bodies = built
        .iter()
        .filter(|(id, _)| !document.looks.get(id).is_some_and(|l| l.hidden))
        .map(|(_, b)| b.clone());
    let first = bodies
        .next()
        .ok_or_else(|| CoreError::new(ErrorKind::InvalidInput, "it makes no bodies".to_owned()))?;
    let mut joined = first;
    for body in bodies {
        joined = joined.boolean(Boolean::Union, &body)?;
    }
    Ok(joined)
}

/// The parameters of blank step `operation` and their values, in the
/// order the blank lists them.
pub fn params_of(operation: &Operation) -> Vec<(BlankParam, f64)> {
    match operation {
        Operation::Blank { source, params, .. } => source
            .blank
            .as_ref()
            .map(|info| {
                info.params
                    .iter()
                    .map(|p| (p.clone(), params.get(&p.variable).copied().unwrap_or(0.0)))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The step blank step `operation` becomes with `params`.
pub fn with_params(
    operation: &Operation,
    params: BTreeMap<String, f64>,
) -> Result<Operation, String> {
    let Operation::Blank {
        name, source, at, ..
    } = operation
    else {
        return Err("not a blank".into());
    };
    for (p, _) in params_of(operation) {
        if let Some(why) = params.get(&p.variable).and_then(|v| p.refuse(*v)) {
            return Err(why);
        }
    }
    Ok(Operation::Blank {
        name: name.clone(),
        source: source.clone(),
        params,
        at: *at,
    })
}

/// Reads the document inside a blank step. Inside the tagged list of
/// operations serde keeps maps keyed by step ids as text, which a document
/// read straight from them refuses; going through a JSON value reads them
/// as numbers again.
pub(crate) fn embedded<'de, D>(deserializer: D) -> Result<Box<Document>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    serde_json::from_value(value)
        .map(Box::new)
        .map_err(serde::de::Error::custom)
}

/// Blank step `operation` with the parameters of `args` worked out again
/// from the variables of `document`.
pub(crate) fn refreshed(
    document: &Document,
    operation: &Operation,
    args: &Value,
) -> Result<Operation, CommandError> {
    let spec = &SPECS[0];
    let (resolved, _) = crate::variables::resolve(document, spec, args)?;
    let mut params: BTreeMap<String, f64> = params_of(operation)
        .into_iter()
        .map(|(p, v)| (p.variable, v))
        .collect();
    if let Some(object) = resolved.get("params").and_then(Value::as_object) {
        for (k, v) in object {
            let n = v.as_f64().ok_or_else(|| {
                CommandError::new("bad_argument", format!("parameter {k} must be a number"))
            })?;
            params.insert(k.clone(), n);
        }
    }
    with_params(operation, params).map_err(|e| CommandError::new("bad_argument", e))
}
