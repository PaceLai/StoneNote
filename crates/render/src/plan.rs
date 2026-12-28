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
    // The ID disambiguates canvases with equal document-local revisions.
    first: Option<StrokeId>,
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
            first: c.strokes().first().map(Stroke::id),
            revision: c.edit_revision(),
        }
    }
    pub fn same_prefix(self, other: Self) -> bool {
        self.first == other.first && self.revision == other.revision
    }
    fn rect(self, s: &Stroke) -> Option<[u32; 4]> {
        let [a, b] = s.screen_bounds(self.view);
        let pad = 2.;
        let mut rect = [0; 4];
        for axis in 0..2 {
            let limit = f64::from(self.size[axis]);
            let lo = (a[axis] * self.dpi - pad).floor().clamp(0., limit) as u32;
            let hi = (b[axis] * self.dpi + pad).ceil().clamp(0., limit) as u32;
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
    pub index: usize,
    pub blend: BlendMode,
    pub scissor: [u32; 4],
    pub first_segment: u32,
}

#[derive(Default)]
pub(super) struct Plan {
    pub draws: Vec<Draw>,
    pub pages: Vec<Range<usize>>,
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
        start: usize,
        retained: Option<(StrokeId, usize)>,
    ) {
        self.draws.clear();
        self.pages.clear();
        self.cameras.clear();
        self.quads.clear();
        self.live = false;
        let [w, h] = key.size;
        let mut x = 0;
        let mut y = 0;
        let mut row = 0;
        let mut begin = 0;
        let completed = c.completed_count();
        for (i, s) in c.strokes().iter().enumerate().skip(start) {
            let rect = key.rect(s);
            #[cfg(test)]
            let rect = if self.serial {
                Some([0, 0, w, h])
            } else {
                rect
            };
            let Some([l, t, r, b]) = rect else {
                continue;
            };
            let (width, height) = (r - l, b - t);
            let first_segment = retained
                .filter(|(id, _)| *id == s.id())
                .map_or(0, |(_, n)| n as u32);
            self.live = i == completed;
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
                    self.pages.push(begin..self.draws.len());
                    begin = self.draws.len();
                }
                x = 0;
                y = 0;
                row = 0;
            }
            let (mx, my) = if separate { (l, t) } else { (x, y) };
            let dx = f64::from(mx) - f64::from(l);
            let dy = f64::from(my) - f64::from(t);
            let [ox, oy] = key.view.screen(s.origin());
            let style = s.style();
            let [red, green, blue] = style.rgb.map(|n| f32::from(n) / 255.);
            self.draws.push(Draw {
                id: s.id(),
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
                self.pages.push(begin..self.draws.len());
                begin = self.draws.len();
            } else {
                x += width;
                row = row.max(height);
            }
        }
        if begin < self.draws.len() {
            self.pages.push(begin..self.draws.len());
        }
    }
}
