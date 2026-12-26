//! Unlimited undo and redo (FR 4.3.4): every change keeps the document as
//! it was. Documents hold steps, not geometry, so a snapshot is small.

use crate::model::Document;

/// A document with its undo and redo stacks.
#[derive(Clone, Debug, Default)]
pub struct Editor {
    document: Document,
    undo: Vec<(String, Document)>,
    redo: Vec<(String, Document)>,
    /// Changes since the last save.
    dirty: bool,
    /// The document as it is in the file: undoing back to it is no change.
    saved: Option<Document>,
    /// Counts every change, so an autosave can tell it is behind.
    revision: u64,
}

impl Editor {
    pub fn new(document: Document) -> Self {
        Self {
            saved: Some(document.clone()),
            document,
            ..Self::default()
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Changes the document as one undoable step called `label`. A change
    /// that leaves the document as it was is not recorded.
    pub fn change<T>(&mut self, label: &str, edit: impl FnOnce(&mut Document) -> T) -> T {
        let before = self.document.clone();
        let result = edit(&mut self.document);
        if self.document != before {
            self.undo.push((label.to_owned(), before));
            self.redo.clear();
            self.dirty = true;
            self.revision += 1;
        }
        result
    }

    /// Changes the document as part of the last change: a value still being
    /// set in an open card. No new undo step; what was undone is gone.
    pub fn amend<T>(&mut self, edit: impl FnOnce(&mut Document) -> T) -> T {
        let result = edit(&mut self.document);
        self.redo.clear();
        self.dirty = true;
        self.revision += 1;
        result
    }

    /// Undoes the last change; returns its label.
    pub fn undo(&mut self) -> Option<String> {
        let (label, before) = self.undo.pop()?;
        let now = std::mem::replace(&mut self.document, before);
        self.redo.push((label.clone(), now));
        self.dirty = self.differs();
        self.revision += 1;
        Some(label)
    }

    /// Redoes the last undone change; returns its label.
    pub fn redo(&mut self) -> Option<String> {
        let (label, after) = self.redo.pop()?;
        let now = std::mem::replace(&mut self.document, after);
        self.undo.push((label.clone(), now));
        self.dirty = self.differs();
        self.revision += 1;
        Some(label)
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }

    /// How a body looks (hidden, folder), changed outside the history:
    /// showing a body is not something to undo. It still needs saving.
    pub fn look_mut(&mut self, body: crate::StepId) -> &mut crate::BodyLook {
        self.dirty = true;
        self.revision += 1;
        self.document.look_mut(body)
    }

    /// The lighting of the realistic view, changed outside the history:
    /// a slider moved is not a step to undo. It still needs saving.
    pub fn scene_mut(&mut self) -> &mut crate::model::Scene {
        self.dirty = true;
        self.revision += 1;
        &mut self.document.scene
    }

    /// The pinned sizes: changing them is not a step of the history.
    pub fn pins_mut(&mut self) -> &mut Vec<crate::model::Pin> {
        self.dirty = true;
        self.revision += 1;
        &mut self.document.pins
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
        self.saved = Some(self.document.clone());
    }

    /// `written` is what the file now holds; the document may have gone on
    /// while it was being written.
    pub fn mark_saved_as(&mut self, written: Document) {
        self.saved = Some(written);
        self.dirty = self.differs();
    }

    fn differs(&self) -> bool {
        self.saved.as_ref() != Some(&self.document)
    }

    /// Has changes to save, though none were made here: a recovered copy.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
        self.dirty = true;
        self.revision += 1;
    }

    /// Grows with every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undoing_back_to_the_saved_document_is_no_change() {
        let mut editor = Editor::new(Document::default());
        let rename = |editor: &mut Editor, name: &str| {
            editor.change("name", |d| {
                d.step_names.insert(crate::StepId(1), name.to_owned())
            });
        };
        rename(&mut editor, "a");
        editor.mark_saved();
        rename(&mut editor, "b");
        assert!(editor.is_dirty());
        editor.undo();
        assert!(!editor.is_dirty(), "as saved");
        editor.undo();
        assert!(editor.is_dirty(), "before the save");
        editor.redo();
        assert!(!editor.is_dirty());
        // A recovered copy is in no file, wherever undo leads.
        editor.mark_unsaved();
        editor.undo();
        editor.redo();
        assert!(editor.is_dirty());
    }
}
