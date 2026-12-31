use crate::content::{InkContent, InkEdit, RangeEdit};
use crate::elements::{Batch, Groups};
use crate::paper::{PaperEdit, PaperStyle};
use crate::{Layout, document::PageContent, media, pages::PageEdit};

// A single drag may return to a previously cut sheet. Replay the batches
// in reverse order as well as reversing the local edits in each batch.
type EraseBatch = (usize, Vec<RangeEdit>, Groups);

enum Step {
    Ink(usize, InkEdit),
    Erase(Vec<EraseBatch>),
    Page(Box<PageEdit>),
    Paper(Box<PaperEdit>),
    Media(usize, Box<media::Edit>),
    Batch(usize, Box<Batch>),
    Clear(usize, Box<(InkContent, Vec<media::Object>, Groups)>),
}

impl Step {
    fn apply(
        self,
        contents: &mut Vec<PageContent>,
        layout: &mut Layout,
        default_paper: &mut PaperStyle,
        target: &mut usize,
    ) -> Self {
        match self {
            Self::Batch(page, batch) => {
                Self::Batch(page, Box::new(batch.apply(&mut contents[page])))
            }
            Self::Ink(page, edit) => Self::Ink(page, edit.apply(&mut contents[page].ink)),
            Self::Erase(batches) => Self::Erase(
                batches
                    .into_iter()
                    .rev()
                    .map(|(page, edits, groups)| {
                        let c = &mut contents[page];
                        (
                            page,
                            RangeEdit::replay(edits, &mut c.ink),
                            std::mem::replace(&mut c.groups, groups),
                        )
                    })
                    .collect(),
            ),
            Self::Media(page, edit) => {
                Self::Media(page, Box::new(edit.apply(&mut contents[page].media)))
            }
            Self::Clear(page, mut saved) => {
                let content = &mut contents[page];
                std::mem::swap(&mut content.ink, &mut saved.0);
                std::mem::swap(&mut content.groups, &mut saved.2);
                std::mem::swap(&mut content.media.objects, &mut saved.1);
                Self::Clear(page, saved)
            }
            Self::Paper(mut edit) => {
                edit.swap(contents, default_paper);
                Self::Paper(edit)
            }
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
    pub(super) last_object: Option<media::ObjectId>,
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
        self.last_object = None;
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

    pub fn appended(&mut self, page: usize, mut inverse: InkEdit, resume: bool) {
        self.redo.clear();
        self.serial += 1;
        // A pressure gap starts a new drawable segment, but the same undo
        // step. Advance its serial even when two live segments have equal
        // lengths so that a recovery checkpoint observes the new segment.
        if resume
            && let Some((serial, Step::Ink(previous, InkEdit::Ranges(ranges)))) =
                self.undo.last_mut()
            && *previous == page
            && let InkEdit::Ranges(next) = &mut inverse
        {
            ranges.append(next);
            *serial = self.serial;
            return;
        }
        self.undo.push((self.serial, Step::Ink(page, inverse)));
    }

    /// An effective edit during a sweep follows it in the undo stack.
    /// A no-op leaves both the pending gesture and redo branch intact.
    pub fn record(&mut self, page: usize, inverse: Option<InkEdit>) -> bool {
        let Some(inverse) = inverse else { return false };
        self.commit(Step::Ink(page, inverse));
        true
    }

    pub fn paper_changed(&mut self, inverse: PaperEdit) {
        self.commit(Step::Paper(Box::new(inverse)));
    }
    pub fn page_changed(&mut self, inverse: PageEdit) {
        self.commit(Step::Page(Box::new(inverse)));
    }
    pub fn media_changed(&mut self, page: usize, inverse: media::Edit, id: media::ObjectId) {
        self.commit(Step::Media(page, Box::new(inverse)));
        self.last_object = Some(id);
    }
    pub fn batch(&mut self, page: usize, batch: Batch) {
        self.commit(Step::Batch(page, Box::new(batch)));
    }
    pub fn cleared(
        &mut self,
        page: usize,
        ink: InkContent,
        objects: Vec<media::Object>,
        groups: Groups,
    ) {
        self.commit(Step::Clear(page, Box::new((ink, objects, groups))));
    }
    fn commit(&mut self, step: Step) {
        self.finish();
        self.edited_existing();
        self.undo.push((self.serial, step));
    }

    pub fn extend_erase(
        &mut self,
        page: usize,
        groups: &mut Groups,
        apply: impl FnOnce(&mut Vec<RangeEdit>, &mut Groups),
    ) {
        if let Some((last, edits, _)) = self.pending.last_mut()
            && *last == page
        {
            let before = edits.len();
            apply(edits, groups);
            if edits.len() == before {
                return;
            }
        } else {
            let mut edits = Vec::new();
            let before = groups.clone();
            apply(&mut edits, groups);
            if edits.is_empty() {
                return;
            }
            self.pending.push((page, edits, before));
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
        contents: &mut Vec<PageContent>,
        layout: &mut Layout,
        default_paper: &mut PaperStyle,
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
        self.last_object = match &step {
            Step::Media(page, edit) => Some(edit.object(&contents[*page].media)),
            _ => None,
        };
        to.push((id, step.apply(contents, layout, default_paper, target)));
        self.edit_revision += 1;
        true
    }
}
