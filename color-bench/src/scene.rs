use std::ops::Range;
use stonenote_ink::{BrushPoint, Segment};

pub type Rgba = [f32; 4];
pub const DARK: Rgba = [0.09, 0.11, 0.14, 1.];
const RED: Rgba = [1., 0., 0., 1.];
const BLUE: Rgba = [0., 0., 1., 1.];
const WASH: Rgba = [0., 0.6, 1., 0.30];
const YELLOW: Rgba = [1., 0.88, 0., 0.65];

pub struct Stroke {
    pub segments: Range<u32>,
    pub rect: [u32; 4],
    pub color: Rgba,
    pub multiply: bool,
}

pub struct Scene {
    pub size: [u32; 2],
    pub strokes: Vec<Stroke>,
    pub rows: Vec<[f32; 8]>,
}

impl Scene {
    fn new(size: [u32; 2]) -> Self {
        Self {
            size,
            strokes: vec![],
            rows: vec![],
        }
    }
    fn stroke(&mut self, color: Rgba, multiply: bool, points: impl IntoIterator<Item = [f32; 3]>) {
        let first = self.rows.len() as u32;
        let [w, h] = self.size;
        let mut rect = [w, h, 0, 0];
        let mut prev = None;
        for [x, y, width] in points {
            let end = BrushPoint {
                pos: [x as f64, y as f64],
                width,
            };
            let seg = Segment {
                start: prev.replace(end).unwrap_or(end),
                end,
            };
            let [[ax, ay, ar], [bx, by, br]] = seg.local_discs([0., 0.]);
            let [tx, ty] = seg.external_tangent().unwrap_or([0., 0.]);
            self.rows.push([ax, ay, ar, bx, by, br, tx, ty]);
            let pad = width * 0.5 + 2.;
            rect[0] = rect[0].min((x - pad).floor() as u32);
            rect[1] = rect[1].min((y - pad).floor() as u32);
            rect[2] = rect[2].max(((x + pad).ceil() as u32).min(w));
            rect[3] = rect[3].max(((y + pad).ceil() as u32).min(h));
        }
        assert!(first < self.rows.len() as u32 && rect[2] > rect[0] && rect[3] > rect[1]);
        self.strokes.push(Stroke {
            segments: first..self.rows.len() as u32,
            rect,
            color,
            multiply,
        });
    }

    pub fn diagnostic() -> Self {
        let mut s = Self::new([768, 192]);
        // Opposite drawing orders.
        for (cx, a, b) in [(64., RED, BLUE), (192., BLUE, RED)] {
            s.stroke(a, false, [[cx - 45., 52., 22.], [cx + 45., 140., 22.]]);
            s.stroke(b, false, [[cx + 45., 52., 22.], [cx - 45., 140., 22.]]);
        }
        // Same 30% ink, first one self-intersecting stroke, then two strokes.
        s.stroke(
            WASH,
            false,
            [
                [276., 52., 20.],
                [364., 140., 20.],
                [364., 52., 20.],
                [276., 140., 20.],
            ],
        );
        s.stroke(WASH, false, [[404., 52., 20.], [492., 140., 20.]]);
        s.stroke(WASH, false, [[492., 52., 20.], [404., 140., 20.]]);
        // One tap vs 32 overlapping samples. Thin edges and a pressure ramp.
        for (y, n) in [(57., 1), (103., 32)] {
            s.stroke(WASH, false, std::iter::repeat_n([576., y, 36.], n));
        }
        s.stroke(DARK, false, [[524., 139., 0.6], [628., 139., 0.6]]);
        s.stroke(DARK, false, [[524., 158., 0.6], [628., 158., 16.]]);
        // Normal and multiply over a black line.
        s.stroke(
            [0., 0., 0., 1.],
            false,
            [[704., 30., 11.], [704., 162., 11.]],
        );
        for (y, m) in [(65., false), (127., true)] {
            s.stroke(YELLOW, m, [[662., y, 31.], [746., y, 31.]]);
        }
        s
    }

    pub fn writing(size: [u32; 2], n: usize, dense: bool) -> Self {
        let mut s = Self::new(size);
        let [w, h] = size.map(|v| v as f32);
        let colors = [
            DARK,
            [0.18, 0.36, 0.89, 1.],
            [0.82, 0.11, 0.19, 1.],
            WASH,
            YELLOW,
        ];
        for i in 0..n {
            let x = 12. + ((i * 79) as f32 % (w - 125.));
            let y = 39. + ((i * 1777) as f32 % (h - 78.));
            let shade = if i % 13 == 0 { 4 } else { i % 4 };
            let len = if dense { w * 0.40 } else { 68. };
            let x = if dense { x * 0.55 } else { x };
            let amplitude = if dense { h * 0.21 } else { 17. };
            let y = if dense { h * 0.25 + 0.50 * y } else { y };
            s.stroke(
                colors[shade],
                shade == 4,
                (0..32).map(|k| {
                    let t = k as f32 / 31.;
                    let phase = t * 12. + (i % 11) as f32;
                    [
                        x + len * t,
                        y + amplitude * phase.sin(),
                        if shade >= 3 {
                            10.
                        } else {
                            2.8 + phase.cos() * 2.2
                        },
                    ]
                }),
            );
        }
        // The final stroke grows one sample per frame.
        s.stroke(
            WASH,
            false,
            (0..96).map(|k| {
                let t = k as f32 / 95.;
                [
                    0.20 * w + 0.5 * w * t,
                    h * 0.5 + 48. * (t * 21.).sin(),
                    13. + 3. * (t * 32.).sin(),
                ]
            }),
        );
        s
    }
}
