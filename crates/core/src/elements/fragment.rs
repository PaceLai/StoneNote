//! A detached, single-surface subset. Reuse the V4 codec without the source
//! layout, background, camera, history, or unselected objects.
use super::*;
use crate::media::{Object, Source};
pub struct Fragment(Canvas);
impl Fragment {
    pub fn canvas(&self) -> &Canvas {
        &self.0
    }
    /// Exact axis-aligned bounds for paper fitting and transparent export.
    pub fn bounds(&self, pressure: stonenote_ink::Pressure) -> Option<[crate::Point; 2]> {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut include = |p: crate::Point, r: f64| {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i] - r);
                hi[i] = hi[i].max(p[i] + r);
            }
        };
        for s in self.0.strokes_on(0) {
            s.for_each_segment(s.pipeline(pressure), 0, |seg| {
                for p in [seg.start, seg.end] {
                    include(p.pos, 0.5 * f64::from(p.width))
                }
            });
        }
        for obj in self.0.media(0)?.objects() {
            let p = obj.placement();
            let extent = obj.source().known_extent()?;
            let [a, b] = p.crop.unwrap_or([[0.; 2], extent]);
            for x in [a[0].max(0.), b[0].min(extent[0])] {
                for y in [a[1].max(0.), b[1].min(extent[1])] {
                    include(p.map([x, y]), 0.)
                }
            }
        }
        (0..2)
            .all(|i| hi[i] > lo[i] && (hi[i] - lo[i]).is_finite())
            .then_some([lo, hi])
    }
    pub fn snapshot(&mut self) -> std::io::Result<crate::storage::Snapshot> {
        self.0.snapshot()
    }
    pub fn loaded(canvas: Canvas) -> Option<Self> {
        (!canvas.layout().is_paged()
            && canvas.media(0)?.background().is_none()
            && (!canvas.strokes_on(0).is_empty() || !canvas.media(0)?.is_empty()))
        .then_some(Self(canvas))
    }
    pub fn image(source: Source, placement: Placement) -> Option<Self> {
        let mut canvas = Canvas::default();
        canvas.document.contents[0]
            .media
            .objects
            .push(Object::new(source, placement)?);
        Some(Self(canvas))
    }
}

impl Canvas {
    pub fn copy_elements(&mut self, page: usize, ids: &[Element]) -> Option<Fragment> {
        if self.has_contact() || ids.is_empty() {
            return None;
        }
        let mut out = Canvas {
            appearance: self.appearance,
            ..Default::default()
        };
        let dest = &mut out.document.contents[0];
        let src = self.document.contents.get_mut(page)?;
        let mut selected: HashSet<_> = ids.iter().copied().collect();
        let mut groups = vec![];
        for g in src.groups.iter() {
            if g.members().iter().any(|e| selected.contains(e)) {
                selected.extend(g.members());
                groups.push(g);
            }
        }
        let mut map = HashMap::new();
        for s in &mut src.ink.strokes {
            let e = Element::Ink(s.id());
            if selected.contains(&e) {
                s.share();
                let copy = s.duplicate()?;
                map.insert(e, Element::Ink(copy.id()));
                dest.ink.strokes.push(copy);
            }
        }
        for o in src.media.objects() {
            let e = Element::Object(o.id());
            if selected.contains(&e) {
                let copy = Object::new(o.source().clone(), o.placement())?;
                map.insert(e, Element::Object(copy.id()));
                dest.media.objects.push(copy);
            }
        }
        if map.len() != selected.len() {
            return None;
        }
        dest.groups = Arc::new(groups.into_iter().map(|g| remap(g, &map, 0.)).collect());
        Some(Fragment(out))
    }

    pub fn paste_elements(
        &mut self,
        page: usize,
        fragment: &Fragment,
        delta: Transform,
    ) -> Option<Vec<Element>> {
        let c = &fragment.0;
        if self.has_contact() || !crate::storage::can_append(self, c) {
            return None;
        }
        let target = self.document.contents.get_mut(page)?;
        let mut map = HashMap::new();
        let mut ids = Vec::new();
        let mut batch = Batch::default();
        let mut ink = vec![];
        for s in c.strokes_on(0) {
            let mut copy = s.duplicate()?;
            copy.transform = s.transform().then(delta)?;
            copy.style.brush = scaled(s.style().brush, delta.scale());
            if !valid(copy.style.brush) {
                return None;
            }
            let e = Element::Ink(copy.id());
            map.insert(Element::Ink(s.id()), e);
            ids.push(e);
            ink.push(copy);
        }
        if !ink.is_empty() {
            batch
                .ranges
                .push(RangeEdit::insert(target.ink.strokes.len(), ink));
        }
        for (i, o) in c.media(0)?.objects().iter().enumerate() {
            let r = self.document.originals.intern(o.source().resource());
            let copy = Object::new(
                r.source(o.source().page())?,
                o.placement().transformed(delta)?,
            )?;
            let e = Element::Object(copy.id());
            map.insert(Element::Object(o.id()), e);
            ids.push(e);
            batch
                .media
                .push(media::Edit::Insert(target.media.objects().len() + i, copy));
        }
        batch.media.reverse();
        if !c.groups(0)?.is_empty() {
            let mut groups = target.groups.as_ref().clone();
            groups.extend(c.groups(0)?.iter().map(|g| remap(g, &map, delta.angle())));
            batch.groups = Some(Arc::new(groups));
        }
        let inverse = batch.apply(target);
        self.document.history.batch(page, inverse);
        Some(ids)
    }
}
fn remap(g: &Group, map: &HashMap<Element, Element>, rotation: f64) -> Group {
    Group::new(
        g.members().iter().map(|e| map[e]).collect(),
        (g.angle() + rotation).rem_euclid(std::f64::consts::TAU),
    )
}
