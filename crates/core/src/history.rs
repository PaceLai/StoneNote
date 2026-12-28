use crate::{Stroke, StrokeId};
use std::collections::HashSet;

/// Swap a contiguous range in drawing order with the strokes held by history.
/// The inverse owns the removed strokes, including their original sample buffers.
struct Edit {
    start: usize,
    count: usize,
    restore: Vec<Stroke>,
}

impl Edit {
    fn apply(self, strokes: &mut Vec<Stroke>) -> Self {
        let count = self.restore.len();
        let restore = if self.start == 0 && self.count == strokes.len() {
            std::mem::replace(strokes, self.restore)
        } else {
            strokes
                .splice(self.start..self.start + self.count, self.restore)
                .collect()
        };
        Self {
            start: self.start,
            count,
            restore,
        }
    }
}

struct ColorSwap {
    index: usize,
    id: StrokeId,
    rgb: [u8; 3],
}

enum Step {
    Ranges(Vec<Edit>),
    Recolor(Vec<ColorSwap>),
}
impl Step {
    fn apply(self, strokes: &mut Vec<Stroke>) -> Self {
        match self {
            Self::Ranges(edits) => {
                Self::Ranges(edits.into_iter().rev().map(|e| e.apply(strokes)).collect())
            }
            Self::Recolor(mut changes) => {
                // Later structural edits are undone first, so the original
                // draw indices are valid again. No document scan on replay.
                for change in &mut changes {
                    let stroke = &mut strokes[change.index];
                    assert_eq!(stroke.id(), change.id);
                    stroke.swap_rgb(&mut change.rgb);
                }
                Self::Recolor(changes)
            }
        }
    }
}

/// Only the document and its edit history own ink. View, input and diagnostics
/// remain live when changing history. The last stroke can grow until pen-up.
#[derive(Default)]
pub(super) struct History {
    // Appending a new stroke or samples leaves the existing prefix unchanged.
    pub(super) edit_revision: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    pending: Vec<Edit>,
}

impl History {
    fn edited_existing(&mut self) {
        self.edit_revision += 1;
        self.redo.clear();
    }
    pub fn can_undo(&self) -> bool {
        !self.pending.is_empty() || !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    // The first sample is already visible. Record one inverse for the whole
    // gesture, independent of how many batches arrive before it ends.
    pub fn appended(&mut self, index: usize) {
        self.redo.clear();
        self.undo.push(Step::Ranges(vec![Edit {
            start: index,
            count: 1,
            restore: Vec::new(),
        }]));
    }

    pub fn recolor(&mut self, strokes: &mut Vec<Stroke>, ids: &[StrokeId], rgb: [u8; 3]) -> bool {
        if ids.is_empty() {
            return false;
        }
        let selected: HashSet<_> = ids.iter().copied().collect();
        let changes: Vec<_> = strokes
            .iter()
            .enumerate()
            .filter(|(_, s)| selected.contains(&s.id()) && s.style().rgb != rgb)
            .map(|(index, s)| ColorSwap {
                index,
                id: s.id(),
                rgb,
            })
            .collect();
        if changes.is_empty() {
            return false;
        }
        self.finish();
        self.edited_existing();
        self.undo.push(Step::Recolor(changes).apply(strokes));
        true
    }

    /// Remove in one stable pass. Indices count only the surviving prefix,
    /// so reversing the individual edits restores the original drawing order.
    pub fn erase(&mut self, strokes: &mut Vec<Stroke>, hit: impl Fn(&Stroke) -> bool) {
        let mut slots = Vec::new();
        let mut kept = 0;
        let removed: Vec<_> = strokes
            .extract_if(.., |s| {
                if hit(s) {
                    slots.push(kept);
                    true
                } else {
                    kept += 1;
                    false
                }
            })
            .collect();
        if removed.is_empty() {
            return;
        }
        self.edited_existing();
        let mut previous = None;
        for (start, stroke) in slots.into_iter().zip(removed) {
            if previous != Some(start) {
                self.pending.push(Edit {
                    start,
                    count: 0,
                    restore: vec![],
                });
                previous = Some(start);
            }
            self.pending.last_mut().unwrap().restore.push(stroke);
        }
    }

    /// Input indices refer to the unchanged document. Apply back to front
    /// so every splice (including zero survivors) is directly reversible.
    pub fn replace(&mut self, strokes: &mut Vec<Stroke>, changes: Vec<(usize, Vec<Stroke>)>) {
        if changes.is_empty() {
            return;
        }
        self.edited_existing();
        for (start, restore) in changes.into_iter().rev() {
            self.pending.push(
                Edit {
                    start,
                    count: 1,
                    restore,
                }
                .apply(strokes),
            );
        }
    }

    pub fn finish(&mut self) {
        if !self.pending.is_empty() {
            self.undo
                .push(Step::Ranges(std::mem::take(&mut self.pending)));
        }
    }

    pub fn clear(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        if strokes.is_empty() {
            return false;
        }
        self.edited_existing();
        self.undo.push(Step::Ranges(vec![Edit {
            start: 0,
            count: 0,
            restore: std::mem::take(strokes),
        }]));
        true
    }

    pub fn undo(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        let changed = Self::transfer(strokes, &mut self.undo, &mut self.redo);
        self.edit_revision += u64::from(changed);
        changed
    }
    pub fn redo(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        let changed = Self::transfer(strokes, &mut self.redo, &mut self.undo);
        self.edit_revision += u64::from(changed);
        changed
    }
    fn transfer(strokes: &mut Vec<Stroke>, from: &mut Vec<Step>, to: &mut Vec<Step>) -> bool {
        let Some(edit) = from.pop() else { return false };
        to.push(edit.apply(strokes));
        true
    }
}
