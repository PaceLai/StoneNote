use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};
use stonenote_core::{ElementPreview, rotation_handle};

#[derive(Clone, Copy)]
pub(super) enum Gesture {
    Move,
    Scale(Point, Point),
    Rotate(Point, f64),
}
#[derive(Clone, Copy)]
pub(in crate::media) struct Drag {
    start: Point,
    gesture: Gesture,
    snapped: bool,
    moved: bool,
    pub(super) delta: Transform,
}
impl Drag {
    pub(super) fn tap(self) -> Option<Point> {
        (!self.moved && matches!(self.gesture, Gesture::Move)).then_some(self.start)
    }
}
fn center([a, _, b, _]: [Point; 4]) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}
fn angle([x, y]: Point) -> f64 {
    y.atan2(x)
}
fn dist2(d: Point) -> f64 {
    dot(d, d)
}
fn cross([x, y]: Point, [u, v]: Point) -> f64 {
    x * v - y * u
}
fn inside(f: [Point; 4], p: Point) -> bool {
    let u = sub(f[1], f[0]);
    let v = sub(f[3], f[0]);
    let d = sub(p, f[0]);
    let det = cross(u, v);
    (0.0..=1.).contains(&(cross(d, v) / det)) && (0.0..=1.).contains(&(cross(u, d) / det))
}

impl Session {
    fn gesture(&self, pos: Point) -> Option<Gesture> {
        let (page, f) = self.selection_frame()?;
        if self.canvas().layout().hit(self.canvas().view.world(pos)) != Some(page) {
            return None;
        }
        let view = self.object_view(page);
        let knob = rotation_handle(self.control_frame(page, f))[1];
        if dist2(sub(pos, knob)) <= 14. * 14. {
            let pivot = center(f);
            return Some(Gesture::Rotate(view.world(pivot), angle(sub(pos, pivot))));
        }
        let mut nearest = (dist2(sub(f[2], f[0])) / 9.).min(12. * 12.);
        let mut scale = None;
        for (i, p) in f.iter().enumerate() {
            let dist = dist2(sub(pos, *p));
            if dist < nearest {
                nearest = dist;
                let anchor = view.world(f[(i + 2) % 4]);
                scale = Some(Gesture::Scale(anchor, sub(view.world(*p), anchor)));
            }
        }
        scale.or_else(|| inside(f, pos).then_some(Gesture::Move))
    }

    pub(crate) fn finger_edits(&self, pos: Point) -> bool {
        self.selection.options.operation == Operation::Replace && self.gesture(pos).is_some()
    }
    pub(super) fn start_drag(&mut self, pos: Point, new_pick: bool) -> bool {
        let Some(c) = self.selection.chosen.as_ref() else {
            return false;
        };
        let gesture = if new_pick {
            Gesture::Move
        } else if let Some(g) = self.gesture(pos) {
            g
        } else {
            return false;
        };
        self.selection.drag = Some(Drag {
            start: self.object_view(c.page).world(pos),
            gesture,
            moved: false,
            snapped: false,
            delta: Transform::default(),
        });
        self.request_redraw();
        true
    }
    fn direction(&self, c: &Chosen) -> f64 {
        c.single
            .and_then(|p| self.placement(p))
            .map_or(c.angle, |p| angle(p.x_axis))
    }
    pub(super) fn drag_to(&mut self, pos: Point) {
        let (Some(mut d), Some(c)) = (self.selection.drag, self.selection.chosen.as_ref()) else {
            return;
        };
        let view = self.object_view(c.page);
        let p = view.world(pos);
        let offset = sub(p, d.start);
        let delta = if dist2(offset) * view.zoom.powi(2) < 4. {
            d.snapped = false;
            Some(Transform::default())
        } else {
            d.moved = true;
            match d.gesture {
                Gesture::Move => Transform::new([1., 0.], offset),
                Gesture::Scale(anchor, diag) => Transform::around(
                    anchor,
                    (1. + dot(offset, diag) / dist2(diag)).max(0.02),
                    0.,
                    [0.; 2],
                ),
                Gesture::Rotate(pivot, initial) => {
                    let v = sub(p, pivot);
                    if dist2(v) * view.zoom.powi(2) < 4. {
                        return;
                    }
                    let base = self.direction(c);
                    let mut rotation = angle(v) - initial;
                    let absolute = base + rotation;
                    let target = (absolute / FRAC_PI_2).round() * FRAC_PI_2;
                    let tolerance = if d.snapped { 5. } else { 3. };
                    d.snapped = !self.selection.no_snap
                        && (target - absolute).to_degrees().abs() <= tolerance;
                    if d.snapped {
                        rotation = target - base;
                    }
                    if rotation.sin().abs() < 1e-13 && rotation.cos() > 0. {
                        rotation = 0.;
                    }
                    Transform::around(pivot, 1., rotation, [0.; 2])
                }
            }
        };
        if let Some(t) = delta
            && (t == Transform::default() || self.on_paper(c, t))
        {
            self.redraw |= d.delta != t;
            d.delta = t;
            self.selection.drag = Some(d);
        }
    }
    pub(in crate::media) fn single_drag_preview(&self) -> Option<super::super::Preview> {
        let pick = self.single_pick()?;
        let delta = self.selection.drag?.delta;
        Some(super::super::Preview {
            page: pick.page,
            id: pick.id,
            placement: self.placement(pick)?.transformed(delta)?,
        })
    }
    pub fn element_preview(&self) -> Option<ElementPreview> {
        let delta = self.selection.drag?.delta;
        let c = self.selection.chosen.as_ref()?;
        if c.single.is_some() || delta == Transform::default() {
            return None;
        }
        Some(ElementPreview {
            members: c.members.clone(),
            delta,
            scale_width: !self.selection.keep_width,
        })
    }
    pub fn handle_frame(&self) -> Option<(usize, [Point; 4])> {
        if self.selection.lasso.is_some() || self.selection.options.operation != Operation::Replace
        {
            return None;
        }
        let (page, frame) = self.selection_frame()?;
        Some((page, self.control_frame(page, frame)))
    }

