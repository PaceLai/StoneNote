//! Page edits change the layout and move containers, never their samples.
//! History applies the exact inverse in the document order of the same step.
use crate::{Canvas, Layout, PageSize, Point, View, document::PageContent};

pub(super) enum PageEdit {
    Insert(usize, Vec<(PageSize, PageContent)>),
    Remove(usize, usize),
    Move(usize, usize),
    Resize(usize, PageSize),
}

impl PageEdit {
    /// Validate the new layout before moving any ink. A rejected change
    /// leaves the document, redo branch and renderer key alone.
    fn next_layout(&self, layout: &Layout) -> Option<Layout> {
        let n = layout.page_count();
        if n == 0 {
            return None;
        }
        let mut sizes: Vec<_> = layout.sizes().collect();
        match *self {
            Self::Insert(at, ref batch) if at <= n && !batch.is_empty() => {
                sizes.splice(at..at, batch.iter().map(|(size, _)| *size));
            }
            Self::Remove(at, count) if count > 0 && count < n && at <= n - count => {
                sizes.drain(at..at + count);
            }
            Self::Move(from, to) if from < n && to < n && from != to => {
                let size = sizes.remove(from);
                sizes.insert(to, size);
            }
            Self::Resize(at, size) if at < n && sizes[at] != size => sizes[at] = size,
            _ => return None,
        }
        Layout::paged(&sizes)
    }

    pub fn apply(
        self,
        layout: &mut Layout,
        contents: &mut Vec<PageContent>,
    ) -> Option<(Self, usize)> {
        let next = self.next_layout(layout)?;
        let previous = |index| layout.sizes().nth(index).unwrap();
        let (inverse, focus) = match self {
            Self::Insert(at, batch) => {
                let count = batch.len();
                contents.splice(at..at, batch.into_iter().map(|(_, page)| page));
                (Self::Remove(at, count), at)
            }
            Self::Remove(at, count) => {
                let batch = layout
                    .sizes()
                    .skip(at)
                    .zip(contents.drain(at..at + count))
                    .collect();
                (Self::Insert(at, batch), at.min(contents.len() - 1))
            }
            Self::Move(from, to) => {
                let page = contents.remove(from);
                contents.insert(to, page);
                (Self::Move(to, from), to)
            }
            Self::Resize(at, _) => (Self::Resize(at, previous(at)), at),
        };
        *layout = next;
        Some((inverse, focus))
    }
}

#[derive(Clone, Copy)]
pub enum PageFit {
    KeepZoom,
    Width,
    Whole,
}

impl Canvas {
    /// The page under the viewport centre, including the nearest sheet in a gap.
    pub fn current_page(&self, center: Point) -> Option<(usize, PageSize)> {
        let layout = self.layout();
        let index = layout.nearest(self.view.world(center)[1]);
        Some((index, PageSize::new(layout.page(index)?.size)?))
    }

    pub(super) fn change_pages(&mut self, edit: PageEdit) -> bool {
        if self.has_contact() {
            return false;
        }
        let Some(focus) = self.document.change_pages(edit) else {
            return false;
        };
        self.target = focus;
        true
    }

    /// Zero-based insertion position. The page count appends at the end.
    pub fn insert_page(&mut self, index: usize, size: PageSize) -> bool {
        self.insert_styled_page(index, size, self.document.default_paper)
    }
    pub fn insert_styled_page(
        &mut self,
        index: usize,
        size: PageSize,
        paper: crate::paper::PaperStyle,
    ) -> bool {
        if !paper.valid_for(true) {
            return false;
        }
        self.change_pages(PageEdit::Insert(
            index,
            vec![(
                size,
                PageContent {
                    paper,
                    ..Default::default()
                },
            )],
        ))
    }
    pub fn remove_page(&mut self, index: usize) -> bool {
        self.change_pages(PageEdit::Remove(index, 1))
    }
    pub fn move_page(&mut self, from: usize, to: usize) -> bool {
        self.change_pages(PageEdit::Move(from, to))
    }
    pub fn resize_page(&mut self, index: usize, size: PageSize) -> bool {
        self.change_pages(PageEdit::Resize(index, size))
    }
    /// Newly inserted, moved or restored sheet after a layout change.
    pub fn target_page(&self) -> usize {
        self.target
    }
    pub fn show_page(&mut self, time: u64, extent: Point, index: usize, fit: PageFit) -> bool {
        let Some(rect) = self.layout().page(index) else {
            return false;
        };
        if self.has_contact() {
            return false;
        }
        let [width, height] = rect.size;
        let horizontal = (extent[0] - 48.) / width;
        let vertical = (extent[1] - 48.) / height;
        let zoom = match fit {
            PageFit::KeepZoom => self.view.zoom,
            PageFit::Width => horizontal,
            PageFit::Whole => horizontal.min(vertical),
        }
        .clamp(0.05, 64.);
        let margin = (extent[1] * 0.5).min(24.);
        self.target = index;
        self.view = View {
            origin: [
                rect.origin[0] + (width - extent[0] / zoom) * 0.5,
                rect.origin[1] + ((height - extent[1] / zoom) * 0.5).min(-margin / zoom),
            ],
            zoom,
        };
        self.changed(time);
        true
    }
}
