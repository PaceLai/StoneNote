//! Internal V4 ink block. All numbers little-endian. CRC covers chunks.
//! META contains appearance, view and ordered sizes and styles (zero sizes = infinite).
//! One PAGE per surface, including empty ones. No Rust layouts on disk.
use super::*;
use crate::paper::{PaperColors, PaperPattern, PaperStyle};

use crate::{BlendMode, Point, Stroke};
use std::io::{Error, ErrorKind::InvalidData, Result};
use stonenote_ink::{Brush, Geometry};

// Tag, three RGB triples, opacity and six little-endian f32 dimensions.
pub(super) const PAPER_BYTES: usize = 1 + 9 + 1 + 6 * 4;
const SAMPLE_BYTES: usize = 33;
const PIECE_BYTES: usize = 38 + 32;
pub(crate) const LIMIT: usize = 1 << 30;

fn invalid() -> Error {
    Error::new(InvalidData, "文档数据损坏或不完整。")
}
fn check(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid()) }
}
fn size(n: usize) -> Result<()> {
    if n > LIMIT {
        return Err(Error::new(
            InvalidData,
            "文档超出当前版本的 1 GiB 文件上限。",
        ));
    }
    Ok(())
}
fn valid_point(p: Point) -> bool {
    p.iter().all(|v| v.abs() <= 1e30)
}
fn valid_view(view: View, gamma: f64) -> bool {
    valid_point(view.origin) && (0.05..=64.).contains(&view.zoom) && (0.25..=4.).contains(&gamma)
}
fn valid_width(min: f64, max: f64) -> bool {
    min > 0. && min <= max && max <= 1e6
}

/// Exact ink cost without copying or inspecting any samples. The same
/// overlapping support intervals as Writer::page share a sample group.
pub(super) fn ink_bytes(canvas: &Canvas) -> u64 {
    let mut total = 50 + 16 * canvas.layout().page_count() as u64;
    if canvas.layout().is_paged() {
        total += PAPER_BYTES as u64; // document default
    }
    for page in &canvas.document.contents {
        total += PAPER_BYTES as u64;
        total += 8;
        let mut previous = None;
        for stroke in page.ink.strokes() {
            let (raw, span) = stroke.path();
            let [a, b] = span.interval();
            let start = a as usize;
            let end = b.ceil() as usize;
            let extra = match previous {
                Some((ptr, last, prev)) if ptr == raw.as_ptr() && a > prev && start <= last => {
                    end - last
                }
                _ => {
                    total += 16;
                    end - start + 1
                }
            };
            total += PIECE_BYTES as u64 + SAMPLE_BYTES as u64 * extra as u64;
            previous = Some((raw.as_ptr(), end, b));
        }
    }
    total
}

#[derive(Default)]
struct Writer(Vec<u8>);
impl Writer {
    fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
    fn number(&mut self, v: f64) {
        self.0.extend(v.to_le_bytes());
    }
    fn point(&mut self, p: Point) {
        self.number(p[0]);
        self.number(p[1]);
    }
    fn chunk(&mut self, tag: &[u8; 4], body: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.0.extend(tag);
        let at = self.0.len();
        self.u32(0);
        body(self)?;
        size(self.0.len())?;
        let len = (self.0.len() - at - 4) as u32;
        self.0[at..at + 4].copy_from_slice(&len.to_le_bytes());
        Ok(())
    }
    fn paper(&mut self, style: PaperStyle, paged: bool) -> Result<()> {
        use PaperPattern::*;
        check(style.valid_for(paged))?;
        let (tag, fields) = match style.pattern {
            Blank => (0, [0.; 4]),
            Ruled => (1, [0.; 4]),
            Grid => (2, [0.; 4]),
            Dotted => (3, [0.; 4]),
            ChineseLetter {
                margin_mm,
                header_mm,
            } => (4, [margin_mm, header_mm, 0., 0.]),
            AmericanRuled { margin_mm } => (5, [margin_mm, 0., 0., 0.]),
            Cornell {
                margin_mm,
                header_mm,
                cue_mm,
                summary_mm,
            } => (6, [margin_mm, header_mm, cue_mm, summary_mm]),
        };
        self.0.push(tag);
        self.0.extend(style.colors.background);
        self.0.extend(style.colors.primary);
        self.0.extend(style.colors.accent);
        self.0.push(style.colors.opacity);
        for value in [style.spacing_mm, style.mark_mm].into_iter().chain(fields) {
            self.0.extend(value.to_le_bytes());
        }
        Ok(())
    }
    fn style(&mut self, style: StrokeStyle) -> Result<()> {
        let (tag, min, max) = match style.brush {
            Brush::Fixed { width } => (0, width, width),
            Brush::PressurePen { min, max } => (1, min, max),
        };
        check(valid_width(min, max))?;
        self.0.push(tag);
        self.number(min);
        self.number(max);
        self.0.extend(style.rgb);
        self.0.push(style.opacity);
        self.0.push(u8::from(style.blend == BlendMode::Multiply));
        Ok(())
    }

