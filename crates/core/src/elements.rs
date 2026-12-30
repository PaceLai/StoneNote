//! Page-local edits. Group membership never changes either drawing order.
mod fragment;
use crate::{
    Canvas, StrokeId, StrokeStyle, Transform,
    content::RangeEdit,
    document::PageContent,
    media::{self, ObjectId, Placement},
};
pub use fragment::Fragment;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use stonenote_ink::Brush;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum Element {
    Ink(StrokeId),
    Object(ObjectId),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct GroupId(u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    id: GroupId,
    angle: f64,
    members: Vec<Element>,
}
impl Group {
    pub(crate) fn new(members: Vec<Element>, angle: f64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: GroupId(NEXT.fetch_add(1, Ordering::Relaxed)),
            members,
            angle,
        }
    }
    pub fn members(&self) -> &[Element] {
        &self.members
    }
    pub fn id(&self) -> GroupId {
        self.id
    }
    pub fn angle(&self) -> f64 {
        self.angle
    }
}

pub(super) type Groups = Arc<Vec<Group>>;

/// An eraser explicitly bypasses selection expansion. Replace only the
/// affected IDs and dissolve singletons in the very same history step.
pub(super) fn replace_members(groups: &mut Groups, changes: HashMap<StrokeId, Vec<StrokeId>>) {
    if changes.is_empty() {
        return;
    }
    let touched = |e: &Element| matches!(e,Element::Ink(id) if changes.contains_key(id));
    if !groups.iter().any(|g| g.members.iter().any(touched)) {
        return;
    }
    Arc::make_mut(groups).retain_mut(|g| {
        if g.members.iter().any(touched) {
            let mut members = Vec::new();
            for &e in &g.members {
                if let Element::Ink(id) = e
                    && let Some(pieces) = changes.get(&id)
                {
                    members.extend(pieces.iter().copied().map(Element::Ink));
                } else {
                    members.push(e);
                }
            }
            g.members = members;
        }
        g.members.len() >= 2
    });
}

#[derive(Debug, Clone, Copy)]
pub enum ElementEdit {
    Group,
    GroupAt(f64),
    Ungroup,
    Transform { delta: Transform, scale_width: bool },
    Recolor([u8; 3]),
    SetOpacity(u8),
    SetWidth(f64),
    ScaleWidth(f64),
    SetBrush(Brush),
    Delete,
}

#[derive(Default)]
pub(super) struct Batch {
    groups: Option<Groups>,
    ink: Vec<(usize, Transform, StrokeStyle)>,
    ranges: Vec<RangeEdit>,
    media: Vec<media::Edit>,
}
impl Batch {
    pub fn apply(mut self, page: &mut PageContent) -> Self {
        if let Some(groups) = &mut self.groups {
            std::mem::swap(groups, &mut page.groups);
        }
        for (i, t, style) in &mut self.ink {
            let s = &mut page.ink.strokes[*i];
            std::mem::swap(t, &mut s.transform);
            std::mem::swap(style, &mut s.style);
        }
        self.ranges = RangeEdit::replay(self.ranges, &mut page.ink);
        self.media = self
            .media
            .into_iter()
            .rev()
            .map(|e| e.apply(&mut page.media))
            .collect();
        self
    }
}

fn scaled(brush: Brush, k: f64) -> Brush {
    match brush {
        Brush::Fixed { width } => Brush::Fixed { width: width * k },
        Brush::PressurePen { min, max } => Brush::PressurePen {
            min: min * k,
            max: max * k,
        },
    }
}
fn valid(brush: Brush) -> bool {
    let (a, b) = match brush {
        Brush::Fixed { width } => (width, width),
        Brush::PressurePen { min, max } => (min, max),
    };
    a > 0. && a <= b && b <= 1e6 && (a as f32) > 0.
}
impl Placement {
    pub fn transformed(self, delta: Transform) -> Option<Self> {
        let next = Self {
            origin: delta.map(self.origin),
            x_axis: delta.vector(self.x_axis),
            y_axis: delta.vector(self.y_axis),
            crop: self.crop,
        };
        next.valid().then_some(next)
    }
}

