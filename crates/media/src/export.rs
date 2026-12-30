//! Worker-only transparent selection export. Compositing is premultiplied
//! until PNG encoding. Never include the camera, paper or feedback overlays.
use crate::{Limits, decode, image_extent, pdf};
use image::{ImageEncoder, codecs::png::PngEncoder};
use std::{fs::File, io::BufWriter, path::Path};
use stonenote_core::{
    BlendMode, Fragment, Point,
    media::{Import, Kind},
};
use stonenote_ink::{Geometry, Segment};

const INVALID: &str = "无法渲染选中的图片或 PDF，原内容已保留。";
pub fn measure(f: &Fragment) -> Result<(), String> {
    for o in f.canvas().media(0).unwrap().objects() {
        let s = o.source();
        if s.known_extent().is_some() {
            continue;
        }
        let r = s.resource();
        let extents = match r.kind() {
            Kind::Image => vec![image_extent(r.bytes(), Limits::default()).map_err(|_| INVALID)?],
            Kind::Pdf { pages } => {
                let doc = pdf::open(s, pages).map_err(|_| INVALID)?;
                (0..pages)
                    .map(|i| pdf::page_extent(&doc, i))
                    .collect::<Result<_, _>>()
                    .map_err(|_| INVALID)?
            }
        };
        Import::new(r.clone(), extents);
    }
    Ok(())
}

