//! Session-only preview and target validation. Decoding happens off-thread.
mod insert;
mod selection;
use crate::Session;
pub use insert::Insertion;
pub(super) use selection::Selection;
pub use selection::{CutGuard, Destination, ObjectAction};
use std::sync::Arc;
use stonenote_core::{
    PageFit, Point,
    media::{ObjectId, PdfSheet, Placement, Resource, Source},
};

/// Layout IDs change on document replacement and page edits, but not on ink
/// input. An import that finishes during contact can be retried after pen-up.
#[derive(Clone, Copy)]
pub struct Target {
    layout: u64,
    page: usize,
}

#[derive(Clone, Copy)]
pub struct Preview {
    pub page: usize,
    pub id: ObjectId,
    pub placement: Placement,
}

impl Session {
    pub fn media_target(&self, page: usize) -> Option<Target> {
        self.canvas().media(page)?;
        Some(Target {
            layout: self.canvas().layout().id(),
            page,
        })
    }
    pub(crate) fn transforming(&self) -> bool {
        self.preview.is_some() || self.selection.drag.is_some()
    }
    fn accepts_media(&self, target: Target) -> bool {
        !self.paper.open()
            && !self.transforming()
            && self.canvas().layout().id() == target.layout
            && !self.canvas().has_contact()
    }
    pub fn insert_object(
        &mut self,
        target: Target,
        source: Source,
        placement: Placement,
    ) -> Option<ObjectId> {
        if !self.accepts_media(target) {
            return None;
        }
        let id = self
            .current
            .canvas
            .insert_object(target.page, source, placement)?;
        self.request_redraw();
        Some(id)
    }
    pub fn insert_pdf(
        &mut self,
        target: Target,
        after: bool,
        pdf: &Arc<Resource>,
        sheets: &[PdfSheet],
        time: u64,
        extent: Point,
    ) -> bool {
        if !self.accepts_media(target) {
            return false;
        }
        let at = target.page + usize::from(after);
        if !self.current.canvas.insert_pdf(at, pdf, sheets) {
            return false;
        }
        self.current
            .canvas
            .show_page(time, extent, at, PageFit::KeepZoom);
        self.deselect();
        self.anchor = None;
        self.request_redraw();
        true
    }
    pub fn remove_object(&mut self, target: Target, id: ObjectId) -> bool {
        let changed =
            self.accepts_media(target) && self.current.canvas.remove_object(target.page, id);
        if changed
            && self
                .selected_elements()
                .contains(&stonenote_core::Element::Object(id))
        {
            self.deselect();
        }
        self.redraw |= changed;
        changed
    }
    pub fn reorder_object(&mut self, target: Target, id: ObjectId, to: usize) -> bool {
        let changed =
            self.accepts_media(target) && self.current.canvas.reorder_object(target.page, id, to);
        self.redraw |= changed;
        changed
    }
    pub fn preview(&self) -> Option<Preview> {
        self.preview.or_else(|| self.single_drag_preview())
    }
    pub fn begin_preview(&mut self, target: Target, id: ObjectId) -> bool {
        if !self.accepts_media(target) {
            return false;
        }
        // The legacy preview moves only one object. Never detach a member.
        if self
            .canvas()
            .group_of(target.page, stonenote_core::Element::Object(id))
            .is_some()
        {
            return false;
        }
        let Some(object) = self
            .canvas()
            .media(target.page)
            .and_then(|m| m.objects().iter().find(|o| o.id() == id))
        else {
            return false;
        };
        self.preview = Some(Preview {
            page: target.page,
            id,
            placement: object.placement(),
        });
        self.request_redraw();
        true
    }
    pub fn update_preview(&mut self, placement: Placement) -> bool {
        let Some(preview) = self.preview.as_mut() else {
            return false;
        };
        if !placement.valid() || preview.placement == placement {
            return false;
        }
        preview.placement = placement;
        self.request_redraw();
        true
    }
    pub fn cancel_preview(&mut self) {
        self.cancel_lasso();
        self.redraw |= self.selection.drag.take().is_some();
        if self.preview.take().is_some() {
            self.request_redraw();
        }
    }
    pub fn commit_preview(&mut self) -> bool {
        self.selection.drag = None;
        let Some(preview) = self.preview.take() else {
            return false;
        };
        self.request_redraw();
        self.current
            .canvas
            .place_object(preview.page, preview.id, preview.placement)
    }
}
