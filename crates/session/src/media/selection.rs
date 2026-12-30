mod clipboard;
mod region;
use crate::Session;
pub use clipboard::{CutGuard, Destination};
use region::Region;
use std::collections::HashSet;
use std::{collections::HashMap, sync::Arc};
use stonenote_core::{
    Element, ElementEdit, Transform,
    media::{Kind, Object},
};
use stonenote_core::{
    Point, View,
    media::{ObjectId, Placement},
};
use stonenote_ink::Sweep;

#[derive(Clone, Copy)]
struct Pick {
    page: usize,
    id: ObjectId,
    extent: Point,
}

mod transform;
pub(super) use transform::Drag;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Point,
    Rectangle,
    Free,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Operation {
    #[default]
    Replace,
    Add,
    Subtract,
}
#[derive(Clone, Copy)]
struct Options {
    mode: Mode,
    operation: Operation,
    types: u8,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::Point,
            operation: Operation::Replace,
            types: 7,
        }
    }
}
struct Lasso {
    page: usize,
    operation: Operation,
    points: Vec<Point>,
}
struct Chosen {
    page: usize,
    items: Vec<Element>,
    members: Arc<HashSet<Element>>,
    angle: f64,
    capabilities: u32,
    single: Option<Pick>,
    frame: [Point; 4],
    // Retain measured extents across navigation when a selected object
    // leaves the renderer's visible set.
    extents: HashMap<ObjectId, Point>,
    marks: Vec<[Point; 2]>,
}
#[derive(Default)]
pub(crate) struct Selection {
    last_paste: Option<(String, clipboard::Destination, u32)>,
    options: Options,
    chosen: Option<Chosen>,
    modifier: Option<Operation>,
    lasso: Option<Lasso>,
    enabled: bool,
    keep_width: bool,
    no_snap: bool,
    pub(super) drag: Option<Drag>,
    visible: Arc<HashMap<ObjectId, Point>>,
}

pub enum ObjectAction {
    Delete,
    Raise,
    Lower,
    Rotate,
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn bounds(p: Placement, extent: Point) -> [Point; 2] {
    let [a, b] = p.crop.unwrap_or([[0.; 2], extent]);
    [
        a.map(|v| v.max(0.)),
        std::array::from_fn(|i| b[i].min(extent[i])),
    ]
}

fn corners(p: Placement, extent: Point) -> [Point; 4] {
    let [[l, t], [r, b]] = bounds(p, extent);
    [[l, t], [r, t], [r, b], [l, b]].map(|v| p.map(v))
}

impl Session {
    /// Only displayed free objects are hit targets. No decoding on pointer down.
    pub fn displayed_objects(&mut self, visible: Arc<HashMap<ObjectId, Point>>) {
        self.selection.visible = visible;
    }
    pub fn selecting(&self) -> bool {
        self.selection.enabled
    }
    pub fn set_selecting(&mut self, enabled: bool) {
        if self.selecting() != enabled {
            self.cancel();
            self.deselect();
            self.selection.enabled = enabled;
            self.request_redraw();
        }
    }
    pub fn selected_elements(&self) -> &[Element] {
        self.selection
            .chosen
            .as_ref()
            .map_or(&[], |c| c.items.as_slice())
    }
    fn single_pick(&self) -> Option<Pick> {
        self.selection.chosen.as_ref()?.single
    }
    pub fn selected_object(&self) -> Option<ObjectId> {
        self.single_pick().map(|o| o.id)
    }
    /// Shared command codes used by the two thin native hosts.
    pub fn selection_command(&mut self, op: i32) {
        self.cancel();
        if op == 44 {
            self.deselect();
            return;
        }
        self.set_selecting(true);
        let opts = &mut self.selection.options;
        match op {
            35 => opts.mode = Mode::Point,
            36 => opts.mode = Mode::Rectangle,
            37 => opts.mode = Mode::Free,
            38 => opts.operation = Operation::Replace,
            39 => opts.operation = Operation::Add,
            40 => opts.operation = Operation::Subtract,
            41..=43 => {
                let mask = opts.types ^ (1 << (op - 41));
                if mask != 0 {
                    opts.types = mask;
                    self.deselect();
                }
            }
            _ => return,
        }
        self.request_redraw();
    }
    /// Bits 0..1 shape, 2..3 operation, 4..6 type mask, 7..21 count.
    pub fn selection_flags(&self) -> i32 {
        let o = self.selection.options;
        o.mode as i32
            | ((o.operation as i32) << 2)
            | (i32::from(o.types) << 4)
            | ((self.selected_elements().len().min(32767) as i32) << 7)
    }
    pub fn selection_modifiers(&mut self, shift: bool, alt: bool) {
        self.selection.modifier = if alt {
            Some(Operation::Subtract)
        } else if shift {
            Some(Operation::Add)
        } else {
            None
        };
    }
    pub(crate) fn cancel_lasso(&mut self) {
        self.redraw |= self.selection.lasso.take().is_some();
    }
    pub(crate) fn deselect(&mut self) {
        self.cancel_preview();
        self.redraw |= self.selection.chosen.take().is_some();
    }
    pub(super) fn select_object(&mut self, page: usize, id: ObjectId, extent: Point) {
        self.selection.options = Options::default();
        Arc::make_mut(&mut self.selection.visible).insert(id, extent);
        self.choose(page, Operation::Replace, [Element::Object(id)].into());
        self.request_redraw();
    }
    fn object_view(&self, page: usize) -> View {
        let c = self.canvas();
        c.layout()
            .page(page)
            .map_or(c.view, |r| r.local_view(c.view))
    }
    fn placement(&self, pick: Pick) -> Option<Placement> {
        if let Some(p) = self.preview.filter(|p| p.id == pick.id) {
            return Some(p.placement);
        }
        self.canvas()
            .media(pick.page)?
            .objects()
            .iter()
            .find(|o| o.id() == pick.id)
            .map(|o| o.placement())
    }