fn over(dst: &mut [u8; 4], src: [u8; 4], multiply: bool) {
    let alpha = u32::from(src[3]);
    let back = u32::from(dst[3]);
    for i in 0..4 {
        let d = u32::from(dst[i]);
        let factor = if multiply && i < 3 {
            255 - back + d
        } else {
            255
        };
        dst[i] = ((u32::from(src[i]) * factor + d * (255 - alpha) + 127) / 255).min(255) as u8;
    }
}
struct Surface {
    start: Point,
    scale: f64,
    w: usize,
    h: usize,
    pixels: Vec<[u8; 4]>,
}
impl Surface {
    fn pixel(&self, p: Point) -> Point {
        std::array::from_fn(|i| (p[i] - self.start[i]) * self.scale)
    }
    fn paint(&mut self, o: &stonenote_core::media::Object) -> Result<(), String> {
        let s = o.source();
        let e = s.known_extent().ok_or(INVALID)?;
        let p = o.placement();
        let axis = p.x_axis[0]
            .hypot(p.x_axis[1])
            .max(p.y_axis[0].hypot(p.y_axis[1]));
        let scale = (axis * self.scale).min(4096. / e[0].max(e[1]));
        let raster = decode(s, scale, Limits::default()).map_err(|_| INVALID)?;
        let [w, h] = raster.size().map(|v| v as usize);
        let rgba = raster.pixels().as_chunks::<4>().0;
        let [a, b] = p.crop.unwrap_or([[0.; 2], e]);
        let mut lo = [usize::MAX; 2];
        let mut hi = [0; 2];
        for x in [a[0], b[0]] {
            for y in [a[1], b[1]] {
                let pos = self.pixel(p.map([x, y]));
                for i in 0..2 {
                    lo[i] = lo[i].min(pos[i] as usize);
                    hi[i] = hi[i].max(pos[i].ceil() as usize);
                }
            }
        }
        for y in lo[1]..hi[1].min(self.h) {
            for x in lo[0]..hi[0].min(self.w) {
                let world =
                    std::array::from_fn(|i| self.start[i] + ([x, y][i] as f64 + 0.5) / self.scale);
                let Some(q) = p.unmap(world) else { continue };
                if (0..2).any(|i| q[i] < a[i].max(0.) || q[i] >= b[i].min(e[i])) {
                    continue;
                }
                let sample = |i: usize, n: usize| {
                    let t = (q[i] * n as f64 / e[i] - 0.5).clamp(0., (n - 1) as f64);
                    (t as usize, (t as usize + 1).min(n - 1), t.fract())
                };
                let (l, r, u) = sample(0, w);
                let (t, b, v) = sample(1, h);
                let color = std::array::from_fn(|k| {
                    let row = |j: usize| {
                        f64::from(rgba[j * w + l][k]) * (1. - u) + f64::from(rgba[j * w + r][k]) * u
                    };
                    (row(t) * (1. - v) + row(b) * v).round() as u8
                });
                over(&mut self.pixels[y * self.w + x], color, false);
            }
        }
        Ok(())
    }
    // The same projected and external tangent envelopes as geometry.wgsl.
    fn coverage(&self, s: Segment, geometry: Geometry, mask: &mut [u8], dirty: &mut Vec<u32>) {
        let [x, y] = self.pixel(s.start.pos);
        let [u, v] = self.pixel(s.end.pos);
        let a = f64::from(s.start.width) * 0.5 * self.scale;
        let b = f64::from(s.end.width) * 0.5 * self.scale;
        let (dx, dy) = (u - x, v - y);
        let len = dx.hypot(dy);
        let tangent = s.external_tangent().map(|p| p.map(f64::from));
        let x0 = ((x - a).min(u - b) - 1.) as usize;
        let x1 = (((x + a).max(u + b) + 1.) as usize).min(self.w);
        for j in
            ((y - a).min(v - b) - 1.) as usize..(((y + a).max(v + b) + 1.) as usize).min(self.h)
        {
            // Clip a long diagonal to this scanline's swept strip before
            // evaluating individual pixels. The endpoint boxes bound caps.
            let (left, right) = if dy.abs() > 1. {
                let y0 = j as f64 + 0.5 - y;
                let pad = a.max(b) + 1.;
                let near = x + dx * ((y0 - pad) / dy).clamp(0., 1.);
                let far = x + dx * ((y0 + pad) / dy).clamp(0., 1.);
                (
                    x0.max((near.min(far) - pad) as usize),
                    x1.min((near.max(far) + pad).ceil() as usize),
                )
            } else {
                (x0, x1)
            };
            for i in left..right {
                let (px, py) = (i as f64 + 0.5 - x, j as f64 + 0.5 - y);
                let caps = || (px.hypot(py) - a).min((px - dx).hypot(py - dy) - b);
                let d = if geometry == Geometry::Projected {
                    let t = ((px * dx + py * dy) / (len * len).max(1e-6)).clamp(0., 1.);
                    caps().min((px - dx * t).hypot(py - dy * t) - a - (b - a) * t)
                } else if let Some([tx, ty]) = tangent {
                    let run = (px * dx + py * dy) / len;
                    let side = (py * dx - px * dy).abs() / len;
                    let along = run * tx + side * ty;
                    if along <= 0. || along >= len * tx {
                        caps()
                    } else {
                        side * tx - run * ty - a
                    }
                } else {
                    caps()
                };
                let value = ((0.5 - d) * 255.).round() as u8;
                let k = j * self.w + i;
                if value > mask[k] {
                    if mask[k] == 0 {
                        dirty.push(k as u32)
                    }
                    mask[k] = value;
                }
            }
        }
    }
}
pub fn export_png(f: &Fragment, path: &Path) -> Result<(), String> {
    measure(f)?;
    let c = f.canvas();
    let [start, end] = f.bounds(c.pressure()).ok_or(INVALID)?;
    let size: Point = std::array::from_fn(|i| end[i] - start[i]);
    let scale = 2f64
        .min(4096. / size[0].max(size[1]))
        .min((8_000_000. / (size[0] * size[1])).sqrt());
    let [w, h] = size.map(|n| (n * scale).ceil().clamp(1., 4096.) as usize);
    let mut out = Surface {
        start,
        scale,
        w,
        h,
        pixels: vec![[0; 4]; w * h],
    };
    for o in c.media(0).unwrap().objects() {
        out.paint(o)?
    }
    let mut mask = vec![0u8; w * h];
    let mut dirty = Vec::new();
    for s in c.strokes_on(0) {
        s.for_each_segment(s.pipeline(c.pressure()), 0, |seg| {
            out.coverage(seg, c.geometry(), &mut mask, &mut dirty)
        });
        let style = s.style();
        for i in dirty.drain(..) {
            let m = std::mem::take(&mut mask[i as usize]);
            let a = (u16::from(m) * u16::from(style.opacity) + 127) / 255;
            let [r, g, b] = style.rgb.map(|v| ((u16::from(v) * a + 127) / 255) as u8);
            over(
                &mut out.pixels[i as usize],
                [r, g, b, a as u8],
                style.blend == BlendMode::Multiply,
            );
        }
    }
    for p in &mut out.pixels {
        let a = u16::from(p[3]);
        for v in &mut p[..3] {
            *v = (u16::from(*v) * 255 + a / 2)
                .checked_div(a)
                .unwrap_or(0)
                .min(255) as u8;
        }
    }
    use std::io::Write;
    let mut buf = BufWriter::new(File::create_new(path).map_err(|e| e.to_string())?);
    PngEncoder::new(&mut buf)
        .write_image(
            out.pixels.as_flattened(),
            w as u32,
            h as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    buf.flush().map_err(|e| e.to_string())
}