    // Cuts preserve ordering. Coalesce overlapping support ranges, retaining
    // each required sample once, without exporting erased interiors.
    fn page(&mut self, mut rest: &[Piece]) -> Result<()> {
        while let Some(first) = rest.first() {
            let start = first.span.interval()[0] as usize;
            let mut end = first.span.interval()[1].ceil() as usize;
            let mut n = 1;
            for next in &rest[1..] {
                let [a, b] = next.span.interval();
                // A pasted copy may revisit earlier samples of the same Arc.
                if !Arc::ptr_eq(&first.raw, &next.raw)
                    || a <= rest[n - 1].span.interval()[1]
                    || a as usize > end
                {
                    break;
                }
                end = b.ceil() as usize;
                n += 1;
            }
            let samples = &first.raw[start..=end];
            size(self.0.len() + 16 + SAMPLE_BYTES * samples.len() + PIECE_BYTES * n)?;
            self.u64(first.hz);
            self.u32(samples.len() as u32);
            self.u32(n as u32);
            for sample in samples {
                check(valid_point(sample.pos) && sample.pressure.is_none_or(f64::is_finite))?;
                self.point(sample.pos);
                self.u64(sample.time);
                self.0.push(u8::from(sample.pressure.is_some()));
                self.number(sample.pressure.unwrap_or_default());
            }
            for piece in &rest[..n] {
                self.point(piece.span.interval().map(|x| x - start as f64));
                self.style(piece.style)?;
                self.point(piece.transform.axis());
                self.point(piece.transform.offset());
            }
            rest = &rest[n..];
        }
        Ok(())
    }
}
pub(super) fn encode(doc: &Snapshot) -> Result<Vec<u8>> {
    let mut w = Writer::default();
    w.chunk(b"META", |w| {
        let a = doc.point.appearance;
        check(valid_view(doc.view, a.gamma))?;
        w.0.push(u8::from(a.nonlinear));
        w.number(a.gamma);
        w.0.push(u8::from(a.geometry == Geometry::Tangent));
        w.point(doc.view.origin);
        w.number(doc.view.zoom);
        w.u32(doc.sizes.len() as u32);
        let paged = !doc.sizes.is_empty();
        check(doc.default_paper.is_some() == paged && doc.papers.len() == doc.sizes.len().max(1))?;
        if let Some(style) = doc.default_paper {
            w.paper(style, true)?;
        }
        for page in &doc.sizes {
            check(valid_point(page.dimensions()))?;
            w.point(page.dimensions());
        }
        for &style in &doc.papers {
            w.paper(style, paged)?;
        }
        Ok(())
    })?;
    for page in &doc.pages {
        w.chunk(b"PAGE", |w| w.page(page))?;
    }
    size(w.0.len() + 4)?;
    w.u32(crc32fast::hash(&w.0));
    Ok(w.0)
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (value, rest) = self.0.split_at_checked(n).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(value)
    }
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| invalid())
    }
    fn count(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.bytes()?) as usize)
    }
    fn flag(&mut self) -> Result<bool> {
        match self.take(1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid()),
        }
    }
    fn number(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.bytes()?))
    }
    fn point(&mut self) -> Result<Point> {
        let p = [self.number()?, self.number()?];
        check(valid_point(p))?;
        Ok(p)
    }
    fn chunk(&mut self, tag: &[u8; 4]) -> Result<Self> {
        check(self.take(4)? == tag)?;
        let n = self.count()?;
        Ok(Self(self.take(n)?))
    }
    fn paper(&mut self, paged: bool) -> Result<PaperStyle> {
        use PaperPattern::*;
        let tag = self.take(1)?[0];
        let colors = PaperColors {
            background: self.bytes()?,
            primary: self.bytes()?,
            accent: self.bytes()?,
            opacity: self.take(1)?[0],
        };
        let mut fields = [0.; 6];
        for value in &mut fields {
            *value = f32::from_le_bytes(self.bytes()?);
        }
        let [
            spacing_mm,
            mark_mm,
            margin_mm,
            header_mm,
            cue_mm,
            summary_mm,
        ] = fields;
        let pattern = match tag {
            0..=3 if fields[2..] == [0.; 4] => [Blank, Ruled, Grid, Dotted][tag as usize],
            4 if fields[4..] == [0.; 2] => ChineseLetter {
                margin_mm,
                header_mm,
            },
            5 if fields[3..] == [0.; 3] => AmericanRuled { margin_mm },
            6 => Cornell {
                margin_mm,
                header_mm,
                cue_mm,
                summary_mm,
            },
            _ => return Err(invalid()),
        };
        let style = PaperStyle {
            pattern,
            colors,
            spacing_mm,
            mark_mm,
        };
        check(style.valid_for(paged))?;
        Ok(style)
    }
    fn style(&mut self) -> Result<StrokeStyle> {
        let pressure = self.flag()?;
        let [min, max] = self.point()?;
        check(valid_width(min, max))?;
        let brush = if pressure {
            Brush::PressurePen { min, max }
        } else {
            check(min == max)?;
            Brush::Fixed { width: min }
        };
        Ok(StrokeStyle {
            brush,
            rgb: self.bytes()?,
            opacity: self.take(1)?[0],
            blend: if self.flag()? {
                BlendMode::Multiply
            } else {
                BlendMode::Normal
            },
        })
    }
    fn page(&mut self, strokes: &mut Vec<Stroke>) -> Result<()> {
        while !self.0.is_empty() {
            let hz = u64::from_le_bytes(self.bytes()?);
            let len = self.count()?;
            let n = self.count()?;
            // Bound allocations by bytes actually present, even on 32-bit targets.
            check(
                hz > 0
                    && len > 0
                    && n > 0
                    && len <= self.0.len() / SAMPLE_BYTES
                    && n <= (self.0.len() - SAMPLE_BYTES * len) / PIECE_BYTES,
            )?;
            let mut samples = Vec::new();
            samples.try_reserve_exact(len).map_err(|_| invalid())?;
            for _ in 0..len {
                let pos = self.point()?;
                let time = u64::from_le_bytes(self.bytes()?);
                let has = self.flag()?;
                let p = self.number()?;
                check(p.is_finite() && (has || p == 0.))?;
                samples.push(RawSample {
                    pos,
                    time,
                    pressure: has.then_some(p),
                });
            }
            let raw = Arc::new(samples);
            let mut previous = -1.;
            for _ in 0..n {
                let [a, b] = self.point()?;
                check(a > previous)?;
                let span = Span::checked(len, a, b).ok_or_else(invalid)?;
                let mut s = Stroke::restore(self.style()?, hz, Arc::clone(&raw), span);
                s.transform =
                    crate::Transform::new(self.point()?, self.point()?).ok_or_else(invalid)?;
                strokes.push(s);
                previous = b;
            }
        }
        Ok(())
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Canvas> {
    size(bytes.len())?;
    check(bytes.len() >= 4)?;
    let (body, crc) = bytes.split_at(bytes.len() - 4);
    let mut r = Reader(body);
    check(crc32fast::hash(body).to_le_bytes() == crc)?;
    let mut meta = r.chunk(b"META")?;
    let nonlinear = meta.flag()?;
    let gamma = meta.number()?;
    let geometry = if meta.flag()? {
        Geometry::Tangent
    } else {
        Geometry::Projected
    };
    let view = View {
        origin: meta.point()?,
        zoom: meta.number()?,
    };
    check(valid_view(view, gamma))?;
    let count = meta.count()?;
    // One style for the infinite surface or a default plus one per sheet.
    let remaining = meta.0.len().checked_sub(PAPER_BYTES).ok_or_else(invalid)?;
    check(
        remaining.is_multiple_of(16 + PAPER_BYTES)
            && count == remaining / (16 + PAPER_BYTES)
            && count.max(1) <= r.0.len() / 8,
    )?;
    let mut c = if count == 0 {
        Canvas::default()
    } else {
        let default_paper = meta.paper(true)?;
        let mut sizes = Vec::with_capacity(count);
        for _ in 0..count {
            sizes.push(PageSize::new(meta.point()?).ok_or_else(invalid)?);
        }
        let mut canvas = Canvas::paged(&sizes).ok_or_else(invalid)?;
        canvas.document.default_paper = default_paper;
        canvas
    };
    for page in c.document.contents_mut() {
        page.paper = meta.paper(count != 0)?;
        r.chunk(b"PAGE")?.page(&mut page.ink.strokes)?;
    }
    check(meta.0.is_empty() && r.0.is_empty())?;
    c.view = view;
    c.changed(0);
    c.appearance = Appearance {
        nonlinear,
        gamma,
        geometry,
    };
    c.saved = c.save_point();
    Ok(c)
}