    /// Screen-space logical coordinates. The renderer clips to the same paper.
    pub fn selection_frame(&self) -> Option<(usize, [Point; 4])> {
        let c = self.selection.chosen.as_ref()?;
        let view = self.object_view(c.page);
        let frame = if let Some(pick) = c.single {
            corners(self.placement(pick)?, pick.extent)
        } else {
            c.frame
        };
        let t = self
            .selection
            .drag
            .map_or(Transform::default(), |d| d.delta);
        Some((c.page, frame.map(|p| view.screen(t.map(p)))))
    }

    /// All coordinates stay local until presentation. Scissor on the same
    /// sheet as the content, even if the pointer crosses a page gap.
    pub fn selection_lines(&self) -> Option<(usize, Vec<[Point; 2]>)> {
        if let Some(l) = &self.selection.lasso {
            let view = self.object_view(l.page);
            let mut path = if self.selection.options.mode == Mode::Rectangle {
                let [x, y] = l.points[0];
                let [u, v] = *l.points.last()?;
                vec![[x, y], [u, y], [u, v], [x, v]]
            } else {
                l.points.clone()
            };
            path.push(path[0]);
            return Some((
                l.page,
                path.windows(2)
                    .map(|p| [view.screen(p[0]), view.screen(p[1])])
                    .collect(),
            ));
        }
        let c = self.selection.chosen.as_ref()?;
        let (_, f) = self.selection_frame()?;
        let view = self.object_view(c.page);
        let mut lines: Vec<_> = if c.single.is_some() || self.selection.drag.is_some() {
            vec![]
        } else {
            c.marks.iter().map(|s| s.map(|p| view.screen(p))).collect()
        };
        for i in 0..4 {
            lines.push([f[i], f[(i + 1) % 4]]);
        }
        Some((c.page, lines))
    }
    fn extent(&self, o: &Object) -> Option<Point> {
        self.selection
            .visible
            .get(&o.id())
            .copied()
            .or_else(|| o.source().known_extent())
            .or_else(|| {
                self.selection
                    .chosen
                    .as_ref()?
                    .extents
                    .get(&o.id())
                    .copied()
            })
    }
    fn selectable(&self, o: &Object) -> bool {
        let flag = match o.source().resource().kind() {
            Kind::Image => 2,
            Kind::Pdf { .. } => 4,
        };
        self.selection.options.types & flag != 0
    }
    fn pick_at(&self, page: usize, p: Point) -> Option<Element> {
        let c = self.canvas();
        if self.selection.options.types & 1 != 0 {
            let sweep = Sweep {
                start: p,
                end: p,
                radius: 3. / c.view.zoom,
            };
            for s in c.strokes_on(page).iter().rev() {
                if s.hits(sweep, c.pressure(), c.geometry()) {
                    return Some(Element::Ink(s.id()));
                }
            }
        }
        c.media(page)?.objects().iter().rev().find_map(|o| {
            if !self.selectable(o) {
                return None;
            }
            let extent = *self.selection.visible.get(&o.id())?;
            let place = o.placement();
            let q = place.unmap(p)?;
            let [a, b] = bounds(place, extent);
            (0..2)
                .all(|i| q[i] >= a[i] && q[i] < b[i])
                .then_some(Element::Object(o.id()))
        })
    }
    pub(crate) fn begin_selection(&mut self, pos: Point) {
        let options = self.selection.options;
        let operation = self.selection.modifier.unwrap_or(options.operation);
        let Some(page) = self.canvas().layout().hit(self.canvas().view.world(pos)) else {
            if operation == Operation::Replace {
                self.deselect();
            }
            return;
        };
        if operation != Operation::Replace
            && self
                .selection
                .chosen
                .as_ref()
                .is_some_and(|c| c.page != page)
        {
            return;
        }
        let view = self.object_view(page);
        let start = view.world(pos);
        if operation == Operation::Replace && self.start_drag(pos, false) {
            return;
        }
        if options.mode != Mode::Point {
            self.selection.lasso = Some(Lasso {
                page,
                operation,
                points: vec![start],
            });
            self.request_redraw();
            return;
        }
        let id = self.pick_at(page, start);
        let mut hit = HashSet::new();
        if let Some(id) = id {
            hit.insert(id);
            if let Some(g) = self.canvas().group_of(page, id) {
                hit.extend(g.members());
                if !self.allowed(page, &hit) {
                    hit.clear();
                }
            }
        }
        self.choose(page, operation, hit);
        if operation == Operation::Replace {
            self.start_drag(pos, true);
        }
    }
    pub(crate) fn update_selection(&mut self, pos: Point) {
        if let Some(l) = &self.selection.lasso {
            let pos = self.object_view(l.page).world(pos);
            let l = self.selection.lasso.as_mut().unwrap();
            if pos.iter().all(|v| v.is_finite()) && l.points.last() != Some(&pos) {
                if self.selection.options.mode == Mode::Rectangle {
                    l.points.truncate(1);
                }
                l.points.push(pos);
                self.request_redraw();
            }
            return;
        }
        self.drag_to(pos);
    }
    pub fn object_action(&mut self, action: ObjectAction) -> bool {
        if self.selection.lasso.is_some() || self.selection.drag.is_some() {
            return false;
        }
        if matches!(action, ObjectAction::Rotate) {
            return self.rotate_quarter();
        }
        if self.preview.is_some() {
            return false;
        }
        if matches!(action, ObjectAction::Delete) && self.single_pick().is_none() {
            let Some(c) = &self.selection.chosen else {
                return false;
            };
            if !self
                .current
                .canvas
                .edit_elements(c.page, &c.items, ElementEdit::Delete)
            {
                return false;
            }
            self.deselect();
            return true;
        }
        let Some(pick) = self.single_pick() else {
            return false;
        };
        let Some(target) = self.media_target(pick.page) else {
            return false;
        };
        if !self.accepts_media(target) {
            return false;
        }
        match action {
            ObjectAction::Delete => self.remove_object(target, pick.id),
            ObjectAction::Lower | ObjectAction::Raise => {
                let objects = self.canvas().media(pick.page).unwrap().objects();
                let Some(index) = objects.iter().position(|o| o.id() == pick.id) else {
                    return false;
                };
                let to = if matches!(action, ObjectAction::Lower) {
                    index.saturating_sub(1)
                } else {
                    index + 1
                };
                self.reorder_object(target, pick.id, to)
            }
            ObjectAction::Rotate => unreachable!(),
        }
    }
}

impl Session {
    fn allowed(&self, page: usize, ids: &HashSet<Element>) -> bool {
        let ink = self.selection.options.types & 1 != 0;
        (ink || !ids.iter().any(|e| matches!(e, Element::Ink(_))))
            && self
                .canvas()
                .media(page)
                .unwrap()
                .objects()
                .iter()
                .filter(|o| ids.contains(&Element::Object(o.id())))
                .all(|o| self.selectable(o) && self.extent(o).is_some())
    }

