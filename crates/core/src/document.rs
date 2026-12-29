use crate::content::InkContent;
use crate::history::History;
use crate::pages::PageEdit;
use crate::{Layout, PageSize, Point, RawSample, Stroke, StrokeId, StrokeStyle};
use stonenote_ink::{Geometry, Pressure, Sweep};

/// All sheets share one timeline. The immutable layout holds page sizes
/// and their derived positions in document order, independent of the view.
pub(super) struct Document {
    contents: Vec<InkContent>,
    pub layout: Layout,
    history: History,
}

impl Default for Document {
    fn default() -> Self {
        Self::new(Layout::default(), 1)
    }
}

impl Document {
    pub fn paged(sizes: &[PageSize]) -> Option<Self> {
        Some(Self::new(Layout::paged(sizes)?, sizes.len()))
    }
    fn new(layout: Layout, count: usize) -> Self {
        Self {
            contents: (0..count).map(|_| InkContent::default()).collect(),
            layout,
            history: History::default(),
        }
    }
    pub fn state(&self) -> u64 {
        self.history.state()
    }
    pub fn contents_mut(&mut self) -> &mut [InkContent] {
        &mut self.contents
    }
    pub fn count(&self) -> usize {
        self.contents.iter().map(|c| c.strokes().len()).sum()
    }
    pub fn edit_revision(&self) -> u64 {
        self.history.edit_revision
    }
    pub fn strokes(&self, page: usize) -> &[Stroke] {
        self.contents[page].strokes()
    }

    pub fn begin_stroke(&mut self, page: usize, pos: Point, style: StrokeStyle, hz: u64) {
        self.history
            .appended(page, self.contents[page].begin_stroke(pos, style, hz));
    }

    #[inline]
    pub fn write(&mut self, page: usize, sample: RawSample) -> StrokeId {
        self.contents[page].write(sample)
    }

    pub fn recolor(&mut self, page: usize, ids: &[StrokeId], rgb: [u8; 3]) -> bool {
        self.history
            .record(page, self.contents[page].recolor(ids, rgb))
    }

    pub fn erase(&mut self, sweep: Sweep, pressure: Pressure, geometry: Geometry, area: bool) {
        let mut visit = |page: usize, sweep: Sweep| {
            let ink = &mut self.contents[page];
            self.history.extend_erase(page, |pending| {
                if area {
                    ink.cut(sweep, pressure, geometry, pending)
                } else {
                    ink.erase(sweep, pressure, geometry, pending)
                }
            });
        };
        if !self.layout.is_paged() {
            visit(0, sweep);
            return;
        }
        for page in self.layout.crossed(sweep.start, sweep.end) {
            let rect = self.layout.page(page).unwrap();
            if let Some((start, end)) = rect.clip(sweep.start, sweep.end) {
                visit(
                    page,
                    Sweep {
                        start,
                        end,
                        ..sweep
                    },
                );
            }
        }
    }

    pub fn finish(&mut self) {
        self.history.finish();
    }

    pub fn change_pages(&mut self, edit: PageEdit) -> Option<usize> {
        let (inverse, focus) = edit.apply(&mut self.layout, &mut self.contents)?;
        self.history.page_changed(inverse);
        Some(focus)
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }
    pub fn clear(&mut self, page: usize) -> bool {
        self.history.record(page, self.contents[page].clear())
    }
    pub fn replay(&mut self, redo: bool, target: &mut usize) -> bool {
        self.history
            .replay(redo, &mut self.contents, &mut self.layout, target)
    }
}
