use crate::{Point, RawSample, View};
pub struct Stroke {
    points: Vec<RawSample>,
    min: Point,
    max: Point,
}
impl Stroke {
    pub(super) fn new(pos: Point) -> Self {
        Self {
            points: vec![],
            min: pos,
            max: pos,
        }
    }
    pub fn samples(&self) -> &[RawSample] {
        &self.points
    }
    pub(super) fn push(&mut self, ink: RawSample) {
        for i in 0..2 {
            self.min[i] = self.min[i].min(ink.pos[i]);
            self.max[i] = self.max[i].max(ink.pos[i]);
        }
        self.points.push(ink)
    }
    pub fn visible(&self, v: View, size: Point, max_radius: f64) -> bool {
        let pad = max_radius * v.zoom + 1.;
        let a = v.screen(self.min);
        let b = v.screen(self.max);
        (0..2).all(|i| a[i] <= size[i] + pad && b[i] >= -pad)
    }
}
