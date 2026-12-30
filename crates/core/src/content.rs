//! Ordered ink in one local coordinate space. Edits own their inverse data,
//! independent of the document's undo stack and the current view.
use crate::{Point, RawSample, Stroke, StrokeId, StrokeStyle};
use std::collections::HashSet;
use stonenote_ink::{Geometry, Pressure, Sweep};

/// Swap a contiguous range in drawing order with the strokes held by history.
/// The inverse owns the removed strokes, including their original sample buffers.
pub(super) struct RangeEdit {
    start: usize,
    count: usize,
    restore: Vec<Stroke>,
}

impl RangeEdit {
    pub fn insert(start: usize, restore: Vec<Stroke>) -> Self {
        Self {
            start,
            count: 0,
            restore,
        }
    }
    pub fn remove(start: usize) -> Self {
        Self {
            start,
            count: 1,
            restore: vec![],
        }
    }
    pub fn removed(&self) -> impl Iterator<Item = StrokeId> + '_ {
        self.restore.iter().map(Stroke::id)
    }
    pub(super) fn replay(edits: Vec<Self>, content: &mut InkContent) -> Vec<Self> {
        edits
            .into_iter()
            .rev()
            .map(|e| e.apply(&mut content.strokes))
            .collect()
    }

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

pub(super) struct ColorSwap {
    index: usize,
    id: StrokeId,
    rgb: [u8; 3],
}

pub(super) enum InkEdit {
    Ranges(Vec<RangeEdit>),
    Recolor(Vec<ColorSwap>),
}
impl InkEdit {
    pub(super) fn apply(self, content: &mut InkContent) -> Self {
        match self {
            Self::Ranges(edits) => Self::Ranges(RangeEdit::replay(edits, content)),
            Self::Recolor(mut changes) => {
                // Later structural edits are undone first, so the original
                // draw indices are valid again. No document scan on replay.
                for change in &mut changes {
                    let stroke = &mut content.strokes[change.index];
                    assert_eq!(stroke.id(), change.id);
                    stroke.swap_rgb(&mut change.rgb);
                }
                Self::Recolor(changes)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct InkContent {
    pub(super) strokes: Vec<Stroke>,
}

impl InkContent {
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn begin_stroke(&mut self, pos: Point, style: StrokeStyle, hz: u64) -> InkEdit {
        let start = self.strokes.len();
        self.strokes.push(Stroke::new(pos, style, hz));
        InkEdit::Ranges(vec![RangeEdit {
            start,
            count: 1,
            restore: Vec::new(),
        }])
    }

    pub fn write(&mut self, sample: RawSample) -> StrokeId {
        let stroke = self.strokes.last_mut().expect("an active pen has a stroke");
        stroke.push(sample);
        stroke.id()
    }

    pub fn recolor(&mut self, ids: &[StrokeId], rgb: [u8; 3]) -> Option<InkEdit> {
        if ids.is_empty() {
            return None;
        }
        let selected: HashSet<_> = ids.iter().copied().collect();
        let changes: Vec<_> = self
            .strokes
            .iter_mut()
            .enumerate()
            .filter(|(_, s)| selected.contains(&s.id()) && s.style().rgb != rgb)
            .map(|(index, s)| {
                let mut old = rgb;
                s.swap_rgb(&mut old);
                ColorSwap {
                    index,
                    id: s.id(),
                    rgb: old,
                }
            })
            .collect();
        (!changes.is_empty()).then_some(InkEdit::Recolor(changes))
    }

    /// Remove in one stable pass. Indices count only the surviving prefix,
    /// so reversing the individual edits restores the original drawing order.
    pub fn erase(
        &mut self,
        sweep: Sweep,
        pressure: Pressure,
        geometry: Geometry,
        pending: &mut Vec<RangeEdit>,
    ) {
        let mut slots = Vec::new();
        let mut kept = 0;
        let removed: Vec<_> = self
            .strokes
            .extract_if(.., |s| {
                if s.hits(sweep, pressure, geometry) {
                    slots.push(kept);
                    true
                } else {
                    kept += 1;
                    false
                }
            })
            .collect();
        let mut previous = None;
        for (start, stroke) in slots.into_iter().zip(removed) {
            if previous != Some(start) {
                pending.push(RangeEdit {
                    start,
                    count: 0,
                    restore: vec![],
                });
                previous = Some(start);
            }
            pending.last_mut().unwrap().restore.push(stroke);
        }
    }

    /// Replace from the back so each inverse retains its original index.
    pub fn cut(
        &mut self,
        sweep: Sweep,
        pressure: Pressure,
        geometry: Geometry,
        pending: &mut Vec<RangeEdit>,
        mut cut: impl FnMut(StrokeId, &[Stroke]),
    ) {
        let mut changes = Vec::new();
        for (start, stroke) in self.strokes.iter_mut().enumerate() {
            if let Some(restore) = stroke.cut(sweep, pressure, geometry) {
                cut(stroke.id(), &restore);
                changes.push(RangeEdit {
                    start,
                    count: 1,
                    restore,
                });
            }
        }
        for change in changes.into_iter().rev() {
            pending.push(change.apply(&mut self.strokes));
        }
    }

    pub fn clear(&mut self) -> Option<InkEdit> {
        if self.strokes.is_empty() {
            return None;
        }
        Some(InkEdit::Ranges(vec![RangeEdit {
            start: 0,
            count: 0,
            restore: std::mem::take(&mut self.strokes),
        }]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_edits_round_trip_without_a_canvas_or_history() {
        let sample = RawSample {
            pos: [12.125, 15.375],
            time: 42,
            pressure: Some(1.25),
        };
        let mut a = InkContent::default();
        let mut b = InkContent::default();
        let undo_a = a.begin_stroke(sample.pos, StrokeStyle::default(), 1000);
        let id_a = a.write(sample);
        b.begin_stroke(sample.pos, StrokeStyle::default(), 1000);
        let id_b = b.write(sample);
        assert_ne!(id_a, id_b);
        assert!(b.recolor(&[id_a], [255, 0, 0]).is_none());

        let redo_a = undo_a.apply(&mut a);
        assert!(a.strokes().is_empty());
        assert_eq!(b.strokes()[0].id(), id_b);
        assert_eq!(b.strokes()[0].style(), StrokeStyle::default());
        redo_a.apply(&mut a);
        assert_eq!(a.strokes()[0].id(), id_a);
        assert_eq!(a.strokes()[0].samples(), &[sample]);
    }
}
