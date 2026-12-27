use crate::{BrushPoint, Point};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Geometry {
    #[default]
    Projected,
}

/// Common input for the envelope algorithms. Radii are document units.
/// Conversion to local coordinates happens in f64 before narrowing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub start: BrushPoint,
    pub end: BrushPoint,
}
impl Segment {
    pub fn local_discs(self, origin: Point) -> [[f32; 3]; 2] {
        [self.start, self.end].map(|p| {
            [
                (p.pos[0] - origin[0]) as f32,
                (p.pos[1] - origin[1]) as f32,
                p.width * 0.5,
            ]
        })
    }
}
