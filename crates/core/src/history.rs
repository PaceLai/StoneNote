use crate::content::{InkContent, InkEdit, RangeEdit};
use crate::{Layout, pages::PageEdit};

// A single drag may return to a previously cut sheet. Replay the batches
// in reverse order as well as reversing the local edits in each batch.
type EraseBatch = (usize, Vec<RangeEdit>);

enum Step {
    Ink(usize, InkEdit),
    Erase(Vec<EraseBatch>),
    Page(Box<PageEdit>),
}

impl Step {
    fn apply(
        self,
        contents: &mut Vec<InkContent>,
        layout: &mut Layout,
        target: &mut usize,
    ) -> Self {
        match self {
            Self::Ink(page, edit) => Self::Ink(page, edit.apply(&mut contents[page])),
            Self::Erase(batches) => Self::Erase(
                batches
                    .into_iter()
                    .rev()
                    .map(|(page, edits)| (page, RangeEdit::replay(edits, &mut contents[page])))
                    .collect(),
            ),
            Self::Page(edit) => {
                let (inverse, focus) = edit.apply(layout, contents).expect("reversible page edit");
                *target = focus;
                Self::Page(Box::new(inverse))
            }
        }
    }
}

/// One timeline for the document. Each completed step owns its inverse.
#[derive(Default)]
pub(super) struct History {
    // A new stroke leaves the renderer's completed prefix unchanged.
    pub(super) edit_revision: u64,
    // Stable across undo/redo. A new branch never reuses an old save point.
    serial: u64,
    undo: Vec<(u64, Step)>,
    redo: Vec<(u64, Step)>,
    pending: Vec<EraseBatch>,
}

impl History {
    pub fn state(&self) -> u64 {
        if self.pending.is_empty() {
            self.undo.last().map_or(0, |entry| entry.0)
        } else {
            self.serial
        }
    }

    fn edited_existing(&mut self) {
        self.serial += 1;
        self.edit_revision += 1;
        self.redo.clear();
    }
    pub fn can_undo(&self) -> bool {
        !self.pending.is_empty() || !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn appended(&mut self, page: usize, inverse: InkEdit) {
        self.redo.clear();
        self.serial += 1;
        self.undo.push((self.serial, Step::Ink(page, inverse)));
    }

    /// An effective edit during a sweep follows it in the undo stack.
    /// A no-op leaves both the pending gesture and redo branch intact.
    pub fn record(&mut self, page: usize, inverse: Option<InkEdit>) -> bool {
        let Some(inverse) = inverse else { return false };
        self.finish();
        self.edited_existing();
        self.undo.push((self.serial, Step::Ink(page, inverse)));
        true
    }

    pub fn page_changed(&mut self, inverse: PageEdit) {
        debug_assert!(self.pending.is_empty());
        self.edited_existing();
        self.undo.push((self.serial, Step::Page(Box::new(inverse))));
    }

    pub fn extend_erase(&mut self, page: usize, apply: impl FnOnce(&mut Vec<RangeEdit>)) {
        if let Some((last, edits)) = self.pending.last_mut()
            && *last == page
        {
            let before = edits.len();
            apply(edits);
            if edits.len() == before {
                return;
            }
        } else {
            let mut edits = Vec::new();
            apply(&mut edits);
            if edits.is_empty() {
                return;
            }
            self.pending.push((page, edits));
        }
        self.edited_existing();
    }

    pub fn finish(&mut self) {
        if !self.pending.is_empty() {
            self.undo
                .push((self.serial, Step::Erase(std::mem::take(&mut self.pending))));
        }
    }

    pub fn replay(
        &mut self,
        redo: bool,
        contents: &mut Vec<InkContent>,
        layout: &mut Layout,
        target: &mut usize,
    ) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((id, step)) = from.pop() else {
            return false;
        };
        to.push((id, step.apply(contents, layout, target)));
        self.edit_revision += 1;
        true
    }
}
