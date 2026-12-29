//! A log of what went wrong while building: failed steps with what the
//! kernel said, and bodies that became meshes. It stays on this computer,
//! without names or paths, and its end goes into the problem report.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use shapeit_redact::Redactor;

use crate::ShapeItApp;

/// The log is started over once it is this long; one older copy is kept.
const LIMIT: u64 = 512 * 1024;

/// How many lines of it the problem report takes.
const REPORTED: usize = 30;

/// What has been written, so a rebuild does not say it again.
#[derive(Default)]
pub struct Diagnostics {
    said: BTreeSet<String>,
    /// The model last looked at.
    seen: u64,
}

pub fn path(data: &Path) -> PathBuf {
    data.join("logs").join("diagnostic.log")
}

/// The last lines of the log, if there is one.
pub fn tail(data: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path(data)).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(REPORTED);
    let tail = lines.get(from..)?.join("\n");
    (!tail.is_empty()).then_some(tail)
}

fn append(path: &Path, lines: &[String]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > LIMIT) {
        std::fs::rename(path, path.with_extension("old.log"))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    for line in lines {
        writeln!(file, "{time} {line}")?;
    }
    Ok(())
}

impl ShapeItApp {
    /// Writes down a frame or a rebuild that took too long.
    pub(crate) fn note_slow(&self, line: &str) {
        if let Some(paths) = &self.paths {
            // A log that cannot be written is not worth stopping the work for.
            let _ = append(&path(&paths.data), &[line.to_owned()]);
        }
    }

    /// Writes down what the last rebuild reported and was not yet written.
    pub(crate) fn note_diagnostics(&mut self) {
        let Some(paths) = &self.paths else {
            return;
        };
        if self.diagnostics.seen == self.workspace.content {
            return;
        }
        self.diagnostics.seen = self.workspace.content;
        let built = &self.workspace.built;
        let steps = &self.workspace.document().steps;
        let kind = |id: shapeit_document::StepId| {
            steps
                .iter()
                .find(|s| s.id == id)
                .map(|s| crate::timeline::command_of(&s.operation))
                .and_then(shapeit_commands::find)
                .map_or("?", |c| c.id.name())
        };
        let mut lines = Vec::new();
        for (id, error) in &built.errors {
            lines.push(format!(
                "error step {} {}: {:?}: {}",
                id.0,
                kind(*id),
                error.kind,
                error.detail.replace('\n', " ")
            ));
        }
        for id in &built.faceted {
            lines.push(format!("mesh step {} {}", id.0, kind(*id)));
        }
        lines.retain(|line| self.diagnostics.said.insert(line.clone()));
        if lines.is_empty() {
            return;
        }
        let redactor = Redactor::for_current_user();
        let lines: Vec<String> = lines.iter().map(|l| redactor.redact(l)).collect();
        // A log that cannot be written is not worth stopping the work for.
        let _ = append(&path(&paths.data), &lines);
    }
}
