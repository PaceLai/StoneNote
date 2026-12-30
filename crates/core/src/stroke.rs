use crate::{Point, RawSample, StrokeStyle, View};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use stonenote_ink::{Brush, Geometry, Pipeline, Pressure, Segment, Span, Sweep};

/// Process-local identity. Never reuse a discarded redo branch's cache key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StrokeId(u64);
impl StrokeId {
    fn next() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self(NEXT_ID.fetch_add(1, Ordering::Relaxed))
    }
}

// A writing stroke owns a plain Vec. The first cut or save promotes it to
// shared storage, without relocating the samples or copying the prefix.
enum Source {
    Owned(Vec<RawSample>),
    Shared(Arc<Vec<RawSample>>, Span),
}

pub struct Stroke {
    id: StrokeId,
    pub(super) style: StrokeStyle,
    pub(super) transform: crate::Transform,
    hz: u64,
    source: Source,
    min: Point,
    max: Point,
}
impl Stroke {
    pub(super) fn new(pos: Point, style: StrokeStyle, hz: u64) -> Self {
        Self {
            id: StrokeId::next(),
            transform: Default::default(),
            style,
            hz,
            source: Source::Owned(vec![]),
            min: pos,
            max: pos,
        }
    }
    pub fn ticks_per_second(&self) -> u64 {
        self.hz
    }

    pub(super) fn restore(
        style: StrokeStyle,
        hz: u64,
        raw: Arc<Vec<RawSample>>,
        span: Span,
    ) -> Self {
        let (min, max) = span.bounds(&raw);
        Self {
            id: StrokeId::next(),
            transform: Default::default(),
            style,
            hz,
            source: Source::Shared(raw, span),
            min,
            max,
        }
    }

    pub(super) fn duplicate(&self) -> Option<Self> {
        let Source::Shared(raw, span) = &self.source else {
            return None;
        };
        Some(Self {
            id: StrokeId::next(),
            source: Source::Shared(raw.clone(), *span),
            ..*self
        })
    }

    // Move the Vec header, never the samples. Called only for finished ink.
    pub(super) fn share(&mut self) -> (Arc<Vec<RawSample>>, Span) {
        if let Source::Owned(raw) = &mut self.source {
            let span = Span::whole(raw);
            self.source = Source::Shared(Arc::new(std::mem::take(raw)), span);
        }
        let Source::Shared(raw, span) = &self.source else {
            unreachable!()
        };
        (Arc::clone(raw), *span)
    }
    /// Recovery-only continuation of a complete, uniquely owned raw stroke.
    /// A clipped piece must never be extended with samples from another path.
    pub(super) fn extend_recovered(&mut self, prefix: usize, tail: &Stroke) -> bool {
        let Source::Shared(raw, span) = &mut self.source else {
            return false;
        };
        if raw.len() != prefix
            || *span != Span::whole(raw)
            || self.style != tail.style
            || self.transform != tail.transform
            || self.hz != tail.hz
            || tail.samples().len() != tail.point_count()
        {
            return false;
        }
        let Some(points) = Arc::get_mut(raw) else {
            return false;
        };
        points.extend_from_slice(tail.samples());
        *span = Span::whole(points);
        for i in 0..2 {
            self.min[i] = self.min[i].min(tail.min[i]);
            self.max[i] = self.max[i].max(tail.max[i]);
        }
        true
    }

