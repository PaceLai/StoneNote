use super::Session;
use stonenote_core::{
    Canvas, PageSize, Point,
    storage::{
        SavePoint, Snapshot,
        recovery::{Batch, Journal},
    },
};

/// The recovery cursor follows its document even when the host switches
/// canvases while a detached write is in flight.
pub(super) struct Document {
    pub(super) canvas: Canvas,
    journal: Journal,
}

impl Document {
    pub(super) fn new(canvas: Canvas) -> Self {
        Self {
            canvas,
            journal: Journal::default(),
        }
    }
}

impl Session {
    fn slot(&mut self, paged: bool) -> Option<&mut Document> {
        if self.canvas().layout().is_paged() == paged {
            Some(&mut self.current)
        } else {
            self.other.as_mut()
        }
    }

    pub fn document(&self, paged: bool) -> Option<&Canvas> {
        if self.canvas().layout().is_paged() == paged {
            Some(self.canvas())
        } else {
            self.other.as_ref().map(|d| &d.canvas)
        }
    }

    fn activate(&mut self, mut next: Document) -> Document {
        next.canvas.set_pen_style(self.canvas().pen_style());
        next.canvas.set_tool(self.canvas().tool());
        self.anchor = None;
        self.request_redraw();
        std::mem::replace(&mut self.current, next)
    }

    pub(super) fn switch_canvas(&mut self, time: u64, extent: Point) -> bool {
        if self.canvas().has_contact() {
            return false;
        }
        let next = self.other.take().unwrap_or_else(|| {
            let mut paged = Canvas::paged(&[PageSize::A4]).expect("valid A4 page");
            paged.set_input_clock(self.clock);
            paged.fit_first_page(time, extent);
            Document::new(paged)
        });
        self.other = Some(self.activate(next));
        true
    }

    /// Install a decoded document or a recovered copy, replacing only its
    /// own kind. On failure the caller retains the untouched incoming canvas.
    /// The host serializes installation with saves and recovery writes.
    pub fn install(&mut self, incoming: &mut Canvas) -> Result<(), &'static str> {
        if self.canvas().has_contact() || incoming.has_contact() {
            return Err("请先抬笔或结束拖动，再打开文档。");
        }
        incoming.set_input_clock(self.clock);
        let old = self.activate(Document::new(std::mem::take(incoming)));
        if old.canvas.layout().is_paged() == self.canvas().layout().is_paged() {
            *incoming = old.canvas;
        } else {
            self.other = Some(old);
        }
        self.cursor = None;
        Ok(())
    }

    pub fn snapshot(&mut self, paged: bool) -> std::io::Result<Snapshot> {
        self.slot(paged)
            .ok_or_else(|| std::io::Error::other("文档已关闭。"))?
            .canvas
            .snapshot()
    }

    pub fn mark_saved(&mut self, paged: bool, point: SavePoint) {
        if let Some(d) = self.slot(paged) {
            d.canvas.mark_saved(point);
        }
    }

    /// At most one outstanding batch per document. Return the cursor from
    /// Batch::write on success, or None after failure or journal retirement.
    pub fn capture_recovery(&mut self, paged: bool) -> Option<Batch> {
        let d = self.slot(paged)?;
        d.journal.capture(&mut d.canvas)
    }

    pub fn finish_recovery(&mut self, paged: bool, cursor: Option<Journal>) {
        if let Some(d) = self.slot(paged) {
            d.journal = cursor.unwrap_or_default();
        }
    }
}
