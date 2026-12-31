//! Document units equal DIPs at 100%. All view changes are timestamped in the
//! same monotonic clock as samples, including changes between two history rows.
mod content;
mod document;
mod elements;
mod history;
pub use elements::{
    Element, ElementEdit, ElementPreview, Fragment, Group, GroupId, rotation_handle,
};
mod layout;
pub mod media;
mod pages;
mod pointer;
pub use pointer::PointerAppearance;
pub mod paper;
pub mod storage;
mod stroke;
mod viewport;
pub use layout::{Layout, PageRect, PageSize};
pub use pages::PageFit;
use stonenote_ink::{Brush, Geometry, Pressure, PressureFilter, Sweep};
pub use stonenote_ink::{Point, RawSample, Transform};
pub use stroke::{Stroke, StrokeId};
pub use viewport::View;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
}

/// Concrete, unpremultiplied channels. No palette or renderer references.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    pub brush: Brush,
    pub rgb: [u8; 3],
    pub opacity: u8,
    pub blend: BlendMode,
}
impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            brush: Brush::default(),
            rgb: [23, 28, 36],
            opacity: 255,
            blend: BlendMode::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Pen,
    StrokeEraser {
        diameter_dip: u16,
    },
    AreaEraser {
        diameter_dip: u16,
    },
}
impl Tool {
    pub fn eraser_diameter(self) -> Option<u16> {
        match self {
            Self::Pen => None,
            Self::StrokeEraser { diameter_dip } | Self::AreaEraser { diameter_dip } => {
                Some(diameter_dip)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Appearance {
    nonlinear: bool,
    gamma: f64,
    geometry: Geometry,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            nonlinear: false,
            gamma: 1.6,
            geometry: Geometry::Tangent,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InkPhase {
    Waiting,
    Writing,
    Gap,
}

struct PenContact {
    style: StrokeStyle,
    hz: u64,
    filter: PressureFilter,
    phase: InkPhase,
}

#[derive(Default)]
pub struct Canvas {
    pub view: View,
    paper_draft: Option<(paper::PaperScope, paper::PaperStyle)>,
    paper_revision: u64,
    views: Vec<(u64, View)>,
    document: document::Document,
    // Latched at contact start. A growing stroke needs no page search.
    target: usize,
    page_origin: Point,
    tool: Tool,
    temporary_tool: Option<Tool>,
    pen_style: StrokeStyle,
    clock: Option<std::num::NonZeroU64>,
    saved: storage::SavePoint,
    unfiled_recovery: bool,
    appearance: Appearance,
    last_erase: Option<(Point, View)>,
    suppressed: Option<u64>,
    active: Option<u64>,
    pen: Option<PenContact>,
    pan: Option<(u64, Point)>,
}
impl Canvas {
    pub fn paged(sizes: &[PageSize]) -> Option<Self> {
        Some(Self {
            document: document::Document::paged(sizes)?,
            ..Default::default()
        })
    }
    pub fn layout(&self) -> &Layout {
        &self.document.layout
    }

    /// Open with the first sheet centered, without enlarging small sheets.
    pub fn fit_first_page(&mut self, time: u64, extent: Point) {
        let Some(page) = self.document.layout.page(0) else {
            return;
        };
        let zoom = ((extent[0] - 48.) / page.size[0]).clamp(0.05, 1.);
        self.view = View {
            // Match KeepZoom after a page jump, including tall portrait viewports.
            origin: [
                (page.size[0] - extent[0] / zoom) / 2.,
                ((page.size[1] - extent[1] / zoom) / 2.).min(-24. / zoom),
            ],
            zoom,
        };
        self.changed(time);
    }
    fn changed(&mut self, t: u64) {
        self.views.push((t, self.view));
    }
    pub fn at(&self, time: u64) -> View {
        self.views
            .iter()
            .rev()
            .find(|(t, _)| *t <= time)
            .map(|(_, v)| *v)
            .unwrap_or_default()
    }
    pub fn zoom(&mut self, t: u64, anchor: Point, level: f64) {
        self.transform_view(t, anchor, anchor, level);
    }
    /// Keep the document point under a moving gesture centroid fixed to it.
    pub fn transform_view(&mut self, t: u64, from: Point, to: Point, level: f64) {
        let w = self.view.world(from);
        self.view.zoom = level.clamp(0.05, 64.);
        self.view.origin = std::array::from_fn(|i| w[i] - to[i] / self.view.zoom);
        self.changed(t)
    }
    pub fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.finish_for_edit();
            self.tool = tool;
        }
    }
    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// The selection stays stable while a pointer temporarily overrides it.
    pub fn effective_tool(&self) -> Tool {
        self.temporary_tool.unwrap_or(self.tool)
    }

    pub fn set_temporary_tool(&mut self, tool: Option<Tool>) {
        if self.temporary_tool != tool {
            self.finish_for_edit();
            self.temporary_tool = tool;
        }
    }

    /// Changing the pen affects only the next stroke, even during contact.
    pub fn set_pen_style(&mut self, style: StrokeStyle) {
        self.pen_style = style;
    }
    pub fn pen_style(&self) -> StrokeStyle {
        self.pen_style
    }

    /// Native ticks per second, latched on the next pen down. Default: nanoseconds.
    pub fn set_input_clock(&mut self, hz: std::num::NonZeroU64) {
        self.clock = Some(hz);
    }

    /// Document appearance shared by hit testing and rendering.
    pub fn set_algorithms(&mut self, pressure: Pressure, geometry: Geometry) {
        self.appearance.nonlinear = matches!(pressure, Pressure::Gamma(_));
        if let Pressure::Gamma(gamma) = pressure {
            self.appearance.gamma = gamma;
        }
        self.appearance.geometry = geometry;
    }
    pub fn pressure(&self) -> Pressure {
        if self.appearance.nonlinear {
            Pressure::Gamma(self.appearance.gamma)
        } else {
            Pressure::Linear
        }
    }
    pub fn gamma(&self) -> f64 {
        self.appearance.gamma
    }
    /// Retain the exponent even when the pressure curve is linear.
    pub fn set_gamma(&mut self, gamma: f64) {
        self.appearance.gamma = gamma;
    }
    pub fn geometry(&self) -> Geometry {
        self.appearance.geometry
    }

    fn finish_contact(&mut self) {
        self.active = None;
        self.pen = None;
        self.last_erase = None;
        self.document.finish();
    }
    pub fn cancel(&mut self) {
        self.finish_contact();
        self.suppressed = None;
        self.pan = None;
    }
    pub fn is_erasing(&self, id: u64) -> bool {
        self.active == Some(id) && self.last_erase.is_some()
    }
    pub fn end(&mut self, id: u64) {
        if self.suppressed == Some(id) {
            self.suppressed = None;
        }
        if self.active == Some(id) {
            self.finish_contact();
        }
        if self.pan.is_some_and(|p| p.0 == id) {
            self.pan = None
        }
    }
    /// Ink in the current editing target. Use strokes_on for rendering.
    pub fn strokes(&self) -> &[Stroke] {
        self.strokes_on(self.target)
    }
    pub fn strokes_on(&self, page: usize) -> &[Stroke] {
        self.document.strokes(page)
    }
    pub fn stroke_count(&self) -> usize {
        self.document.count()
    }
    pub fn has_contact(&self) -> bool {
        self.active.is_some() || self.pan.is_some() || self.suppressed.is_some()
    }
    pub fn writing_page(&self) -> Option<usize> {
        self.pen
            .as_ref()
            .is_some_and(|p| p.phase == InkPhase::Writing)
            .then_some(self.target)
    }
    /// Document-local revision of non-append edits, including undo/redo.
    pub fn edit_revision(&self) -> u64 {
        self.document.edit_revision()
    }
    /// A single free-object edit since this document revision leaves the
    /// completed ink prefix intact. Skipped edits require a full refresh.
    pub fn object_edit_since(&self, revision: u64) -> Option<media::ObjectId> {
        if revision.checked_add(1)? != self.edit_revision() {
            return None;
        }
        self.document.last_object()
    }
    pub fn can_undo(&self) -> bool {
        self.document.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.document.can_redo()
    }

    // An edit while the pen is down ends that stroke. Remaining contact
    // packets must not create a new stroke and invalidate redo before pen-up.
    fn finish_for_edit(&mut self) {
        if let Some(id) = self.active {
            self.finish_contact();
            self.suppressed = Some(id);
        }
    }
    /// The UI supplies the center of the visible canvas in DIPs.
    pub fn clear_at(&mut self, center: Point) -> bool {
        self.finish_for_edit();
        let page = self.document.layout.nearest(self.view.world(center)[1]);
        if let Some(rect) = self.document.layout.page(page) {
            let local = rect.local_view(self.view);
            let bottom = local.world(center.map(|x| 2. * x));
            if (0..2).any(|axis| bottom[axis] <= 0. || local.origin[axis] >= rect.size[axis]) {
                return false;
            }
        }
        self.target = page;
        self.document.clear(self.target)
    }
    pub fn clear(&mut self) -> bool {
        self.finish_for_edit();
        self.document.clear(self.target)
    }
    /// One history step. An empty or unchanged selection never interrupts writing.
    pub fn recolor(&mut self, ids: &[StrokeId], rgb: [u8; 3]) -> bool {
        if self
            .groups(self.target)
            .is_some_and(|groups| !groups.is_empty())
        {
            let elements: Vec<_> = ids.iter().copied().map(Element::Ink).collect();
            return self.edit_elements(self.target, &elements, ElementEdit::Recolor(rgb));
        }
        if !self.document.recolor(self.target, ids, rgb) {
            return false;
        }
        self.finish_for_edit();
        true
    }
    pub fn undo(&mut self) -> bool {
        self.finish_for_edit();
        self.document.replay(false, &mut self.target)
    }
    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.finish_for_edit();
        self.document.replay(true, &mut self.target)
    }
    pub fn contact(
        &mut self,
        id: u64,
        time: u64,
        p: Point,
        pressure: Option<f64>,
        pan: bool,
    ) -> Option<StrokeId> {
        self.contact_with_filter(id, time, p, pressure, pan, PressureFilter::default())
    }
    pub fn contact_with_filter(
        &mut self,
        id: u64,
        time: u64,
        p: Point,
        mut pressure: Option<f64>,
        pan: bool,
        filter: PressureFilter,
    ) -> Option<StrokeId> {
        if self.suppressed == Some(id) {
            return None;
        }
        if pan {
            self.finish_contact();
            if let Some((old, last)) = self.pan
                && old == id
            {
                for i in 0..2 {
                    self.view.origin[i] += (last[i] - p[i]) / self.view.zoom;
                }
                self.changed(time);
            }
            self.pan = Some((id, p));
            return None;
        }
        self.pan = None;
        let view = self.at(time);
        let world = view.world(p);
        let begin = self.active != Some(id);
        if begin {
            self.finish_contact();
            let Some(page) = self.document.layout.hit(world) else {
                // Starting in a gap cannot begin a stroke halfway through a drag.
                self.suppressed = Some(id);
                return None;
            };
            self.target = page;
            self.page_origin = self
                .document
                .layout
                .page(page)
                .map_or([0.; 2], |p| p.origin);
            self.active = Some(id);
        }
        if let Some(diameter_dip) = self.effective_tool().eraser_diameter() {
            // Sweep in world space, even across gaps that contain no samples.
            // A camera jump must not erase the distance between views.
            let start = self
                .last_erase
                .filter(|(_, previous)| *previous == view)
                .map_or(world, |(point, _)| point);
            self.last_erase = Some((world, view));
            let sweep = Sweep {
                start,
                end: world,
                radius: f64::from(diameter_dip) * 0.5 / view.zoom,
            };
            self.document.erase(
                sweep,
                self.pressure(),
                self.geometry(),
                matches!(self.effective_tool(), Tool::AreaEraser { .. }),
            );
            return None;
        }
        let pos = [
            world[0] - self.page_origin[0],
            world[1] - self.page_origin[1],
        ];
        if begin {
            self.pen = Some(PenContact {
                style: self.pen_style,
                hz: self.clock.map_or(1_000_000_000, |v| v.get()),
                filter,
                phase: InkPhase::Waiting,
            });
        }
        let pen = self.pen.as_mut().expect("active writing contact");
        if matches!(pen.style.brush, Brush::PressurePen { .. })
            && !pen.filter.accepts(&mut pressure)
        {
            if pen.phase == InkPhase::Writing {
                pen.phase = InkPhase::Gap;
            }
            return None;
        }
        if pen.phase != InkPhase::Writing {
            self.document.begin_stroke(
                self.target,
                pos,
                pen.style,
                pen.hz,
                pen.phase == InkPhase::Gap,
            );
            pen.phase = InkPhase::Writing;
        }
        Some(self.document.write(
            self.target,
            RawSample {
                pos,
                time,
                pressure,
            },
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_across_zoom_and_live_contact() {
        let mut c = Canvas::default();
        c.contact(1, 1, [10., 20.], None, false);
        c.zoom(3, [10., 20.], 2.);
        c.contact(1, 2, [12., 20.], None, false);
        c.contact(1, 4, [14., 20.], None, false);
        assert_eq!(c.strokes().len(), 1);
        assert_eq!(c.strokes()[0].samples()[1].pos, [12., 20.]);
        assert_eq!(c.strokes()[0].samples()[2].pos, [12., 20.]);
        assert_eq!(c.view.world([10., 20.]), [10., 20.]);
    }
    #[test]
    fn taps_pressure_and_capture_loss() {
        let mut c = Canvas::default();
        for t in 0..2 {
            c.contact(1, t, [0., 0.], Some(t as f64), false);
        }
        c.cancel();
        c.contact(1, 3, [3., 4.], None, false);
        assert_eq!(c.strokes().len(), 2);
        assert_eq!(c.strokes()[0].samples().len(), 2);
        assert!(c.strokes()[0].samples()[0].pressure < c.strokes()[0].samples()[1].pressure);
        assert_eq!(c.strokes()[1].samples().len(), 1);
    }
    #[test]
    fn distant_pan_and_cull() {
        let mut c = Canvas::default();
        c.contact(1, 1, [5.; 2], None, false);
        c.contact(1, 2, [0.; 2], None, true);
        c.contact(1, 3, [-1e10; 2], None, true);
        c.zoom(4, [50.; 2], 64.);
        c.contact(1, 5, [50.125; 2], None, false);
        assert!(!c.strokes()[0].visible(c.view, [100.; 2]));
        assert!(c.strokes()[1].visible(c.view, [100.; 2]));
        assert_eq!(c.view.screen(c.strokes()[1].samples()[0].pos), [50.125; 2]);
        c.clear();
        assert!(c.strokes().is_empty());
    }
}
