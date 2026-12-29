//! Vertical paper layout in document units. All hit testing and rendering
//! share these rectangles. Infinite canvases use a single unbounded surface.
use crate::{Point, View};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize(Point);
impl PageSize {
    pub const A4: Self = Self([210. * 96. / 25.4, 297. * 96. / 25.4]);

    /// Both native page editors accept paper dimensions in millimetres.
    pub fn from_mm(mm: Point) -> Option<Self> {
        mm.iter()
            .all(|v| (1.0..=10000.0).contains(v))
            .then(|| Self(mm.map(|v| v * 96. / 25.4)))
    }

    pub fn mm(self) -> Point {
        self.0.map(|v| v / (96. / 25.4))
    }

    pub fn new(size: Point) -> Option<Self> {
        size.iter()
            .all(|&v| v.is_finite() && v > 0.)
            .then_some(Self(size))
    }
    pub fn dimensions(self) -> Point {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PageRect {
    pub origin: Point,
    pub size: Point,
}
impl PageRect {
    pub fn local(self, world: Point) -> Point {
        [world[0] - self.origin[0], world[1] - self.origin[1]]
    }
    pub fn contains(self, p: Point) -> bool {
        (0..2).all(|i| p[i] >= 0. && p[i] < self.size[i])
    }
    pub fn local_view(self, view: View) -> View {
        View {
            origin: self.local(view.origin),
            ..view
        }
    }
    /// Clip the eraser center line to this sheet in local coordinates.
    /// Keep the original segment parameter for both axes, including reverse
    /// drags and segments whose two endpoints are outside the sheet.
    pub(super) fn clip(self, a: Point, b: Point) -> Option<(Point, Point)> {
        let a = self.local(a);
        let b = self.local(b);
        if self.contains(a) && self.contains(b) {
            return Some((a, b));
        }
        let mut lo = 0_f64;
        let mut hi = 1_f64;
        for axis in 0..2 {
            let d = b[axis] - a[axis];
            if d == 0. {
                if a[axis] < 0. || a[axis] >= self.size[axis] {
                    return None;
                }
                continue;
            }
            let u = -a[axis] / d;
            let v = (self.size[axis] - a[axis]) / d;
            lo = lo.max(u.min(v));
            hi = hi.min(u.max(v));
            if lo > hi {
                return None;
            }
        }
        let at = |t: f64| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        Some((at(lo), at(hi)))
    }
    fn bottom(self) -> f64 {
        self.origin[1] + self.size[1]
    }
}

pub struct Layout {
    id: u64,
    paper: Vec<PageRect>,
}
impl Default for Layout {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            paper: Vec::new(),
        }
    }
}
impl Layout {
    pub const GAP: f64 = 24.;

    pub(super) fn paged(sizes: &[PageSize]) -> Option<Self> {
        let width = sizes.first()?.0[0];
        let mut layout = Self::default();
        let mut top = 0.;
        for &PageSize(size) in sizes {
            let rect = PageRect {
                origin: [(width - size[0]) * 0.5, top],
                size,
            };
            let bottom = rect.bottom();
            if !bottom.is_finite() || bottom <= top || bottom + Self::GAP <= bottom {
                return None;
            }
            layout.paper.push(rect);
            top = bottom + Self::GAP;
        }
        Some(layout)
    }
    /// Identifies this immutable layout, including ink-free documents.
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn is_paged(&self) -> bool {
        !self.paper.is_empty()
    }
    pub fn page_count(&self) -> usize {
        self.paper.len()
    }
    pub(super) fn sizes(&self) -> impl Iterator<Item = PageSize> + '_ {
        self.paper.iter().map(|p| PageSize(p.size))
    }
    pub(super) fn crossed(&self, a: Point, b: Point) -> Range<usize> {
        let start = self.paper.partition_point(|p| p.bottom() <= a[1].min(b[1]));
        let end = self
            .paper
            .partition_point(|p| p.origin[1] <= a[1].max(b[1]));
        start..end
    }
    pub fn page(&self, index: usize) -> Option<PageRect> {
        self.paper.get(index).copied()
    }
    pub fn visible(&self, view: View, extent: Point) -> Range<usize> {
        if !self.is_paged() {
            return 0..1;
        }
        let bottom = view.world(extent)[1];
        let start = self.paper.partition_point(|p| p.bottom() <= view.origin[1]);
        let end = self.paper.partition_point(|p| p.origin[1] < bottom);
        start..end
    }
    pub fn hit(&self, world: Point) -> Option<usize> {
        if !self.is_paged() {
            return Some(0);
        }
        let index = self.paper.partition_point(|p| p.bottom() <= world[1]);
        let page = self.page(index)?;
        page.contains(page.local(world)).then_some(index)
    }
    pub fn nearest(&self, world_y: f64) -> usize {
        self.paper
            .partition_point(|p| p.bottom() + Self::GAP / 2. <= world_y)
            .min(self.paper.len().saturating_sub(1))
    }
}
