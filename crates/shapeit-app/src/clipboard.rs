//! Copying objects with the keys every program uses: what is copied is
//! remembered, pasting adds a copy of each beside the rest.

use eframe::egui;
use shapeit_document::StepId;
use shapeit_document::commands as document_commands;

use crate::ShapeItApp;

impl ShapeItApp {
    /// Remembers the picked objects. Their names go to the clipboard of the
    /// system, without which pasting would not be announced.
    pub(crate) fn copy_objects(&mut self, ctx: &egui::Context) {
        let mut picked: Vec<StepId> = self.workspace.selection.clone();
        for (body, _) in &self.workspace.parts {
            if !picked.contains(body) {
                picked.push(*body);
            }
        }
        if picked.is_empty() {
            self.notices.push(self.tr.tr("copy-nothing"));
            return;
        }
        let names: Vec<String> = picked
            .iter()
            .map(|&id| crate::objects_ui::name(&self.tr, self.workspace.document(), id))
            .collect();
        ctx.copy_text(names.join("\n"));
        self.clipboard = picked;
    }

    /// A copy of every remembered object that still exists, set aside along
    /// X so that they keep their places among themselves; the copies are
    /// picked, ready to be carried.
    pub(crate) fn paste_objects(&mut self) {
        if self.clipboard.is_empty() || self.refuse_read_only() {
            return;
        }
        let bodies: Vec<StepId> = self
            .clipboard
            .iter()
            .copied()
            .filter(|id| self.workspace.built.meshes.contains_key(id))
            .collect();
        let extent = bodies
            .iter()
            .filter_map(|id| self.workspace.built.mass.get(id))
            .fold(None, |all: Option<(f64, f64)>, m| {
                let (low, high) = (m.min[0], m.max[0]);
                Some(all.map_or((low, high), |(a, b)| (a.min(low), b.max(high))))
            });
        let Some((low, high)) = extent else {
            self.notices.push(self.tr.tr("copy-gone"));
            return;
        };
        let by = ((high - low) * 1.2).max(10.0).ceil();
        let label = self.tr.tr("cmd-paste-objects");
        let copies = self.workspace.change(&label, |document| {
            let mut copies = Vec::new();
            for body in &bodies {
                let args =
                    serde_json::json!({ "body": format!("b{}", body.0), "offset": [by, 0.0, 0.0] });
                if let Ok(command) = document_commands::command(document, "model.copy", &args) {
                    document_commands::apply(document, command);
                    copies.extend(document.steps.last().map(|s| s.id));
                }
            }
            copies
        });
        // Pasting again puts the next copy further along.
        self.clipboard = copies.clone();
        self.workspace.parts.clear();
        self.workspace.selection = copies;
    }
}
