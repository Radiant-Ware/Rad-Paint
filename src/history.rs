//! Bounded, region-based undo and redo.
//!
//! Each completed edit stores only the bounding box that actually changed,
//! plus that region before and after. A full-canvas snapshot is taken while
//! an edit is in progress, then released when the edit is committed.

use std::collections::VecDeque;

use egui::Color32;

use crate::{document::Document, geom::RectI, paint::diff_bounds};

/// One step of history: either a region of an unchanged canvas, or a whole
/// document replacement for edits that change the canvas size (crop).
#[derive(Clone, Debug)]
enum Edit {
    Pixels(Patch),
    Replace {
        before: Box<Document>,
        after: Box<Document>,
    },
}

impl Edit {
    fn bytes(&self) -> usize {
        match self {
            Self::Pixels(patch) => patch.bytes(),
            Self::Replace { before, after } => {
                (before.pixels().len() + after.pixels().len()) * std::mem::size_of::<Color32>()
            }
        }
    }

    fn apply_before(&self, doc: &mut Document) {
        match self {
            Self::Pixels(patch) => patch.apply_before(doc),
            Self::Replace { before, .. } => {
                *doc = (**before).clone();
                doc.mark_all_dirty();
            }
        }
    }

    fn apply_after(&self, doc: &mut Document) {
        match self {
            Self::Pixels(patch) => patch.apply_after(doc),
            Self::Replace { after, .. } => {
                *doc = (**after).clone();
                doc.mark_all_dirty();
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Patch {
    pub rect: RectI,
    pub before: Vec<Color32>,
    pub after: Vec<Color32>,
}

impl Patch {
    fn bytes(&self) -> usize {
        (self.before.len() + self.after.len()) * std::mem::size_of::<Color32>()
    }

    fn apply_before(&self, doc: &mut Document) {
        doc.replace_region(self.rect, &self.before);
    }

    fn apply_after(&self, doc: &mut Document) {
        doc.replace_region(self.rect, &self.after);
    }
}

pub struct History {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    bytes: usize,
    max_bytes: usize,
    max_actions: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(96 * 1024 * 1024, 256)
    }
}

impl History {
    pub fn new(max_bytes: usize, max_actions: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            bytes: 0,
            max_bytes,
            max_actions,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.bytes = 0;
    }

    /// Record the change between the full `before` snapshot and the document.
    /// Returns false when nothing actually changed.
    pub fn record(&mut self, doc: &mut Document, before: &[Color32]) -> bool {
        let Some(rect) = diff_bounds(before, doc.pixels(), doc.width()) else {
            return false;
        };
        let rect = rect.clamp_to(doc.width(), doc.height());
        if rect.is_empty() {
            return false;
        }

        let patch = Patch {
            rect,
            before: region_from(before, doc.width(), rect),
            after: doc.region(rect),
        };
        self.push(Edit::Pixels(patch));
        doc.mark_dirty(rect);
        true
    }

    /// Record a whole-document replacement, such as a crop, as one edit.
    /// Returns false when the two documents are identical.
    pub fn record_replace(&mut self, before: Document, after: Document) -> bool {
        if before.size() == after.size() && before.pixels() == after.pixels() {
            return false;
        }
        self.push(Edit::Replace {
            before: Box::new(before),
            after: Box::new(after),
        });
        true
    }

    fn push(&mut self, edit: Edit) {
        // A new edit invalidates the redo branch.
        self.bytes -= self.redo.iter().map(Edit::bytes).sum::<usize>();
        self.redo.clear();

        self.bytes += edit.bytes();
        self.undo.push_back(edit);
        while self.undo.len() > self.max_actions {
            if let Some(removed) = self.undo.pop_front() {
                self.bytes -= removed.bytes();
            }
        }
        while self.bytes > self.max_bytes && self.undo.len() > 1 {
            if let Some(removed) = self.undo.pop_front() {
                self.bytes -= removed.bytes();
            }
        }
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(edit) = self.undo.pop_back() else {
            return false;
        };
        edit.apply_before(doc);
        self.redo.push(edit);
        true
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(edit) = self.redo.pop() else {
            return false;
        };
        edit.apply_after(doc);
        self.undo.push_back(edit);
        true
    }
}

fn region_from(pixels: &[Color32], width: usize, rect: RectI) -> Vec<Color32> {
    let mut out = Vec::with_capacity(rect.area());
    for y in rect.y0..rect.y1 {
        let start = y as usize * width + rect.x0 as usize;
        out.extend_from_slice(&pixels[start..start + rect.width() as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint;

    #[test]
    fn undo_and_redo_restore_pixels() {
        let mut doc = Document::new(50, 50, Color32::WHITE);
        let mut history = History::default();
        let before = doc.pixels().to_vec();

        paint::rectangle(
            &mut doc,
            RectI::new(10, 10, 30, 30),
            2.0,
            Some(Color32::RED),
            Color32::BLACK,
        );
        assert!(history.record(&mut doc, &before));
        assert_eq!(doc.pixel(20, 20), Color32::RED);
        assert!(history.can_undo());

        assert!(history.undo(&mut doc));
        assert_eq!(doc.pixel(20, 20), Color32::WHITE);
        assert!(history.can_redo());

        assert!(history.redo(&mut doc));
        assert_eq!(doc.pixel(20, 20), Color32::RED);
        assert_eq!(history.undo_len(), 1);
        assert_eq!(history.redo_len(), 0);
    }

    #[test]
    fn a_new_edit_drops_the_redo_branch() {
        let mut doc = Document::new(20, 20, Color32::WHITE);
        let mut history = History::default();

        let before = doc.pixels().to_vec();
        doc.set_pixel(2, 2, Color32::BLACK);
        history.record(&mut doc, &before);
        history.undo(&mut doc);
        assert!(history.can_redo());

        let before = doc.pixels().to_vec();
        doc.set_pixel(5, 5, Color32::RED);
        history.record(&mut doc, &before);
        assert!(!history.can_redo());
        assert_eq!(history.undo_len(), 1);
    }

    #[test]
    fn patches_only_cover_the_changed_region() {
        let mut doc = Document::new(1000, 1000, Color32::WHITE);
        let mut history = History::default();
        let before = doc.pixels().to_vec();
        doc.set_pixel(400, 500, Color32::BLACK);
        history.record(&mut doc, &before);
        assert_eq!(history.bytes(), 2 * 4);
        assert!(history.bytes() < 1000);
    }

    #[test]
    fn history_is_bounded_by_memory() {
        let mut doc = Document::new(100, 100, Color32::WHITE);
        let mut history = History::new(8 * 4 * 2 + 8, 100);
        for i in 0..10 {
            let before = doc.pixels().to_vec();
            doc.set_pixel(i, i, Color32::BLACK);
            history.record(&mut doc, &before);
        }
        assert!(history.undo_len() < 10);
        assert!(history.bytes() <= 8 * 4 * 2 + 8);
    }

    #[test]
    fn replacing_the_document_is_undoable() {
        let mut doc = Document::new(40, 30, Color32::WHITE);
        doc.set_pixel(10, 10, Color32::BLACK);
        let mut history = History::default();
        let before = doc.clone();

        doc.resize_to(RectI::new(5, 5, 25, 20), Color32::BLACK);
        assert!(history.record_replace(before, doc.clone()));
        assert_eq!(doc.size(), (20, 15));
        assert_eq!(doc.pixel(5, 5), Color32::BLACK);

        assert!(history.undo(&mut doc));
        assert_eq!(doc.size(), (40, 30));
        assert_eq!(doc.pixel(10, 10), Color32::BLACK);

        assert!(history.redo(&mut doc));
        assert_eq!(doc.size(), (20, 15));
        assert_eq!(doc.pixel(5, 5), Color32::BLACK);
    }

    #[test]
    fn a_replace_with_identical_documents_is_not_recorded() {
        let doc = Document::new(4, 4, Color32::WHITE);
        let mut history = History::default();
        assert!(!history.record_replace(doc.clone(), doc));
        assert!(!history.can_undo());
    }

    #[test]
    fn a_no_op_is_not_recorded() {
        let mut doc = Document::new(10, 10, Color32::WHITE);
        let mut history = History::default();
        let before = doc.pixels().to_vec();
        doc.set_pixel(2, 2, Color32::WHITE);
        assert!(!history.record(&mut doc, &before));
        assert!(!history.can_undo());
    }
}