    // Reorder only the four drawn handles. If the top knob falls off paper,
    // attach it to another edge without changing the saved selection direction.
    fn control_frame(&self, page: usize, frame: [Point; 4]) -> [Point; 4] {
        let Some(paper) = self.canvas().layout().page(page) else {
            return frame;
        };
        let view = self.object_view(page);
        let margin = 6. / view.zoom;
        for edge in [0, 2, 1, 3] {
            let candidate = std::array::from_fn(|i| frame[(i + edge) % 4]);
            let p = view.world(rotation_handle(candidate)[1]);
            if (0..2).all(|i| p[i] >= margin && p[i] <= paper.size[i] - margin) {
                return candidate;
            }
        }
        frame
    }

    /// DIP bounds including the knob, capability bits, clockwise angle.
    /// Bits: ink, group, ungroup, scale width, snap, dragging, rotating, visible.
    pub fn edit_info(&self) -> [f64; 6] {
        let mut out = [0.; 6];
        if self.selection.lasso.is_some() {
            return out;
        }
        if let Some(c) = self.selection.chosen.as_ref()
            && let Some((page, f)) = self.selection_frame()
        {
            let mut bits = 128
                | c.capabilities
                | (u32::from(!self.selection.keep_width) << 3)
                | (u32::from(!self.selection.no_snap) << 4);
            if let Some(d) = self.selection.drag {
                bits |= 32;
                if matches!(d.gesture, Gesture::Rotate(..)) {
                    bits |= 64;
                }
            }
            out = [
                f[0][0],
                f[0][1],
                f[0][0],
                f[0][1],
                f64::from(bits),
                angle(sub(f[1], f[0])).to_degrees(),
            ];
            for [x, y] in f
                .into_iter()
                .chain(rotation_handle(self.control_frame(page, f)))
            {
                out[0] = out[0].min(x);
                out[1] = out[1].min(y);
                out[2] = out[2].max(x);
                out[3] = out[3].max(y);
            }
        }
        out
    }

    pub fn edit_command(&mut self, op: i32, value: f64) -> bool {
        if self.selection.drag.is_some()
            || self.selection.lasso.is_some()
            || self.preview.is_some()
            || !value.is_finite()
        {
            return false;
        }
        let Some(c) = self.selection.chosen.as_ref() else {
            return false;
        };
        let edit = match op {
            45 => ElementEdit::GroupAt(c.angle),
            46 => ElementEdit::Ungroup,
            47 if (0.0..=16777215.).contains(&value) => {
                let [_, r, g, b] = (value as u32).to_be_bytes();
                ElementEdit::Recolor([r, g, b])
            }
            48 if (0.0..=1.).contains(&value) => {
                ElementEdit::SetOpacity((255. * value).round() as u8)
            }
            49 if value > 0. => ElementEdit::ScaleWidth(value),
            50 if value > 0. => ElementEdit::SetWidth(value),
            51 | 52 => {
                if op == 51 {
                    self.selection.keep_width = !self.selection.keep_width;
                } else {
                    self.selection.no_snap = !self.selection.no_snap;
                }
                self.request_redraw();
                return true;
            }
            _ => return false,
        };
        self.apply_selection(edit)
    }

