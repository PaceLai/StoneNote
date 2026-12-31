//! Pack completed strokes in draw order. Coordinates here are physical pixels.
use std::ops::Range;
use stonenote_core::{BlendMode, Canvas, Stroke, StrokeId, View};
use stonenote_ink::{Geometry, Pressure};

#[derive(PartialEq, Clone, Copy)]
pub(super) struct Key {
    pub size: [u32; 2],
    view: View,
    pub dpi: f64,
    geometry: Geometry,
    pressure: Pressure,
    aa: bool,
    layout: u64,
    paper_revision: u64,
    revision: u64,
}

impl Key {
    pub fn new(c: &Canvas, size: [u32; 2], dpi: f64, aa: bool) -> Self {
        Self {
            size,
            view: c.view,
            dpi,
            geometry: c.geometry(),
            pressure: c.pressure(),
            aa,
            layout: c.layout().id(),
            paper_revision: c.paper_revision(),
            revision: c.edit_revision(),
        }
    }
    pub fn same_prefix(self, other: Self) -> bool {
        self.layout == other.layout && self.revision == other.revision
    }
    pub fn object_change(self, next: Self, c: &Canvas) -> Option<stonenote_core::media::ObjectId> {
        let previous = Self {
            revision: self.revision,
            ..next
        };
        if self != previous {
            return None;
        }
        c.object_edit_since(self.revision)
    }
}

/// Screen-space clip shared by the paper and every ink pass. Coordinates
/// are half-open physical pixel bounds, even at fractional zoom and DPI.
#[derive(Clone, Copy)]
pub(super) struct Sheet {
    pub page: usize,
    pub clip: [u32; 4],
    pub view: View,
    completed: usize,
}
impl Sheet {
    fn new(c: &Canvas, key: Key, page: usize) -> Option<Self> {
        let [w, h] = key.size;
        let mut clip = [0, 0, w, h];
        let mut view = key.view;
        if let Some(rect) = c.layout().page(page) {
            view = rect.local_view(view);
            let a = view.screen([0.; 2]);
            let b = view.screen(rect.size);
            for i in 0..2 {
                let edge = |v: f64| (v * key.dpi - 0.5).ceil().clamp(0., key.size[i] as f64) as u32;
                clip[i] = edge(a[i]);
                clip[i + 2] = edge(b[i]);
                if clip[i] >= clip[i + 2] {
                    return None;
                }
            }
        }
        Some(Self {
            page,
            clip,
            view,
            completed: 0,
        })
    }
    fn rect(self, s: &Stroke, dpi: f64) -> Option<[u32; 4]> {
        let [a, b] = s.screen_bounds(self.view);
        self.clip_bounds(a, b, dpi)
    }
    fn clip_bounds(self, a: [f64; 2], b: [f64; 2], dpi: f64) -> Option<Rect> {
        let pad = 2.;
        let mut rect = [0; 4];
        for axis in 0..2 {
            let lo = ((a[axis] * dpi - pad).floor() as u32).max(self.clip[axis]);
            let hi = ((b[axis] * dpi + pad).ceil() as u32).min(self.clip[axis + 2]);
            if lo >= hi {
                return None;
            }
            rect[axis] = lo;
            rect[axis + 2] = hi;
        }
        Some(rect)
    }
}

pub(super) type Rect = [u32; 4];

pub(super) fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let rect = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
}

pub(super) struct Draw {
    pub id: StrokeId,
    pub page: usize,
    pub index: usize,
    pub blend: BlendMode,
    pub scissor: [u32; 4],
    pub first_segment: u32,
}

#[derive(Default)]
pub(super) struct Plan {
    pub sheets: Vec<Sheet>,
    pub draws: Vec<Draw>,
    pub batches: Vec<Range<usize>>,
    pub cameras: Vec<[[f32; 9]; 6]>,
    pub quads: Vec<[f32; 10]>,
    pub live: bool,
    // Display-only repairs use the previously visible prefix. Strokes that
    // just ended still compose exactly once, over the repaired background.
    prefix: Vec<(Sheet, usize, Rect)>,
    pub repairs: usize,
    pub repair_batches: usize,
    // A serial reference for tests: each mask gets the whole screen.
    #[cfg(test)]
    pub serial: bool,
}

impl Plan {
    // On the first media insertion build just the spatial metadata for
    // previously drawn ink. Ink-only documents pay no per-stroke index cost.
    pub fn index_completed(&mut self, c: &Canvas, dpi: f64) {
        self.prefix.clear();
        for &sheet in &self.sheets {
            for (i, stroke) in c.strokes_on(sheet.page)[..sheet.completed]
                .iter()
                .enumerate()
            {
                if let Some(rect) = sheet.rect(stroke, dpi) {
                    self.prefix.push((sheet, i, rect));
                }
            }
        }
    }

    pub fn rebuild_sheets(&mut self, c: &Canvas, key: Key) {
        self.prefix.clear();
        self.sheets.clear();
        let extent = key.size.map(|n| f64::from(n) / key.dpi);
        self.sheets.extend(
            c.layout()
                .visible(key.view, extent)
                .filter_map(|page| Sheet::new(c, key, page)),
        );
    }

