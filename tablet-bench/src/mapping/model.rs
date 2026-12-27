use crate::{input::probe::Rects, sample::PenSample};
use std::collections::VecDeque;
pub type Point = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub scale: Point,
    pub offset: Point,
}
impl Transform {
    pub fn apply(self, p: Point) -> Point {
        std::array::from_fn(|i| self.scale[i] * p[i] + self.offset[i])
    }
    fn between(a: [i32; 4], b: [i32; 4]) -> Option<Self> {
        let mut scale = [0.; 2];
        let mut offset = [0.; 2];
        for i in 0..2 {
            let span = a[i + 2] as f64 - a[i] as f64;
            if span == 0. || b[i + 2] == b[i] {
                return None;
            }
            scale[i] = (b[i + 2] as f64 - b[i] as f64) / span;
            offset[i] = b[i] as f64 - scale[i] * a[i] as f64;
        }
        Some(Self { scale, offset })
    }
}

pub fn coords(s: &PenSample) -> [Option<Point>; 2] {
    let pair = |x: Option<i32>, y: Option<i32>| Some([x? as f64, y? as f64]);
    [pair(s.x, s.y), pair(s.himetric_x, s.himetric_y)]
}
pub fn pixel(s: &PenSample) -> Point {
    // Both are populated by the Pointer Raw reader, even for hover.
    [s.pixel_x.unwrap() as f64, s.pixel_y.unwrap() as f64]
}
pub fn hid_bounds(s: &PenSample) -> Option<[i32; 4]> {
    Some([s.x_min?, s.y_min?, s.x_max?, s.y_max?])
}
pub fn system(s: &PenSample, r: Option<Rects>) -> [Option<Point>; 2] {
    let Some(r) = r else { return [None, None] };
    let src = [hid_bounds(s), Some(r.device)];
    let points = coords(s);
    std::array::from_fn(|i| Some(Transform::between(src[i]?, r.display)?.apply(points[i]?)))
}
pub fn error(p: Point, reference: Point) -> f64 {
    (p[0] - reference[0]).abs().max((p[1] - reference[1]).abs())
}

// Central moments avoid cancellation with small motions on large desktops.
#[derive(Default)]
pub struct Fit {
    n: usize,
    mean_x: Point,
    mean_y: Point,
    xx: Point,
    xy: Point,
    lo: Point,
    hi: Point,
}
impl Fit {
    pub fn add(&mut self, x: Point, y: Point) {
        self.n += 1;
        if self.n == 1 {
            self.lo = y;
            self.hi = y;
        }
        for i in 0..2 {
            self.lo[i] = self.lo[i].min(y[i]);
            self.hi[i] = self.hi[i].max(y[i]);
            let dx = x[i] - self.mean_x[i];
            self.mean_x[i] += dx / self.n as f64;
            self.mean_y[i] += (y[i] - self.mean_y[i]) / self.n as f64;
            self.xx[i] += dx * (x[i] - self.mean_x[i]);
            self.xy[i] += dx * (y[i] - self.mean_y[i]);
        }
    }
    pub fn transform(&self) -> Option<Transform> {
        if self.n < 24 || (0..2).any(|i| self.xx[i] <= 0. || self.hi[i] - self.lo[i] < 16.) {
            return None;
        }
        let scale = std::array::from_fn(|i| self.xy[i] / self.xx[i]);
        let offset = std::array::from_fn(|i| self.mean_y[i] - scale[i] * self.mean_x[i]);
        Some(Transform { scale, offset })
    }
}

// No stage, pressure or vendor input. Predict before observing the current
// pixel. Include hover so transitions are not hidden by a manual reset.
#[derive(Default)]
pub struct Rolling(VecDeque<(Point, Point)>);
impl Rolling {
    pub fn observe(&mut self, x: Option<Point>, y: Point) -> Option<Point> {
        let Some(p) = x else {
            self.0.clear();
            return None;
        };
        let mut fit = Fit::default();
        for &(a, b) in &self.0 {
            fit.add(a, b)
        }
        let predicted = fit.transform().map(|m| m.apply(p));
        if self.0.len() == 128 {
            self.0.pop_front();
        }
        self.0.push_back((p, y));
        predicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonzero_hid_min_and_negative_display_origin() {
        let s = PenSample {
            x: Some(500),
            y: Some(250),
            x_min: Some(-500),
            x_max: Some(1500),
            y_min: Some(100),
            y_max: Some(400),
            himetric_x: Some(0),
            himetric_y: Some(500),
            ..Default::default()
        };
        let rects = Rects {
            device: [-100, -500, 100, 1500],
            display: [-800, 100, -160, 460],
        };
        assert_eq!(system(&s, Some(rects)), [Some([-480., 280.]); 2]);
        assert_eq!(system(&s, None), [None; 2]);
    }
    #[test]
    fn no_lookahead_or_fit_on_one_axis() {
        let mut f = Fit::default();
        for i in 0..100 {
            f.add([i as f64, 1.], [i as f64, 100.]);
        }
        assert!(f.transform().is_none());
        let mut r = Rolling::default();
        for i in 0..128 {
            let x = [i as f64; 2];
            r.observe(Some(x), x);
        }
        let shifted = r.observe(Some([0.; 2]), [500.; 2]).unwrap();
        assert_eq!(shifted, [0.; 2]);
        for i in 1..128 {
            r.observe(Some([i as f64; 2]), [500. + i as f64; 2]);
        }
        assert_eq!(r.observe(Some([0.; 2]), [500.; 2]), Some([500.; 2]));
    }
}
