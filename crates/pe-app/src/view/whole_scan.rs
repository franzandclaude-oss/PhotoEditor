//! The kept whole-scan view (stage 3, Task 11; the trim tool of Task 12
//! reuses it): a copy of the open document with the trim taken off, built
//! once and kept, and rebuilt only when the document changes under it.
//!
//! The viewer's pacing compares documents by pointer, so a view that made
//! a new copy every frame would never settle: this one hands out the same
//! `Arc` for as long as the photo's document is the same one, and the view
//! goes sharp and stays still.

use pe_engine::EditDoc;
use std::sync::Arc;

/// `doc` with no trim; everything else (the turns, the conversion, the
/// tone) as it is, so the whole scan is drawn as the photo is.
pub fn whole_scan_doc(doc: &EditDoc) -> EditDoc {
    let mut whole = doc.clone();
    whole.geometry.trim = None;
    whole
}

/// The whole-scan document and the document it was made from.
#[derive(Debug, Default)]
pub struct WholeScanView {
    kept: Option<(Arc<EditDoc>, Arc<EditDoc>)>,
}

impl WholeScanView {
    /// The whole-scan document of `doc`: the one kept while `doc` is the
    /// same document (by pointer), otherwise a new one, which is kept.
    pub fn get(&mut self, doc: &Arc<EditDoc>) -> Arc<EditDoc> {
        if let Some((source, whole)) = &self.kept
            && Arc::ptr_eq(source, doc)
        {
            return Arc::clone(whole);
        }
        let whole = Arc::new(whole_scan_doc(doc));
        self.kept = Some((Arc::clone(doc), Arc::clone(&whole)));
        whole
    }

    /// The view is no longer in use: nothing is kept.
    pub fn release(&mut self) {
        self.kept = None;
    }

    /// Whether a whole-scan document is kept.
    pub fn is_kept(&self) -> bool {
        self.kept.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::Trim;

    fn trimmed() -> Arc<EditDoc> {
        let mut doc = EditDoc::default();
        doc.geometry.trim = Some(Trim {
            x0: 10,
            y0: 10,
            x1: 100,
            y1: 100,
        });
        doc.geometry.quarter_turns = 1;
        doc.tone.levels.master.gamma = 1.3;
        Arc::new(doc)
    }

    #[test]
    fn it_is_the_document_without_its_trim() {
        let doc = trimmed();
        let whole = whole_scan_doc(&doc);
        assert_eq!(whole.geometry.trim, None);
        assert_eq!(whole.geometry.quarter_turns, 1);
        assert_eq!(whole.tone, doc.tone);
        assert!(doc.geometry.trim.is_some(), "the saved trim is untouched");
    }

    #[test]
    fn it_is_built_once_and_kept_for_one_document() {
        let doc = trimmed();
        let mut view = WholeScanView::default();
        let first = view.get(&doc);
        for _ in 0..5 {
            assert!(
                Arc::ptr_eq(&first, &view.get(&doc)),
                "pacing sees one document"
            );
        }
    }

    #[test]
    fn it_is_rebuilt_when_the_document_changes() {
        let doc = trimmed();
        let mut view = WholeScanView::default();
        let first = view.get(&doc);
        // The same contents in another document are another document.
        let other = Arc::new((*doc).clone());
        let second = view.get(&other);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(Arc::ptr_eq(&second, &view.get(&other)));
        view.release();
        assert!(!view.is_kept());
    }
}