    pub fn id(&self) -> StrokeId {
        self.id
    }
    pub fn transform(&self) -> crate::Transform {
        self.transform
    }
    pub fn style(&self) -> StrokeStyle {
        self.style
    }
    pub(super) fn swap_rgb(&mut self, rgb: &mut [u8; 3]) {
        std::mem::swap(&mut self.style.rgb, rgb);
    }
    /// Only geometry inputs belong in the mesh cache key.
    pub fn pipeline(&self, pressure: Pressure) -> Pipeline {
        Pipeline {
            brush: self.style.brush,
            pressure: match self.style.brush {
                Brush::Fixed { .. } => Pressure::Linear,
                Brush::PressurePen { .. } => pressure,
            },
            trajectory: if self.transform == crate::Transform::default() {
                stonenote_ink::Trajectory::Raw
            } else {
                stonenote_ink::Trajectory::Placed(self.transform)
            },
        }
    }
    pub(super) fn path(&self) -> (&[RawSample], Span) {
        match &self.source {
            Source::Owned(raw) => (raw, Span::whole(raw)),
            Source::Shared(raw, span) => (raw, *span),
        }
    }
    /// Only actual device samples inside this piece. Can be empty.
    pub fn samples(&self) -> &[RawSample] {
        let (raw, span) = self.path();
        span.samples(raw)
    }
    pub fn point_count(&self) -> usize {
        match &self.source {
            Source::Owned(raw) => raw.len(),
            Source::Shared(_, span) => span.point_count(),
        }
    }
    pub fn origin(&self) -> Point {
        self.transform.map(match &self.source {
            Source::Owned(raw) => raw[0].pos,
            Source::Shared(raw, span) => span.origin(raw),
        })
    }
    /// Select the iterator once per upload, keeping clipping out of the
    /// incremental writing loop.
    pub fn for_each_segment(&self, ink: Pipeline, first: usize, visit: impl FnMut(Segment)) {
        match &self.source {
            Source::Owned(raw) => ink.segments(raw, first).for_each(visit),
            Source::Shared(raw, span) => span.segments(raw, ink, first).for_each(visit),
        }
    }
    pub fn hits(&self, sweep: Sweep, pressure: Pressure, geometry: Geometry) -> bool {
        let [min, max] = self.bounds();
        if !sweep.overlaps_bounds(min, max, self.style.brush.max_radius()) {
            return false;
        }
        let (raw, span) = self.path();
        span.segments(raw, self.pipeline(pressure), 0)
            .any(|segment| sweep.hits(segment, geometry))
    }
    pub(super) fn cut(
        &mut self,
        sweep: Sweep,
        pressure: Pressure,
        geometry: Geometry,
    ) -> Option<Vec<Stroke>> {
        let [min, max] = self.bounds();
        if !sweep.overlaps_bounds(min, max, self.style.brush.max_radius()) {
            return None;
        }
        let ink = self.pipeline(pressure);
        let (raw, span) = self.path();
        let pieces = span.remaining(raw, ink, geometry, sweep)?;
        if pieces.is_empty() {
            return Some(vec![]);
        }
        let transform = self.transform;
        let (raw, _) = self.share();
        Some(
            pieces
                .into_iter()
                .map(|span| {
                    let mut s = Self::restore(self.style, self.hz, Arc::clone(&raw), span);
                    s.transform = transform;
                    s
                })
                .collect(),
        )
    }
    pub(super) fn push(&mut self, ink: RawSample) {
        for i in 0..2 {
            self.min[i] = self.min[i].min(ink.pos[i]);
            self.max[i] = self.max[i].max(ink.pos[i]);
        }
        let Source::Owned(points) = &mut self.source else {
            unreachable!("cannot append to a cut stroke")
        };
        points.push(ink)
    }
    /// Conservative centreline bounds in page coordinates. Raw bounds stay
    /// immutable across edits, including rotations of already clipped pieces.
    pub fn bounds(&self) -> [Point; 2] {
        if self.transform == crate::Transform::default() {
            return [self.min, self.max];
        }
        let mut low = self.transform.map(self.min);
        let mut high = low;
        for p in [
            self.max,
            [self.min[0], self.max[1]],
            [self.max[0], self.min[1]],
        ] {
            let p = self.transform.map(p);
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        [low, high]
    }
    /// Conservative outline in DIPs. Rasterization adds its own pixel margin.
    pub fn screen_bounds(&self, v: View) -> [Point; 2] {
        let [min, max] = self.bounds();
        let r = self.style.brush.max_radius() * v.zoom;
        [v.screen(min).map(|x| x - r), v.screen(max).map(|x| x + r)]
    }
    pub fn visible(&self, v: View, size: Point) -> bool {
        let [a, b] = self.screen_bounds(v);
        (0..2).all(|i| a[i] <= size[i] + 1. && b[i] >= -1.)
    }
}