    pub(super) fn rotate_quarter(&mut self) -> bool {
        let Some((page, f)) = self.selection_frame() else {
            return false;
        };
        let pivot = self.object_view(page).world(center(f));
        let Some(delta) = Transform::around(pivot, 1., FRAC_PI_2, [0.; 2]) else {
            return false;
        };
        self.apply_selection(ElementEdit::Transform {
            delta,
            scale_width: false,
        })
    }

    pub(super) fn apply_selection(&mut self, edit: ElementEdit) -> bool {
        let Some(c) = self.selection.chosen.as_ref() else {
            return false;
        };
        let page = c.page;
        let mut direction = c.angle;
        if let ElementEdit::Transform { delta, .. } = edit {
            if !self.on_paper(c, delta) {
                return false;
            }
            if let Some(pick) = c.single {
                // Keep the single-object damage hint and avoid scanning the whole ink layer.
                let Some(next) = self.placement(pick).and_then(|p| p.transformed(delta)) else {
                    return false;
                };
                let changed = self.current.canvas.place_object(page, pick.id, next);
                self.redraw |= changed;
                return changed;
            }
            direction = (direction + delta.angle()).rem_euclid(TAU);
        }
        if !self.current.canvas.edit_elements(page, &c.items, edit) {
            return false;
        }
        self.build_selection(page, (*c.members).clone(), Some(direction));
        self.request_redraw();
        true
    }

    // Empty space between distant members cannot keep an invisible selection alive.
    fn on_paper(&self, c: &Chosen, t: Transform) -> bool {
        let canvas = self.canvas();
        let Some(rect) = canvas.layout().page(c.page) else {
            return true;
        };
        let size = rect.size;
        for o in canvas.media(c.page).unwrap().objects() {
            if let Some(&extent) = c.extents.get(&o.id()) {
                let f = corners(o.placement(), extent).map(|p| t.map(p));
                if overlaps(f, size) {
                    return true;
                }
            }
        }
        let k = if self.selection.keep_width {
            1.
        } else {
            t.scale()
        };
        if c.capabilities & 1 == 0 {
            return false;
        }
        for s in canvas.strokes_on(c.page) {
            if !c.members.contains(&Element::Ink(s.id())) {
                continue;
            }
            let mut visible = false;
            s.for_each_segment(s.pipeline(canvas.pressure()), 0, |seg| {
                if visible {
                    return;
                }
                let a = t.map(seg.start.pos);
                let b = t.map(seg.end.pos);
                let ra = f64::from(seg.start.width) * k * 0.5;
                let rb = f64::from(seg.end.width) * k * 0.5;
                visible = stroke_overlaps(a, b, ra, rb, size);
            });
            if visible {
                return true;
            }
        }
        false
    }
}

fn overlaps(f: [Point; 4], [w, h]: Point) -> bool {
    let paper = [[0., 0.], [w, 0.], [w, h], [0., h]];
    let normal = |[x, y]: Point| [-y, x];
    [
        [1., 0.],
        [0., 1.],
        normal(sub(f[1], f[0])),
        normal(sub(f[3], f[0])),
    ]
    .into_iter()
    .all(|axis| {
        let project = |points: [Point; 4]| {
            points
                .into_iter()
                .map(|p| dot(axis, p))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
                    (l.min(x), h.max(x))
                })
        };
        let (a, b) = project(f);
        let (c, d) = project(paper);
        a < d && c < b
    })
}

// A linear sweep of discs. Distance to a rectangle minus the interpolated
// radius is convex, so only ambiguous edge crossings need a search.
fn stroke_overlaps(a: Point, b: Point, ra: f64, rb: f64, size: Point) -> bool {
    let gap = |t: f64| {
        let d: Point = std::array::from_fn(|i| {
            let x = a[i] + (b[i] - a[i]) * t;
            x - x.clamp(0., size[i])
        });
        d[0].hypot(d[1]) - (ra + (rb - ra) * t)
    };
    if gap(0.) < 0. || gap(1.) < 0. {
        return true;
    }
    if (0..2).any(|i| (a[i] + ra).max(b[i] + rb) <= 0. || (a[i] - ra).min(b[i] - rb) >= size[i]) {
        return false;
    }
    let (mut l, mut r) = (0., 1.);
    for _ in 0..64 {
        let step = (r - l) / 3.;
        let (u, v) = (gap(l + step), gap(r - step));
        if u.min(v) < 0. {
            return true;
        }
        if u < v {
            r -= step;
        } else {
            l += step;
        }
    }
    false
}
