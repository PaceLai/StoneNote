//! Document units equal DIPs at 100%. All view changes are timestamped in the
//! same monotonic clock as samples, including changes between two history rows.
mod document;
mod viewport;
pub use document::Stroke;
pub use stonenote_ink::{Point, RawSample};
pub use viewport::View;
#[derive(Default)]
pub struct Canvas {
    pub view: View,
    views: Vec<(u64, View)>,
    pub strokes: Vec<Stroke>,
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
    pub fn cancel(&mut self) {
        self.active = None;
        self.pan = None;
    }
    pub fn end(&mut self, id: u64) {
        if self.active == Some(id) {
            self.active = None
        }
        if self.pan.is_some_and(|p| p.0 == id) {
            self.pan = None
        }
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn contact(&mut self, id: u64, time: u64, p: Point, pressure: Option<f64>, pan: bool) {
        if pan {
            self.active = None;
            if let Some((old, last)) = self.pan
                && old == id
            {
                for i in 0..2 {
                    self.view.origin[i] += (last[i] - p[i]) / self.view.zoom;
                }
                self.changed(time);
            }
            self.pan = Some((id, p));
            return;
        }
        self.pan = None;
        let pos = self.at(time).world(p);
        if self.active != Some(id) {
            self.strokes.push(Stroke::new(pos));
            self.active = Some(id)
        }
        self.strokes.last_mut().unwrap().push(RawSample {
            pos,

            time,
            pressure,
        });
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
        assert_eq!(c.strokes.len(), 1);
        assert_eq!(c.strokes[0].samples()[1].pos, [12., 20.]);
        assert_eq!(c.strokes[0].samples()[2].pos, [12., 20.]);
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
        assert_eq!(c.strokes.len(), 2);
        assert_eq!(c.strokes[0].samples().len(), 2);
        assert!(c.strokes[0].samples()[0].pressure < c.strokes[0].samples()[1].pressure);
        assert_eq!(c.strokes[1].samples().len(), 1);
    }
    #[test]
    fn distant_pan_and_cull() {
        let mut c = Canvas::default();
        c.contact(1, 1, [5.; 2], None, false);
        c.contact(1, 2, [0.; 2], None, true);
        c.contact(1, 3, [-1e10; 2], None, true);
        c.zoom(4, [50.; 2], 64.);
        c.contact(1, 5, [50.125; 2], None, false);
        assert!(!c.strokes[0].visible(c.view, [100.; 2], 6.3));
        assert!(c.strokes[1].visible(c.view, [100.; 2], 6.3));
        assert_eq!(c.view.screen(c.strokes[1].samples()[0].pos), [50.125; 2]);
        c.clear();
        assert!(c.strokes.is_empty());
    }
}
