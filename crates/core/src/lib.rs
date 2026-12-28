//! Document units equal DIPs at 100%. All view changes are timestamped in the
//! same monotonic clock as samples, including changes between two history rows.
mod document;
mod history;
mod viewport;
pub use document::{Stroke, StrokeId};
use stonenote_ink::{Brush, Geometry, Pressure, Sweep};
pub use stonenote_ink::{Point, RawSample};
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

#[derive(Default)]
pub struct Canvas {
    pub view: View,
    views: Vec<(u64, View)>,
    document: document::Document,
    tool: Tool,
    pen_style: StrokeStyle,
    pressure: Pressure,
    geometry: Geometry,
    last_erase: Option<(Point, View)>,
    suppressed: Option<u64>,
    active: Option<u64>,
    pan: Option<(u64, Point)>,
}
impl Canvas {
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
        let w = self.view.world(anchor);
        self.view.zoom = level.clamp(0.05, 64.);
        self.view.origin = std::array::from_fn(|i| w[i] - anchor[i] / self.view.zoom);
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

    /// Changing the pen affects only the next stroke, even during contact.
    pub fn set_pen_style(&mut self, style: StrokeStyle) {
        self.pen_style = style;
    }
    pub fn pen_style(&self) -> StrokeStyle {
        self.pen_style
    }

    /// Global experiments shared by hit testing and rendering.
    pub fn set_algorithms(&mut self, pressure: Pressure, geometry: Geometry) {
        self.pressure = pressure;
        self.geometry = geometry;
    }
    pub fn pressure(&self) -> Pressure {
        self.pressure
    }
    pub fn geometry(&self) -> Geometry {
        self.geometry
    }

    fn finish_contact(&mut self) {
        self.active = None;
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
    pub fn strokes(&self) -> &[Stroke] {
        self.document.strokes()
    }
    /// Only a contact with the pen can still extend the last stroke.
    pub fn completed_count(&self) -> usize {
        self.strokes().len() - usize::from(self.active.is_some() && self.tool == Tool::Pen)
    }
    /// Document-local revision of non-append edits, including undo/redo.
    pub fn edit_revision(&self) -> u64 {
        self.document.edit_revision()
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
    pub fn clear(&mut self) -> bool {
        self.finish_for_edit();
        self.document.clear()
    }
    /// One history step. An empty or unchanged selection never interrupts writing.
    pub fn recolor(&mut self, ids: &[StrokeId], rgb: [u8; 3]) -> bool {
        if !self.document.recolor(ids, rgb) {
            return false;
        }
        self.finish_for_edit();
        true
    }
    pub fn undo(&mut self) -> bool {
        self.finish_for_edit();
        self.document.undo()
    }
    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.finish_for_edit();
        self.document.redo()
    }
    pub fn contact(
        &mut self,
        id: u64,
        time: u64,
        p: Point,
        pressure: Option<f64>,
        pan: bool,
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
        let pos = view.world(p);
        let begin = self.active != Some(id);
        if begin {
            self.finish_contact();
        }
        self.active = Some(id);
        if let Some(diameter_dip) = self.tool.eraser_diameter() {
            // A camera jump must not create an eraser path across the page.
            let start = self
                .last_erase
                .filter(|(_, previous)| *previous == view)
                .map_or(pos, |(point, _)| point);
            self.last_erase = Some((pos, view));
            let sweep = Sweep {
                start,
                end: pos,
                radius: f64::from(diameter_dip) * 0.5 / view.zoom,
            };
            if matches!(self.tool, Tool::AreaEraser { .. }) {
                self.document.cut(sweep, self.pressure, self.geometry);
            } else {
                self.document.erase(sweep, self.pressure, self.geometry);
            }
            return None;
        }
        if begin {
            self.document.begin_stroke(pos, self.pen_style);
        }
        Some(self.document.write(RawSample {
            pos,
            time,
            pressure,
        }))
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
