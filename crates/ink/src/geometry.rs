use crate::{BrushPoint, Point};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Geometry {
    Projected,
    #[default]
    Tangent,
}

/// Common input for the envelope algorithms. Radii are document units.
/// Conversion to local coordinates happens in f64 before narrowing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub start: BrushPoint,
    pub end: BrushPoint,
}
impl Segment {
    /// Unit external tangent in a frame whose X axis joins the centres.
    /// Its perpendicular is the common outward radius direction. If one
    /// disc contains the other, the envelope is simply the larger disc.
    pub fn external_tangent(self) -> Option<[f32; 2]> {
        let [x, y] = self.start.pos;
        let length = (self.end.pos[0] - x).hypot(self.end.pos[1] - y);
        let change = 0.5 * (f64::from(self.end.width) - f64::from(self.start.width));
        if length <= change.abs() {
            return None;
        }
        let run = ((length - change) * (length + change)).sqrt();
        Some([(run / length) as f32, (change / length) as f32])
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    fn segment(dx: f64, dy: f64, a: f32, b: f32) -> Segment {
        Segment {
            start: BrushPoint {
                pos: [0., 0.],
                width: 2. * a,
            },
            end: BrushPoint {
                pos: [dx, dy],
                width: 2. * b,
            },
        }
    }
    #[test]
    fn containment_and_repeated_points_have_no_spurious_tangent() {
        for s in [
            segment(0., 0., 1., 1.),
            segment(0., 0., 1., 3.),
            segment(2., 0., 3., 1.),
            segment(1.9, 0., 1., 3.),
        ] {
            assert!(s.external_tangent().is_none());
        }
        let [x, y] = segment(2.000001, 0., 1., 3.).external_tangent().unwrap();
        assert!(x > 0. && y.is_finite());
    }
    #[test]
    fn common_tangent_touches_both_circles_in_either_direction() {
        for (a, b) in [(1., 4.), (4., 1.), (2., 2.)] {
            let [tx, ty] = segment(3., 4., a, b).external_tangent().unwrap();
            let normal = [-ty, tx];
            assert!((tx * tx + ty * ty - 1.).abs() < 1e-6);
            // Both contact points have identical projection on the normal.
            let first = [a * normal[0], a * normal[1]];
            let last = [5. + b * normal[0], b * normal[1]];
            let difference = (last[0] - first[0]) * normal[0] + (last[1] - first[1]) * normal[1];
            assert!(difference.abs() < 1e-6);
        }
    }
}
