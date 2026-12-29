//! Autosave and recovery after a crash (plan phase 5). While a document has
//! unsaved changes, a copy is written to the autosave folder a short while
//! after the last change. Each running ShapeIt holds an OS lock on its own
//! copy; a copy nobody holds at start-up is what a crashed run left, and is
//! offered for recovery. A clean exit removes the copy.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::file::{self, FileError, Lock};
use crate::model::Document;

/// What is known of an autosaved document besides itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// The file it came from, if it had been saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<PathBuf>,
    /// The name shown: the file's or "Untitled".
    pub title: String,
    /// When it was written, in seconds since 1970.
    pub saved: u64,
    /// Put off by the user: kept, but not offered again by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub postponed: bool,
}

/// The autosave copy of this run.
#[derive(Debug)]
pub struct Autosave {
    path: PathBuf,
    lock: Option<Lock>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn meta_path(document: &Path) -> PathBuf {
    document.with_extension("json")
}

impl Autosave {
    /// Takes a new, locked place in `dir` for this run's copy.
    pub fn start(dir: &Path) -> Result<Self, FileError> {
        fs::create_dir_all(dir)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = dir.join(format!("{}-{stamp}.shapeit", std::process::id()));
        let lock = Lock::take(&path)?;
        Ok(Self {
            path,
            lock: Some(lock),
        })
    }

    /// Writes `document`: to a temporary file first, so a crash while
    /// writing leaves the last good copy.
    pub fn write(
        &self,
        document: &Document,
        original: Option<&Path>,
        title: &str,
    ) -> Result<(), FileError> {
        let bytes = file::to_bytes(document)?;
        let temporary = self.path.with_extension("part");
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, &self.path)?;
        let meta = Meta {
            original: original.map(Path::to_owned),
            title: title.to_owned(),
            saved: now(),
            postponed: false,
        };
        let text =
            serde_json::to_vec_pretty(&meta).map_err(|e| FileError::Corrupt(e.to_string()))?;
        fs::write(meta_path(&self.path), text)?;
        Ok(())
    }

    /// Removes the copy: the document was saved or closed on purpose.
    pub fn clear(&self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(meta_path(&self.path));
        let _ = fs::remove_file(self.path.with_extension("part"));
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Ends without removing the copy, so the next run offers it: a
    /// restart for an update hands its documents over this way.
    pub fn abandon(mut self) {
        self.lock = None;
        self.path = PathBuf::new();
    }
}

impl Drop for Autosave {
    fn drop(&mut self) {
        // The run ends normally: what was not saved was given up.
        if !self.path.as_os_str().is_empty() {
            self.clear();
        }
    }
}

/// A copy a crashed run left.
#[derive(Clone, Debug, PartialEq)]
pub struct Orphan {
    pub path: PathBuf,
    pub meta: Meta,
}

/// Copies in `dir` that no running ShapeIt holds, newest first.
pub fn orphans(dir: &Path) -> Vec<Orphan> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Orphan> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "shapeit"))
        .filter_map(|path| {
            // Held by a running ShapeIt: not an orphan.
            let lock = Lock::take(&path).ok()?;
            drop(lock);
            let meta = fs::read(meta_path(&path))
                .ok()
                .and_then(|b| serde_json::from_slice::<Meta>(&b).ok())
                .unwrap_or_else(|| Meta {
                    original: None,
                    title: String::new(),
                    saved: 0,
                    postponed: false,
                });
            Some(Orphan { path, meta })
        })
        .collect();
    found.sort_by_key(|o| std::cmp::Reverse(o.meta.saved));
    found
}

impl Orphan {
    pub fn load(&self) -> Result<Document, FileError> {
        file::load(&self.path)
    }

    /// The file it came from holds the very same: nothing to recover.
    pub fn is_saved_already(&self) -> bool {
        let Some(original) = &self.meta.original else {
            return false;
        };
        matches!(
            (self.load(), file::load(original)),
            (Ok(copy), Ok(kept)) if copy == kept
        )
    }

    /// Keeps the copy, but no longer offers it by itself.
    pub fn postpone(&mut self) {
        self.meta.postponed = true;
        if let Ok(text) = serde_json::to_vec_pretty(&self.meta)
            && let Err(e) = fs::write(meta_path(&self.path), text)
        {
            eprintln!("autosave: {e}");
        }
    }

    /// Removes the copy for good.
    pub fn discard(&self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(meta_path(&self.path));
    }
}