    pub fn prepare(
        &mut self,
        c: &Canvas,
        key: Key,
        damage: &[Rect],
        track: bool,
        retained: Option<(StrokeId, usize)>,
        preview: Option<&stonenote_core::ElementPreview>,
    ) {
        self.draws.clear();
        self.batches.clear();
        self.cameras.clear();
        self.quads.clear();
        self.live = false;
        let [w, h] = key.size;
        let mut x = 0;
        let mut y = 0;
        let mut row = 0;
        let mut begin = 0;
        self.repairs = 0;
        self.repair_batches = 0;
        let repairs = damage
            .iter()
            .flat_map(|&area| {
                self.prefix.iter().filter_map(move |&(sheet, i, rect)| {
                    intersect(rect, area).map(|clip| (sheet, i, false, Some(clip)))
                })
            })
            .collect::<Vec<_>>();
        // Different sheets never overlap. Compose their completed prefixes
        // first, then the one live stroke, regardless of its page number.
        let active = c.writing_page();
        let live = self
            .sheets
            .iter()
            .find(|sheet| Some(sheet.page) == active)
            .map(|&sheet| (sheet, c.strokes_on(sheet.page).len() - 1, true, None));
        let history = self.sheets.iter_mut().flat_map(|sheet| {
            let start = sheet.completed;
            sheet.completed =
                c.strokes_on(sheet.page).len() - usize::from(Some(sheet.page) == active);
            let sheet = *sheet;
            (start..sheet.completed).map(move |i| (sheet, i, false, None))
        });
        for (sheet, i, is_live, repair) in repairs.into_iter().chain(history).chain(live) {
            if repair.is_none() && self.repairs != 0 && self.repair_batches == 0 {
                if begin < self.draws.len() {
                    self.batches.push(begin..self.draws.len());
                    begin = self.draws.len();
                }
                self.repair_batches = self.batches.len();
                (x, y, row) = (0, 0, 0);
            }
            let s = &c.strokes_on(sheet.page)[i];
            let motion =
                preview.filter(|p| p.members.contains(&stonenote_core::Element::Ink(s.id())));
            let delta = motion.map_or(stonenote_core::Transform::default(), |p| p.delta);
            let width_factor = if motion.is_some_and(|p| p.scale_width) {
                delta.scale()
            } else {
                1.
            };
            let rect = if motion.is_some() {
                let [[l, t], [r, b]] = s.bounds();
                let radius = s.style().brush.max_radius() * width_factor * sheet.view.zoom;
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for pt in [[l, t], [r, t], [l, b], [r, b]] {
                    let q = sheet.view.screen(delta.map(pt));
                    for j in 0..2 {
                        lo[j] = lo[j].min(q[j] - radius);
                        hi[j] = hi[j].max(q[j] + radius);
                    }
                }
                sheet.clip_bounds(lo, hi, key.dpi)
            } else {
                repair.or_else(|| sheet.rect(s, key.dpi))
            };
            #[cfg(test)]
            let rect = if self.serial { Some(sheet.clip) } else { rect };
            let Some([l, t, r, b]) = rect else {
                continue;
            };
            if repair.is_some() {
                self.repairs += 1;
            } else if track && !is_live {
                self.prefix.push((sheet, i, [l, t, r, b]));
            }
            let (width, height) = (r - l, b - t);
            let first_segment = retained
                // A prior batch would already have overwritten the retained mask.
                .filter(|(id, _)| {
                    repair.is_none() && self.draws.len() == self.repairs && *id == s.id()
                })
                .map_or(0, |(_, n)| n as u32);
            self.live = is_live;
            // The growing stroke stays in screen coordinates even when it
            // expands left/up. On pen-up, finish this same mask before reuse.
            let separate = self.live || first_segment != 0;
            #[cfg(test)]
            let separate = separate || self.serial;
            if x + width > w {
                x = 0;
                y += row;
                row = 0;
            }
            if separate || y + height > h {
                if begin < self.draws.len() {
                    self.batches.push(begin..self.draws.len());
                    begin = self.draws.len();
                }
                x = 0;
                y = 0;
                row = 0;
            }
            let (mx, my) = if separate { (l, t) } else { (x, y) };
            let dx = f64::from(mx) - f64::from(l);
            let dy = f64::from(my) - f64::from(t);
            let [ox, oy] = sheet.view.screen(delta.map(s.origin()));
            let style = s.style();
            let [red, green, blue] = style.rgb.map(|n| f32::from(n) / 255.);
            self.draws.push(Draw {
                id: s.id(),
                page: sheet.page,
                index: i,
                blend: style.blend,
                scissor: [mx, my, width, height],
                first_segment,
            });
            self.cameras.push(
                [[
                    (ox * key.dpi + dx) as f32,
                    (oy * key.dpi + dy) as f32,
                    (key.view.zoom * key.dpi * width_factor) as f32,
                    w as f32,
                    h as f32,
                    f32::from(key.geometry == Geometry::Tangent),
                    f32::from(key.aa),
                    (delta.axis()[0] * key.view.zoom * key.dpi) as f32,
                    (delta.axis()[1] * key.view.zoom * key.dpi) as f32,
                ]; 6],
            );
            self.quads.push([
                l as f32,
                t as f32,
                r as f32,
                b as f32,
                dx as f32,
                dy as f32,
                red,
                green,
                blue,
                f32::from(style.opacity) / 255.,
            ]);
            if separate {
                self.batches.push(begin..self.draws.len());
                begin = self.draws.len();
            } else {
                x += width;
                row = row.max(height);
            }
        }
        if begin < self.draws.len() {
            self.batches.push(begin..self.draws.len());
        }
        if self.repairs != 0 && self.repair_batches == 0 {
            self.repair_batches = self.batches.len();
        }
    }
}
