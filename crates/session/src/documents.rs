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

/// File workers keep this handle until install has returned. After the swap
/// the same handle owns both the displaced canvas and its recovery index.
pub struct StagedDocument {
    canvas: Canvas,
    retired: Journal,
}

impl StagedDocument {
    pub fn new(canvas: Canvas) -> Self {
        Self {
            canvas,
            retired: Journal::default(),
        }
    }
    pub fn is_paged(&self) -> bool {
        self.canvas.layout().is_paged()
    }
    pub fn install(&mut self, session: &mut Session) -> Result<(), &'static str> {
        self.retired = session.install(&mut self.canvas)?;
        Ok(())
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
        self.touch = None;
        self.paper.initialized = true;
        self.close_paper();
        self.deselect();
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
            let (size, style) = self
                .paper
                .default_page
                .unwrap_or((PageSize::A4, Default::default()));
            let mut paged = Canvas::from_paper(Some(size), style).expect("validated page template");
            paged.set_input_clock(self.clock);
            paged.fit_first_page(time, extent);
            Document::new(paged)
        });
        self.other = Some(self.activate(next));
        true
    }

    /// Install a decoded document or a recovered copy, replacing only its
    /// own kind. On failure the caller retains the untouched incoming canvas.
    /// On success take the displaced canvas in `incoming` and the returned
    /// journal back to the worker. Hosts serialize this with saves and writes.
    pub fn install(&mut self, incoming: &mut Canvas) -> Result<Journal, &'static str> {
        if self.canvas().has_contact() || self.transforming() || incoming.has_contact() {
            return Err("请先抬笔或结束拖动，再打开文档。");
        }
        incoming.set_input_clock(self.clock);
        let old = self.activate(Document::new(std::mem::take(incoming)));
        let displaced = if old.canvas.layout().is_paged() == self.canvas().layout().is_paged() {
            Some(old)
        } else {
            self.other.replace(old)
        };
        self.cursor = None;
        if let Some(document) = displaced {
            *incoming = document.canvas;
            Ok(document.journal)
        } else {
            Ok(Journal::default())
        }
    }

    pub fn snapshot(&mut self, paged: bool) -> std::io::Result<Snapshot> {
        if self.canvas().layout().is_paged() == paged && self.transforming() {
            return Err(std::io::Error::other("请先结束选区变换，再保存文档。"));
        }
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
