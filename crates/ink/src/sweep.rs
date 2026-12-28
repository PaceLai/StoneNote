use crate::{Geometry, Point, Segment};

/// A circular footprint swept along a straight path, in document units.
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub start: Point,
    pub end: Point,
    pub radius: f64,
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn near(p: Point, a: Point, b: Point, radius: f64) -> bool {
    let v = sub(b, a);
    let w = sub(p, a);
    let n = dot(v, v);
    let t = if n == 0. {
        0.
    } else {
        (dot(w, v) / n).clamp(0., 1.)
    };
    let d = [w[0] - t * v[0], w[1] - t * v[1]];
    dot(d, d) <= radius * radius
}

// Parallel and collinear overlaps are covered by the endpoint distance tests.
fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    let v = sub(b, a);
    let w = sub(d, c);
    let det = cross(v, w);
    if det == 0. {
        return false;
    }
    let u = sub(c, a);
    (0.0..=1.0).contains(&(cross(u, w) / det)) && (0.0..=1.0).contains(&(cross(u, v) / det))
}

impl Sweep {
    /// Parameter interval where the moving brush disc overlaps the eraser.
    /// Work relative to the sweep so distant world coordinates don't enter
    /// the root search. The radius varies linearly between *mapped* widths.
    pub(crate) fn interval(self, segment: Segment) -> Option<(f64, f64)> {
        let a = segment.start.pos;
        let b = segment.end.pos;
        let v = sub(b, a);
        let w = sub(self.end, self.start);
        let p = sub(a, self.start);
        let r = self.radius + 0.5 * f64::from(segment.start.width);
        let dr = 0.5 * (f64::from(segment.end.width) - f64::from(segment.start.width));
        let n = dot(w, w);
        let inside = |t: f64| {
            let x = [p[0] + t * v[0], p[1] + t * v[1]];
            let u = if n == 0. {
                0.
            } else {
                (dot(x, w) / n).clamp(0., 1.)
            };
            let d = [x[0] - u * w[0], x[1] - u * w[1]];
            let radius = r + t * dr;
            dot(d, d) < radius * radius
        };
        let left = inside(0.);
        let right = inside(1.);
        if left && right {
            return Some((0., 1.));
        }
        // Distance to a segment minus a linear radius is convex. When both
        // ends miss, find an interior witness without stepping along the
        // stroke. Squared distance minus squared radius is C1 and quadratic
        // on each of the two caps and the strip between them. Its negative
        // minimum must occur at a stationary point of one of these pieces.
        let witness = if left {
            0.
        } else if right {
            1.
        } else {
            let vertex = |x: Point, y: Point| {
                let k = dot(y, y) - dr * dr;
                if k <= 0. {
                    return None;
                }
                let t = (r * dr - dot(x, y)) / k;
                (t > 0. && t < 1. && inside(t)).then_some(t)
            };
            vertex(p, v).or_else(|| {
                if n == 0. {
                    return None;
                }
                let perpendicular = |x: Point| {
                    let u = dot(x, w) / n;
                    [x[0] - u * w[0], x[1] - u * w[1]]
                };
                vertex(sub(a, self.end), v).or_else(|| vertex(perpendicular(p), perpendicular(v)))
            })?
        };
        // Only boundary segments need refinement. Keep the outer bracket
        // so a second pass at the same position cannot shave off more ink.
        let boundary = |mut outside: f64| {
            let mut inner = witness;
            for _ in 0..54 {
                let mid = (outside + inner) * 0.5;
                if mid == inner || mid == outside {
                    break;
                }
                if inside(mid) {
                    inner = mid;
                } else {
                    outside = mid;
                }
            }
            outside
        };
        Some((
            if left { 0. } else { boundary(0.) },
            if right { 1. } else { boundary(1.) },
        ))
    }

    pub fn overlaps_bounds(self, min: Point, max: Point, padding: f64) -> bool {
        let r = self.radius + padding;
        (0..2).all(|i| {
            self.start[i].min(self.end[i]) <= max[i] + r
                && self.start[i].max(self.end[i]) >= min[i] - r
        })
    }

