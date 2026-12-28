use crate::{BrushPoint, Geometry, Pipeline, Point, RawSample, Segment, Sweep};

/// Closed interval in the original sample sequence. Integer positions are
/// device samples, fractional positions are cuts on the joining segment.
/// Always evaluate against the source, even after many successive cuts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    start: f64,
    end: f64,
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn interpolate(s: Segment, t: f64) -> BrushPoint {
    let a = f64::from(s.start.width);
    let b = f64::from(s.end.width);
    BrushPoint {
        pos: lerp(s.start.pos, s.end.pos, t),
        width: (a + (b - a) * t) as f32,
    }
}

impl Span {
    /// Restore a closed interval only after validating it against its source.
    pub fn checked(len: usize, start: f64, end: f64) -> Option<Self> {
        (len > 0
            && start >= 0.
            && end <= (len - 1) as f64
            && (start < end || (len == 1 && start == end)))
            .then_some(Self { start, end })
    }

    pub fn interval(self) -> [f64; 2] {
        [self.start, self.end]
    }

    pub fn whole(raw: &[RawSample]) -> Self {
        Self {
            start: 0.,
            end: (raw.len() - 1) as f64,
        }
    }

    pub fn samples(self, raw: &[RawSample]) -> &[RawSample] {
        &raw[self.start.ceil() as usize..self.end as usize + 1]
    }

    pub fn point_count(self) -> usize {
        self.end.ceil() as usize - self.start as usize + 1
    }

    fn position(raw: &[RawSample], t: f64) -> Point {
        let i = t as usize;
        if t.fract() == 0. {
            raw[i].pos
        } else {
            lerp(raw[i].pos, raw[i + 1].pos, t.fract())
        }
    }

    pub fn origin(self, raw: &[RawSample]) -> Point {
        Self::position(raw, self.start)
    }

    pub fn bounds(self, raw: &[RawSample]) -> (Point, Point) {
        let mut min = self.origin(raw);
        let mut max = min;
        for p in self
            .samples(raw)
            .iter()
            .map(|s| s.pos)
            .chain([Self::position(raw, self.end)])
        {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        (min, max)
    }

    fn support(self, raw: &[RawSample]) -> &[RawSample] {
        &raw[self.start as usize..=self.end.ceil() as usize]
    }

    // The first segment represents a tap, the next joins points 0 and 1.
    fn clip(self, raw: &[RawSample], ink: Pipeline, i: usize, s: Segment) -> Segment {
        let mut clipped = s;
        if i <= 1 && self.start.fract() != 0. {
            let first = if i == 0 {
                Segment {
                    start: s.start,
                    end: ink.point(&raw[1]),
                }
            } else {
                s
            };
            clipped.start = interpolate(first, self.start.fract());
            if i == 0 {
                clipped.end = clipped.start;
            }
        }
        if i + 1 == raw.len() && self.end.fract() != 0. {
            clipped.end = interpolate(s, self.end.fract());
        }
        clipped
    }

    pub fn segments(
        self,
        raw: &[RawSample],
        ink: Pipeline,
        first: usize,
    ) -> impl Iterator<Item = Segment> + '_ {
        let raw = self.support(raw);
        ink.segments(raw, first)
            .enumerate()
            .map(move |(i, s)| self.clip(raw, ink, first + i, s))
    }

    /// None means unchanged. Some(empty) removes the entire stroke.
    /// Emit the complement of the union in a single ordered pass. No
    /// minimum length: a survivor may lie between two adjacent samples.
    pub fn remaining(
        self,
        raw: &[RawSample],
        ink: Pipeline,
        geometry: Geometry,
        sweep: Sweep,
    ) -> Option<Vec<Self>> {
        let raw = self.support(raw);
        if raw.len() == 1 {
            let p = ink.point(&raw[0]);
            return sweep
                .hits(Segment { start: p, end: p }, geometry)
                .then(Vec::new);
        }
        let mut keep = Vec::new();
        let mut next = self.start;
        for (i, s) in ink.segments(raw, 1).enumerate() {
            let pad = f64::from(s.start.width.max(s.end.width)) * 0.5;
            let a = s.start.pos;
            let b = s.end.pos;
            if !sweep.overlaps_bounds(
                [a[0].min(b[0]), a[1].min(b[1])],
                [a[0].max(b[0]), a[1].max(b[1])],
                pad,
            ) {
                continue;
            }
            // Projected joins can be narrower than the disc envelope.
            // Require contact with the visible contour before cutting.
            if geometry == Geometry::Projected
                && !sweep.hits(self.clip(raw, ink, i + 1, s), geometry)
            {
                continue;
            }
            let Some((lo, hi)) = sweep.interval(s) else {
                continue;
            };
            let base = (self.start as usize + i) as f64;
            let lo = (base + lo).max(self.start);
            let hi = (base + hi).min(self.end);
            if hi <= lo {
                continue;
            }
            if next < lo {
                keep.push(Self {
                    start: next,
                    end: lo,
                });
            }
            next = hi;
        }
        if next == self.start {
            return None;
        }
        if next < self.end {
            keep.push(Self {
                start: next,
                end: self.end,
            });
        }
        Some(keep)
    }
}
