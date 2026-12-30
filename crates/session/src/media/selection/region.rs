//! Closed, even-odd lasso in page coordinates. Touching the edge is allowed.
use super::{Point, dot, sub};
fn cross([x, y]: Point, [a, b]: Point) -> f64 {
    x * b - y * a
}
fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

pub(super) struct Region<'a> {
    low: Point,
    high: Point,
    polygon: &'a [Point],
}
impl<'a> Region<'a> {
    pub fn new(points: &'a [Point], rectangle: bool, paper: Option<Point>) -> Option<Self> {
        let mut low = *points.first()?;
        let mut high = low;
        for p in points {
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        if let Some(size) = paper {
            for i in 0..2 {
                low[i] = low[i].max(0.);
                high[i] = high[i].min(size[i]);
            }
        }
        if (0..2).any(|i| high[i] <= low[i]) {
            return None;
        }
        if !rectangle {
            let dir = sub(*points.iter().find(|&&p| p != points[0])?, points[0]);
            if points.iter().all(|&p| cross(dir, sub(p, points[0])) == 0.) {
                return None;
            }
        }
        Some(Self {
            low,
            high,
            polygon: if rectangle { &[] } else { points },
        })
    }
    pub fn overlaps(&self, [a, b]: [Point; 2]) -> bool {
        (0..2).all(|i| a[i] <= self.high[i] && b[i] >= self.low[i])
    }
    // An entirely interior conservative box needs no per-sample polygon
    // checks. An intersecting edge box falls back to exact segment tests.
    pub fn covers(&self, [a, b]: [Point; 2]) -> bool {
        if (0..2).any(|i| a[i] < self.low[i] || b[i] > self.high[i]) {
            return false;
        }
        self.polygon.is_empty()
            || (self.contains(a)
                && edges(self.polygon)
                    .all(|(p, q)| (0..2).any(|i| p[i].max(q[i]) < a[i] || p[i].min(q[i]) > b[i])))
    }
    fn contains(&self, p: Point) -> bool {
        if (0..2).any(|i| p[i] < self.low[i] || p[i] > self.high[i]) {
            return false;
        }
        if self.polygon.is_empty() {
            return true;
        }
        let mut inside = false;
        for (a, b) in edges(self.polygon) {
            let d = sub(b, a);
            let q = sub(p, a);
            let side = cross(d, q);
            if side.abs() <= 1e-9 * (d[0].abs() + d[1].abs()) && dot(q, sub(p, b)) <= 0. {
                return true;
            }
            if (a[1] > p[1]) != (b[1] > p[1]) && (side > 0.) == (d[1] > 0.) {
                inside = !inside;
            }
        }
        inside
    }
    /// Between consecutive boundary intersections membership is constant.
    /// Test open intervals too: two inside endpoints can span a concave gap.
    pub fn segment(&self, a: Point, b: Point) -> bool {
        if !self.contains(a) {
            return false;
        }
        if a == b {
            return true;
        }
        if !self.contains(b) {
            return false;
        }
        if self.polygon.is_empty() {
            return true;
        }
        let d = sub(b, a);
        let mut splits = Vec::new();
        for (p, q) in edges(self.polygon) {
            let edge = sub(q, p);
            let denom = cross(d, edge);
            let v = sub(p, a);
            if denom == 0. {
                if cross(v, d) == 0. {
                    let t = dot(v, d) / dot(d, d);
                    if t > 0. && t < 1. {
                        splits.push(t);
                    }
                }
                continue;
            }
            let t = cross(v, edge) / denom;
            let u = cross(v, d) / denom;
            if t > 0. && t < 1. && (-1e-12..=1. + 1e-12).contains(&u) {
                splits.push(t);
            }
        }
        if splits.is_empty() {
            return self.contains([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]);
        }
        splits.sort_unstable_by(f64::total_cmp);
        let mut last = 0.;
        for t in splits.into_iter().chain([1.]) {
            let mid = (last + t) * 0.5;
            if t > last && !self.contains([a[0] + d[0] * mid, a[1] + d[1] * mid]) {
                return false;
            }
            last = t;
        }
        true
    }
    pub fn quad(&self, points: [Point; 4]) -> bool {
        edges(&points).all(|(a, b)| self.segment(a, b))
    }
}
