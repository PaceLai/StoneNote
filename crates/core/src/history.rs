use crate::Stroke;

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

/// Only the document and its edit history own ink. View, input and diagnostics
/// remain live when changing history. The last stroke can grow until pen-up.
#[derive(Default)]
pub(super) struct History {
    undo: Vec<Vec<Edit>>,
    redo: Vec<Vec<Edit>>,
    pending: Vec<Edit>,
}

impl History {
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
        self.undo.push(vec![Edit {
            start: index,
            count: 1,
            restore: Vec::new(),
        }]);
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
        self.redo.clear();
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
        self.redo.clear();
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
            self.undo.push(std::mem::take(&mut self.pending));
        }
    }

    pub fn clear(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        if strokes.is_empty() {
            return false;
        }
        self.redo.clear();
        self.undo.push(vec![Edit {
            start: 0,
            count: 0,
            restore: std::mem::take(strokes),
        }]);
        true
    }

    pub fn undo(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        Self::transfer(strokes, &mut self.undo, &mut self.redo)
    }
    pub fn redo(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        Self::transfer(strokes, &mut self.redo, &mut self.undo)
    }
    fn transfer(
        strokes: &mut Vec<Stroke>,
        from: &mut Vec<Vec<Edit>>,
        to: &mut Vec<Vec<Edit>>,
    ) -> bool {
        let Some(edit) = from.pop() else { return false };
        to.push(edit.into_iter().rev().map(|e| e.apply(strokes)).collect());
        true
    }
}
