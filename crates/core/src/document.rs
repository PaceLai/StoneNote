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

// A writing stroke owns a plain Vec. Only the first cut promotes it to
// shared storage, without relocating the samples or copying the prefix.
enum Source {
    Owned(Vec<RawSample>),
    Shared(Arc<Vec<RawSample>>, Span),
}

pub struct Stroke {
    id: StrokeId,
    style: StrokeStyle,
    source: Source,
    min: Point,
    max: Point,
}
impl Stroke {
    fn new(pos: Point, style: StrokeStyle) -> Self {
        Self {
            id: StrokeId::next(),
            style,
            source: Source::Owned(vec![]),
            min: pos,
            max: pos,
        }
    }
    pub fn id(&self) -> StrokeId {
        self.id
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
            ..Default::default()
        }
    }
    fn path(&self) -> (&[RawSample], Span) {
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
        match &self.source {
            Source::Owned(raw) => raw[0].pos,
            Source::Shared(raw, span) => span.origin(raw),
        }
    }
    /// Select the iterator once per upload, keeping clipping out of the
    /// incremental writing loop.
    pub fn for_each_segment(&self, ink: Pipeline, first: usize, visit: impl FnMut(Segment)) {
        match &self.source {
            Source::Owned(raw) => ink.segments(raw, first).for_each(visit),
            Source::Shared(raw, span) => span.segments(raw, ink, first).for_each(visit),
        }
    }
    fn cut(&mut self, sweep: Sweep, ink: Pipeline, geometry: Geometry) -> Option<Vec<Stroke>> {
        let (raw, span) = self.path();
        let pieces = span.remaining(raw, ink, geometry, sweep)?;
        if pieces.is_empty() {
            return Some(vec![]);
        }
        if let Source::Owned(raw) = &mut self.source {
            self.source = Source::Shared(Arc::new(std::mem::take(raw)), span);
        }
        let Source::Shared(raw, _) = &self.source else {
            unreachable!()
        };
        Some(
            pieces
                .into_iter()
                .map(|span| {
                    let (min, max) = span.bounds(raw);
                    Stroke {
                        id: StrokeId::next(),
                        style: self.style,
                        source: Source::Shared(Arc::clone(raw), span),
                        min,
                        max,
                    }
                })
                .collect(),
        )
    }
    fn push(&mut self, ink: RawSample) {
        for i in 0..2 {
            self.min[i] = self.min[i].min(ink.pos[i]);
            self.max[i] = self.max[i].max(ink.pos[i]);
        }
        let Source::Owned(points) = &mut self.source else {
            unreachable!("cannot append to a cut stroke")
        };
        points.push(ink)
    }
    /// Conservative outline in DIPs. Rasterization adds its own pixel margin.
    pub fn screen_bounds(&self, v: View) -> [Point; 2] {
        let r = self.style.brush.max_radius() * v.zoom;
        [
            v.screen(self.min).map(|x| x - r),
            v.screen(self.max).map(|x| x + r),
        ]
    }
    pub fn visible(&self, v: View, size: Point) -> bool {
        let [a, b] = self.screen_bounds(v);
        (0..2).all(|i| a[i] <= size[i] + 1. && b[i] >= -1.)
    }
}

#[derive(Default)]
pub(super) struct Document {
    strokes: Vec<Stroke>,
    history: crate::history::History,
}

impl Document {
    pub fn edit_revision(&self) -> u64 {
        self.history.edit_revision
    }
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn begin_stroke(&mut self, pos: Point, style: StrokeStyle) {
        self.history.appended(self.strokes.len());
        self.strokes.push(Stroke::new(pos, style));
    }

    pub fn write(&mut self, sample: RawSample) -> StrokeId {
        let stroke = self.strokes.last_mut().expect("an active pen has a stroke");
        stroke.push(sample);
        stroke.id()
    }

    pub fn recolor(&mut self, ids: &[StrokeId], rgb: [u8; 3]) -> bool {
        self.history.recolor(&mut self.strokes, ids, rgb)
    }

    pub fn erase(&mut self, sweep: Sweep, pressure: Pressure, geometry: Geometry) {
        self.history.erase(&mut self.strokes, |s| {
            if !sweep.overlaps_bounds(s.min, s.max, s.style.brush.max_radius()) {
                return false;
            }
            let (raw, span) = s.path();
            span.segments(raw, s.pipeline(pressure), 0)
                .any(|segment| sweep.hits(segment, geometry))
        });
    }

    pub fn cut(&mut self, sweep: Sweep, pressure: Pressure, geometry: Geometry) {
        let mut changes = Vec::new();
        for (i, stroke) in self.strokes.iter_mut().enumerate() {
            if sweep.overlaps_bounds(stroke.min, stroke.max, stroke.style.brush.max_radius())
                && let Some(pieces) = stroke.cut(sweep, stroke.pipeline(pressure), geometry)
            {
                changes.push((i, pieces));
            }
        }
        self.history.replace(&mut self.strokes, changes);
    }

    pub fn finish(&mut self) {
        self.history.finish();
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }
    pub fn clear(&mut self) -> bool {
        self.history.clear(&mut self.strokes)
    }
    pub fn undo(&mut self) -> bool {
        self.history.undo(&mut self.strokes)
    }
    pub fn redo(&mut self) -> bool {
        self.history.redo(&mut self.strokes)
    }
}
