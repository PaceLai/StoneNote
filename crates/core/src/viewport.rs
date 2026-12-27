use crate::Point;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub origin: Point,
    pub zoom: f64,
}
impl Default for View {
    fn default() -> Self {
        Self {
            origin: [0.; 2],
            zoom: 1.,
        }
    }
}
impl View {
    pub fn world(self, p: Point) -> Point {
        std::array::from_fn(|i| self.origin[i] + p[i] / self.zoom)
    }
    pub fn screen(self, p: Point) -> Point {
        std::array::from_fn(|i| (p[i] - self.origin[i]) * self.zoom)
    }
}
