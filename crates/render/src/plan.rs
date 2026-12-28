//! Pack completed strokes in draw order. Coordinates here are physical pixels.
use std::ops::Range;
use stonenote_core::{BlendMode, Canvas, Stroke, StrokeId, View};
use stonenote_ink::{Geometry, Pressure};

#[derive(PartialEq, Clone, Copy)]
pub(super) struct Key {
    pub size: [u32; 2],
    view: View,
    dpi: f64,
    geometry: Geometry,
    pressure: Pressure,
    aa: bool,
    layout: u64,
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
            revision: c.edit_revision(),
        }
    }
    pub fn same_prefix(self, other: Self) -> bool {
        self.layout == other.layout && self.revision == other.revision
    }
}

/// Screen-space clip shared by the white paper and every ink pass. Coordinates
/// are half-open physical pixel bounds, even at fractional zoom and DPI.
#[derive(Clone, Copy)]
pub(super) struct Sheet {
    pub page: usize,
    pub clip: [u32; 4],
    view: View,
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
    pub cameras: Vec<[[f32; 7]; 6]>,
    pub quads: Vec<[f32; 10]>,
    pub live: bool,
    // A serial reference for tests: each mask gets the whole screen.
    #[cfg(test)]
    pub serial: bool,
}

impl Plan {
    pub fn prepare(
        &mut self,
        c: &Canvas,
        key: Key,
        rebuild: bool,
        retained: Option<(StrokeId, usize)>,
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
        if rebuild {
            self.sheets.clear();
            let extent = key.size.map(|n| f64::from(n) / key.dpi);
            self.sheets.extend(
                c.layout()
                    .visible(key.view, extent)
                    .filter_map(|page| Sheet::new(c, key, page)),
            );
        }
        // Different sheets never overlap. Compose their completed prefixes
        // first, then the one live stroke, regardless of its page number.
        let active = c.writing_page();
        let live = self
            .sheets
            .iter()
            .find(|sheet| Some(sheet.page) == active)
            .map(|&sheet| (sheet, c.strokes_on(sheet.page).len() - 1, true));
        let history = self.sheets.iter_mut().flat_map(|sheet| {
            let start = sheet.completed;
            sheet.completed =
                c.strokes_on(sheet.page).len() - usize::from(Some(sheet.page) == active);
            let sheet = *sheet;
            (start..sheet.completed).map(move |i| (sheet, i, false))
        });
        for (sheet, i, is_live) in history.chain(live) {
            let s = &c.strokes_on(sheet.page)[i];
            let rect = sheet.rect(s, key.dpi);
            #[cfg(test)]
            let rect = if self.serial { Some(sheet.clip) } else { rect };
            let Some([l, t, r, b]) = rect else {
                continue;
            };
            let (width, height) = (r - l, b - t);
            let first_segment = retained
                // A prior batch would already have overwritten the retained mask.
                .filter(|(id, _)| self.draws.is_empty() && *id == s.id())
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
            let [ox, oy] = sheet.view.screen(s.origin());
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
                    (key.view.zoom * key.dpi) as f32,
                    w as f32,
                    h as f32,
                    f32::from(key.geometry == Geometry::Tangent),
                    f32::from(key.aa),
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
    }
}
