use crate::content::InkContent;
use crate::history::History;
use crate::pages::PageEdit;
use crate::{Layout, PageSize, Point, RawSample, Stroke, StrokeId, StrokeStyle};
use stonenote_ink::{Geometry, Pressure, Sweep};

#[derive(Default)]
pub(super) struct PageContent {
    pub paper: crate::paper::PaperStyle,
    pub ink: InkContent,
    pub groups: crate::elements::Groups,
    pub media: crate::media::Media,
}

/// All sheets share one timeline. The immutable layout holds page sizes
/// and their derived positions in document order, independent of the view.
pub(super) struct Document {
    pub(super) contents: Vec<PageContent>,
    pub layout: Layout,
    pub default_paper: crate::paper::PaperStyle,
    pub(super) history: History,
    pub(super) originals: crate::media::Originals,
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
            contents: (0..count).map(|_| PageContent::default()).collect(),
            layout,
            default_paper: Default::default(),
            history: History::default(),
            originals: Default::default(),
        }
    }
    pub fn state(&self) -> u64 {
        self.history.state()
    }
    pub fn contents_mut(&mut self) -> &mut [PageContent] {
        &mut self.contents
    }
    pub fn count(&self) -> usize {
        self.contents.iter().map(|c| c.ink.strokes().len()).sum()
    }
    pub fn edit_revision(&self) -> u64 {
        self.history.edit_revision
    }
    pub fn last_object(&self) -> Option<crate::media::ObjectId> {
        self.history.last_object
    }
    pub fn strokes(&self, page: usize) -> &[Stroke] {
        self.contents[page].ink.strokes()
    }

    pub fn begin_stroke(
        &mut self,
        page: usize,
        pos: Point,
        style: StrokeStyle,
        hz: u64,
        resume: bool,
    ) {
        self.history.appended(
            page,
            self.contents[page].ink.begin_stroke(pos, style, hz),
            resume,
        );
    }

    #[inline]
    pub fn write(&mut self, page: usize, sample: RawSample) -> StrokeId {
        self.contents[page].ink.write(sample)
    }

    pub fn recolor(&mut self, page: usize, ids: &[StrokeId], rgb: [u8; 3]) -> bool {
        self.history
            .record(page, self.contents[page].ink.recolor(ids, rgb))
    }

    pub fn erase(&mut self, sweep: Sweep, pressure: Pressure, geometry: Geometry, area: bool) {
        let mut visit = |page: usize, sweep: Sweep| {
            let content = &mut self.contents[page];
            let ink = &mut content.ink;
            self.history
                .extend_erase(page, &mut content.groups, |pending, groups| {
                    let mut changes = std::collections::HashMap::new();
                    if area {
                        ink.cut(sweep, pressure, geometry, pending, |id, pieces| {
                            if !groups.is_empty() {
                                changes.insert(id, pieces.iter().map(Stroke::id).collect());
                            }
                        });
                    } else {
                        let first = pending.len();
                        ink.erase(sweep, pressure, geometry, pending);
                        if !groups.is_empty() {
                            for edit in &pending[first..] {
                                changes.extend(edit.removed().map(|id| (id, vec![])));
                            }
                        }
                    }
                    crate::elements::replace_members(groups, changes);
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
        let content = &mut self.contents[page];
        if content.media.objects.is_empty() && content.groups.is_empty() {
            return self.history.record(page, content.ink.clear());
        }
        self.history.cleared(
            page,
            std::mem::take(&mut content.ink),
            std::mem::take(&mut content.media.objects),
            std::mem::take(&mut content.groups),
        );
        true
    }
    pub fn edit_media(&mut self, page: usize, edit: crate::media::Edit) {
        let id = edit.object(&self.contents[page].media);
        let inverse = edit.apply(&mut self.contents[page].media);
        self.history.media_changed(page, inverse, id);
    }
    pub fn replay(&mut self, redo: bool, target: &mut usize) -> bool {
        self.history.replay(
            redo,
            &mut self.contents,
            &mut self.layout,
            &mut self.default_paper,
            target,
        )
    }
}