    /// Test the geometric contour before antialiasing. Both modes are a pair
    /// of discs joined by a trapezoid. Work near the stroke origin in f64.
    pub fn hits(self, segment: Segment, geometry: Geometry) -> bool {
        let a = segment.start.pos;
        let b = segment.end.pos;
        let r = self.radius;
        let ra = f64::from(segment.start.width) * 0.5;
        let rb = f64::from(segment.end.width) * 0.5;
        if near(a, self.start, self.end, ra + r) || near(b, self.start, self.end, rb + r) {
            return true;
        }
        let v = sub(b, a);
        let len = v[0].hypot(v[1]);
        let dr = rb - ra;
        if len <= dr.abs() {
            return false;
        }
        let axis = [v[0] / len, v[1] / len];
        let local = |p| {
            let offset = sub(p, a);
            [dot(offset, axis), cross(axis, offset)]
        };
        let p = local(self.start);
        let q = local(self.end);
        let slope = match geometry {
            Geometry::Tangent => dr / len,
            Geometry::Projected => 0.,
        };
        let height = (1. - slope * slope).sqrt();
        let x0 = -ra * slope;
        let x1 = len - rb * slope;
        let inside = |[x, y]: Point| {
            (x0..=x1).contains(&x)
                && y.abs() * (x1 - x0) <= height * (ra * (x1 - x) + rb * (x - x0))
        };
        if inside(p) || inside(q) {
            return true;
        }
        // End faces and the side endpoints lie inside the discs tested above.
        // A remaining contact is a side crossing or a sweep cap near a side.
        [height, -height].into_iter().any(|h| {
            let left = [x0, ra * h];
            let right = [x1, rb * h];
            near(p, left, right, r) || near(q, left, right, r) || crosses(p, q, left, right)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BrushPoint;

    fn tap(pos: Point, radius: f64) -> Sweep {
        Sweep {
            start: pos,
            end: pos,
            radius,
        }
    }

    #[test]
    fn fast_crossing_tangency_and_near_miss() {
        let ink = Segment {
            start: BrushPoint {
                pos: [-100., 0.],
                width: 6.,
            },
            end: BrushPoint {
                pos: [100., 0.],
                width: 6.,
            },
        };
        let crossing = Sweep {
            start: [0., -90.],
            end: [0., 90.],
            radius: 1.,
        };
        for mode in [Geometry::Projected, Geometry::Tangent] {
            assert!(crossing.hits(ink, mode));
            assert!(tap([0., 0.], 0.1).hits(ink, mode));
            assert!(tap([0., 4.], 1.).hits(ink, mode));
            assert!(!tap([0., 4.001], 1.).hits(ink, mode));
            assert!(tap([104., 0.], 1.).hits(ink, mode));
            assert!(!tap([104., 1.], 1.).hits(ink, mode));
        }
    }

    #[test]
    fn resolves_different_pressure_envelopes_in_both_directions() {
        let a = BrushPoint {
            pos: [0., 0.],
            width: 2.,
        };
        let b = BrushPoint {
            pos: [10., 0.],
            width: 14.,
        };
        for (start, end) in [(a, b), (b, a)] {
            let ink = Segment { start, end };
            // x=3: projected half width 2.8, tangent half width 3.5.
            let edge = tap([3., 3.3], 0.1);
            assert!(edge.hits(ink, Geometry::Tangent));
            assert!(!edge.hits(ink, Geometry::Projected));
        }
    }

    #[test]
    fn coincident_and_contained_discs_far_from_origin() {
        let x = 1e12;
        for dx in [0., 1.] {
            let ink = Segment {
                start: BrushPoint {
                    pos: [x + dx, x],
                    width: 1.,
                },
                end: BrushPoint {
                    pos: [x, x],
                    width: 6.,
                },
            };
            assert!(tap([x + 4., x], 1.).hits(ink, Geometry::Tangent));
            assert!(!tap([x + 4.125, x], 1.).hits(ink, Geometry::Tangent));
        }
    }

    #[test]
    fn intervals_agree_with_independent_disc_checks_along_variable_width_segments() {
        // Include fast crossings, nearly parallel paths, taps and both
        // pressure directions. Test the interval, not just hit/miss.
        let mut seed = 37u32;
        let mut coord = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed) / f64::from(u32::MAX) * 80. - 40.
        };
        for i in 0..1200 {
            let a = [coord(), coord()];
            let b = [coord(), coord()];
            let r0 = coord().abs() as f32 * 0.25;
            let r1 = coord().abs() as f32 * 0.25;
            let segment = Segment {
                start: BrushPoint {
                    pos: a,
                    width: 2. * r0,
                },
                end: BrushPoint {
                    pos: b,
                    width: 2. * r1,
                },
            };
            let start = [coord(), coord()];
            let end = if i % 3 == 0 {
                start
            } else {
                [coord(), coord()]
            };
            let sweep = Sweep {
                start,
                end,
                radius: 3.,
            };
            let interval = sweep.interval(segment);
            assert_eq!(interval.is_some(), sweep.hits(segment, Geometry::Tangent));
            for j in 0..=128 {
                let t = f64::from(j) / 128.;
                let p = std::array::from_fn(|axis| a[axis] * (1. - t) + b[axis] * t);
                let r = f64::from(r0) * (1. - t) + f64::from(r1) * t;
                assert_eq!(
                    interval.is_some_and(|(lo, hi)| (lo..=hi).contains(&t)),
                    near(p, start, end, r + sweep.radius)
                );
            }
        }
    }

    #[test]
    fn distant_parallel_sweep_cuts_both_caps_and_the_strip() {
        let x = 1e12;
        let s = Segment {
            start: BrushPoint {
                pos: [x, x],
                width: 4.,
            },
            end: BrushPoint {
                pos: [x + 100., x],
                width: 4.,
            },
        };
        for (a, b) in [(20., 70.), (70., 20.)] {
            let sweep = Sweep {
                start: [x + a, x + 3.],
                end: [x + b, x + 3.],
                radius: 3.,
            };
            let (lo, hi) = sweep.interval(s).unwrap();
            assert!((lo - 0.16).abs() < 1e-12 && (hi - 0.74).abs() < 1e-12);
        }
    }
}
