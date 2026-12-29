//! Named versions of a document (plan phase 5): snapshots kept in the file.
//! Going back to a version first keeps the current state as a version of
//! its own, so nothing is lost; deleting a version is the only way to lose
//! one, and the interface asks first.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Document;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// Unique in the document; never reused.
    pub id: u32,
    pub name: String,
    /// When it was made, in seconds since 1970.
    pub created: u64,
    /// The document as it was, without its versions.
    pub snapshot: Value,
}

/// Why a version could not be used.
#[derive(Clone, Debug, PartialEq)]
pub enum VersionError {
    NotFound(u32),
    /// The snapshot does not read as a document.
    Damaged(String),
}

impl std::fmt::Display for VersionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VersionError::NotFound(id) => write!(f, "there is no version {id}"),
            VersionError::Damaged(why) => write!(f, "the version is damaged: {why}"),
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Document {
    /// Keeps the document as it is now as version `name`; returns its id.
    pub fn save_version(&mut self, name: &str) -> u32 {
        let mut plain = self.clone();
        plain.versions.clear();
        let snapshot = serde_json::to_value(&plain).unwrap_or(Value::Null);
        let id = self.versions.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        let name = if name.trim().is_empty() {
            format!("#{id}")
        } else {
            name.trim().to_owned()
        };
        self.versions.push(Version {
            id,
            name,
            created: now(),
            snapshot,
        });
        id
    }

    /// The document of version `id`.
    pub fn version_document(&self, id: u32) -> Result<Document, VersionError> {
        let version = self
            .versions
            .iter()
            .find(|v| v.id == id)
            .ok_or(VersionError::NotFound(id))?;
        serde_json::from_value(version.snapshot.clone())
            .map_err(|e| VersionError::Damaged(e.to_string()))
    }

    /// Goes back to version `id`. The state before is kept first as a
    /// version named `before`.
    pub fn restore_version(&mut self, id: u32, before: &str) -> Result<(), VersionError> {
        let mut old = self.version_document(id)?;
        self.save_version(before);
        old.versions = std::mem::take(&mut self.versions);
        // Ids stay unique across the versions: never go below what was used.
        old.bump_next_id(self.next_step_id());
        *self = old;
        crate::variables::refresh(self);
        Ok(())
    }

    pub fn delete_version(&mut self, id: u32) -> Result<(), VersionError> {
        let before = self.versions.len();
        self.versions.retain(|v| v.id != id);
        if self.versions.len() == before {
            return Err(VersionError::NotFound(id));
        }
        Ok(())
    }

    pub fn rename_version(&mut self, id: u32, name: &str) -> Result<(), VersionError> {
        let v = self
            .versions
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or(VersionError::NotFound(id))?;
        if !name.trim().is_empty() {
            name.trim().clone_into(&mut v.name);
        }
        Ok(())
    }
}