impl PageContent {
    fn plan(&self, ids: &[Element], edit: ElementEdit) -> Option<Batch> {
        use ElementEdit::*;
        let mut selected: HashSet<_> = ids.iter().copied().collect();
        if selected.is_empty() {
            return None;
        }
        let mut groups = None;
        for (i, g) in self.groups.iter().enumerate() {
            if g.members.iter().any(|e| selected.contains(e)) {
                selected.extend(&g.members);
                if let Transform { delta, .. } = edit
                    && delta.angle() != 0.
                {
                    let groups = groups.get_or_insert_with(|| self.groups.as_ref().clone());
                    groups[i].angle = (g.angle + delta.angle()).rem_euclid(std::f64::consts::TAU);
                }
            }
        }
        let mut batch = Batch::default();
        let mut found = Vec::new();
        for (i, s) in self.ink.strokes.iter().enumerate() {
            let id = Element::Ink(s.id());
            if !selected.contains(&id) {
                continue;
            }
            found.push(id);
            let (mut t, mut style) = (s.transform(), s.style());
            match edit {
                Transform { delta, scale_width } => {
                    t = t.then(delta)?;
                    if scale_width {
                        style.brush = scaled(style.brush, delta.scale());
                    }
                }
                Recolor(rgb) => style.rgb = rgb,
                SetOpacity(alpha) => style.opacity = alpha,
                SetWidth(width) => {
                    style.brush = match style.brush {
                        Brush::Fixed { .. } => Brush::Fixed { width },
                        Brush::PressurePen { min, max } => Brush::PressurePen {
                            min: min / max * width,
                            max: width,
                        },
                    };
                }
                ScaleWidth(k) => style.brush = scaled(style.brush, k),
                SetBrush(b) => style.brush = b,
                Delete => batch.ranges.push(RangeEdit::remove(i)),
                _ => continue,
            }
            if t != s.transform() || style != s.style() {
                if !valid(style.brush) {
                    return None;
                }
                batch.ink.push((i, t, style));
            }
        }
        for (i, o) in self.media.objects().iter().enumerate() {
            let id = Element::Object(o.id());
            if !selected.contains(&id) {
                continue;
            }
            found.push(id);
            match edit {
                Transform { delta, .. } => {
                    let p = o.placement().transformed(delta)?;
                    if p != o.placement() {
                        batch.media.push(media::Edit::Place(i, p));
                    }
                }
                Delete => batch.media.push(media::Edit::Remove(i)),
                _ => {}
            }
        }
        // Reject stale and cross-page targets before touching any element.
        if found.len() != selected.len() {
            return None;
        }
        if matches!(edit, Group | GroupAt(_) | Ungroup | Delete) {
            let mut keep: Vec<_> = self
                .groups
                .iter()
                .filter(|g| !selected.contains(&g.members[0]))
                .cloned()
                .collect();
            if matches!(edit, Group | GroupAt(_)) {
                if found.len() < 2
                    || self
                        .groups
                        .iter()
                        .any(|g| g.members.len() == found.len() && selected.contains(&g.members[0]))
                {
                    return None;
                }
                let angle = match edit {
                    GroupAt(a) if a.is_finite() => a.rem_euclid(std::f64::consts::TAU),
                    GroupAt(_) => return None,
                    _ => 0.,
                };
                keep.push(crate::Group::new(found, angle));
            }
            if keep != *self.groups {
                groups = Some(keep);
            }
        }
        batch.groups = groups.map(Arc::new);
        if batch.groups.is_none()
            && batch.ink.is_empty()
            && batch.ranges.is_empty()
            && batch.media.is_empty()
        {
            return None;
        }
        Some(batch)
    }
}
impl Canvas {
    pub fn groups(&self, page: usize) -> Option<&[Group]> {
        Some(self.document.contents.get(page)?.groups.as_slice())
    }
    pub fn group_of(&self, page: usize, element: Element) -> Option<&Group> {
        self.groups(page)?
            .iter()
            .find(|g| g.members.contains(&element))
    }
    /// Apply one atomic command to full groups on exactly one sheet.
    pub fn edit_elements(&mut self, page: usize, ids: &[Element], edit: ElementEdit) -> bool {
        if self.has_contact() {
            return false;
        }
        let Some(content) = self.document.contents.get_mut(page) else {
            return false;
        };
        let Some(batch) = content.plan(ids, edit) else {
            return false;
        };
        let inverse = batch.apply(content);
        self.document.history.batch(page, inverse);
        true
    }
}

/// Read-only frame data. The set is shared across all frames of a gesture.
#[derive(Clone)]
pub struct ElementPreview {
    pub members: Arc<HashSet<Element>>,
    pub delta: Transform,
    pub scale_width: bool,
}

/// Rotation knob in screen DIPs. Drawing and hit testing share the same offset.
pub fn rotation_handle(frame: [crate::Point; 4]) -> [crate::Point; 2] {
    let [a, b, _, _] = frame;
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let k = 32. / dx.hypot(dy).max(1e-12);
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    [mid, [mid[0] + dy * k, mid[1] - dx * k]]
}