    pub(crate) fn finish_selection(&mut self) {
        let Some(lasso) = self.selection.lasso.take() else {
            if let Some(d) = self.selection.drag.take() {
                self.request_redraw();
                if d.delta != Transform::default() {
                    self.apply_selection(ElementEdit::Transform {
                        delta: d.delta,
                        scale_width: !self.selection.keep_width,
                    });
                } else if self.selection.options.mode == Mode::Point
                    && let Some(pick) = self.single_pick()
                    && let Some(p) = d.tap()
                    && let Some(id) = self.pick_at(pick.page, p)
                    && id != Element::Object(pick.id)
                {
                    let mut hit = HashSet::from([id]);
                    if let Some(g) = self.canvas().group_of(pick.page, id) {
                        hit.extend(g.members());
                    }
                    if self.allowed(pick.page, &hit) {
                        self.choose(pick.page, Operation::Replace, hit);
                    }
                }
            } else {
                self.commit_preview();
            }
            return;
        };
        self.request_redraw();
        let page = lasso.page;
        let c = self.canvas();
        let paper = c.layout().page(page).map(|r| r.size);
        let mut hit = HashSet::new();
        if let Some(region) = Region::new(
            &lasso.points,
            self.selection.options.mode == Mode::Rectangle,
            paper,
        ) {
            if self.selection.options.types & 1 != 0 {
                for s in c.strokes_on(page) {
                    let bbox = s.bounds();
                    if region.covers(bbox) {
                        hit.insert(Element::Ink(s.id()));
                        continue;
                    }
                    if !region.overlaps(bbox) {
                        continue;
                    }
                    let mut inside = true;
                    s.for_each_segment(s.pipeline(c.pressure()), 0, |seg| {
                        inside = inside && region.segment(seg.start.pos, seg.end.pos);
                    });
                    if inside {
                        hit.insert(Element::Ink(s.id()));
                    }
                }
            }
            for o in c.media(page).unwrap().objects() {
                if !self.selectable(o) {
                    continue;
                }
                let Some(extent) = self.extent(o) else {
                    continue;
                };
                let p = o.placement();
                let [a, b] = bounds(p, extent);
                if (0..2).all(|i| a[i] < b[i]) && region.quad(corners(p, extent)) {
                    hit.insert(Element::Object(o.id()));
                }
            }
            // Never send a partial group to an edit command that expands it.
            for group in c.groups(page).unwrap() {
                if !group.members().iter().all(|e| hit.contains(e)) {
                    for e in group.members() {
                        hit.remove(e);
                    }
                }
            }
        }
        self.choose(page, lasso.operation, hit);
    }
    fn choose(&mut self, page: usize, op: Operation, mut hit: HashSet<Element>) {
        match op {
            Operation::Replace => {}
            Operation::Add => hit.extend(self.selected_elements()),
            Operation::Subtract => {
                hit = self
                    .selected_elements()
                    .iter()
                    .copied()
                    .filter(|e| !hit.contains(e))
                    .collect()
            }
        }
        if self
            .selection
            .chosen
            .as_ref()
            .is_some_and(|c| c.page == page && *c.members == hit)
        {
            self.request_redraw();
            return;
        }
        self.build_selection(page, hit, None);
    }
    fn build_selection(&mut self, page: usize, hit: HashSet<Element>, direction: Option<f64>) {
        if hit.is_empty() {
            self.deselect();
            return;
        }
        let c = self.canvas();
        let groups = c.groups(page).unwrap();
        let mut grouped = false;
        let mut whole_group = false;
        let mut angle = 0.;
        for g in groups {
            if hit.contains(&g.members()[0]) {
                grouped = true;
                if g.members().len() == hit.len() {
                    angle = g.angle();
                    whole_group = true;
                }
                break;
            }
        }
        let angle = direction.unwrap_or(angle);
        let capabilities = u32::from(hit.iter().any(|id| matches!(id, Element::Ink(_))))
            | (u32::from(!whole_group && hit.len() > 1) << 1)
            | (u32::from(grouped) << 2);
        let rotate = |a| Transform::around([0.; 2], 1., a, [0.; 2]).unwrap();
        let local = rotate(-angle);
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut include = |p, r: f64| {
            let q = local.map(p);
            for i in 0..2 {
                lo[i] = lo[i].min(q[i] - r);
                hi[i] = hi[i].max(q[i] + r);
            }
        };
        let mut single = None;
        let mut items = Vec::with_capacity(hit.len());
        let mut extents = HashMap::new();
        // Bound temporary GPU uploads on very dense pages. Keep the exact
        // member set and frame if individual highlights exceed the budget.
        const MAX_MARKS: usize = 65536;
        let mut marks = Vec::new();
        for s in c.strokes_on(page) {
            let id = Element::Ink(s.id());
            if !hit.contains(&id) {
                continue;
            }
            items.push(id);
            s.for_each_segment(s.pipeline(c.pressure()), 0, |seg| {
                include(seg.end.pos, 0.5 * f64::from(seg.end.width));
                if marks.len() <= MAX_MARKS
                    && (seg.start.pos != seg.end.pos || s.point_count() == 1)
                {
                    marks.push([seg.start.pos, seg.end.pos]);
                }
            });
        }
        for o in c.media(page).unwrap().objects() {
            let id = Element::Object(o.id());
            if !hit.contains(&id) {
                continue;
            }
            let Some(extent) = self.extent(o) else {
                return;
            };
            items.push(id);
            extents.insert(o.id(), extent);
            if hit.len() == 1 {
                single = Some(Pick {
                    page,
                    id: o.id(),
                    extent,
                });
            }
            let corners = corners(o.placement(), extent);
            for i in 0..4 {
                include(corners[i], 0.);
                if marks.len() <= MAX_MARKS {
                    marks.push([corners[i], corners[(i + 1) % 4]]);
                }
            }
        }
        if items.len() != hit.len() {
            self.deselect();
            return;
        }
        let world = rotate(angle);
        let frame = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]].map(|p| world.map(p));
        self.selection.chosen = Some(Chosen {
            page,
            items,
            members: Arc::new(hit),
            capabilities,
            angle,
            single,
            frame,
            extents,
            marks: if marks.len() > MAX_MARKS {
                vec![]
            } else {
                marks
            },
        });
        self.request_redraw();
    }
}
