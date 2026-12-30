//! Bounded CPU work for one display. Only the owner thread touches the LRU.
//! One outstanding request, including completed work awaiting collection.
//! The owner chooses the next miss from the latest viewport, never a FIFO
//! of obsolete zoom levels. A new worker also starts a new font-policy epoch.
use super::{Error, Limits, SourceKey, decode, pdf};
use std::{collections::HashMap, sync::mpsc, time::Duration};
use stonenote_core::{
    Point,
    media::{Kind, Source},
};

const PAD: u32 = 2;
pub const EDGE: u32 = 512 - 2 * PAD;
const CPU_BYTES: usize = 32 << 20;
const SCRATCH_BYTES: usize = 16 << 20;
pub const MAX_SIDE: u32 = 1 << 20;

/// A tile's full pixel grid, disjoint interior and padded sampling window.
/// The grid encodes both resolution and rounding, including non-square pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    full: [u32; 2],
    origin: [u32; 2],
}
impl Tile {
    /// Half-open visible source rectangle, normalized to the original.
    pub fn visible(full: [u32; 2], [lo, hi]: [Point; 2]) -> impl Iterator<Item = Self> {
        let range = |i: usize| {
            let n = full[i].min(MAX_SIDE) as f64;
            let a = (lo[i].clamp(0., 1.) * n).floor() as u32;
            let b = (hi[i].clamp(0., 1.) * n).ceil() as u32;
            a / EDGE..b.div_ceil(EDGE)
        };
        let xs = range(0);
        range(1).flat_map(move |y| {
            xs.clone().map(move |x| Self {
                full,
                origin: [x * EDGE, y * EDGE],
            })
        })
    }
    pub fn full(self) -> [u32; 2] {
        self.full
    }
    pub fn interior(self) -> [[u32; 2]; 2] {
        [
            self.origin,
            std::array::from_fn(|i| (self.origin[i] + EDGE).min(self.full[i])),
        ]
    }
    pub fn window(self) -> [[u32; 2]; 2] {
        let start = self.origin.map(|n| n.saturating_sub(PAD));
        let size =
            std::array::from_fn(|i| (self.origin[i] + EDGE + PAD).min(self.full[i]) - start[i]);
        [start, size]
    }
    pub fn bytes(self) -> usize {
        bytes(self.window()[1])
    }
}

fn bytes([w, h]: [u32; 2]) -> usize {
    (w as usize).saturating_mul(h as usize).saturating_mul(4)
}

/// None requests validated source dimensions, without rasterizing a PDF.
pub type Key = (SourceKey, Option<Tile>);
pub type Completion = (Key, Result<Point, Error>);
type Reply = (Result<Output, Error>, Vec<Completion>);
pub const PROBE_BATCH: usize = 32;
struct Job {
    source: Source,
    tile: Option<Tile>,
    headers: Vec<Source>,
}
struct Output {
    extent: Point,
    pixels: Vec<u8>,
}

/// A wake callback may signal an event, but must never edit the scene.
/// Dropping the owner disconnects the worker without waiting on a decoder.
pub struct Worker {
    tx: mpsc::SyncSender<Job>,
    rx: mpsc::Receiver<Reply>,
    active: Option<Key>,
    cancelled: bool,
    cache: HashMap<Key, (Output, u64)>,
    tick: u64,
    bytes: usize,
}
impl Worker {
    pub fn new(wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (tx, jobs) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                let mut next = None;
                while let Some(job) = next.take().or_else(|| jobs.recv().ok()) {
                    next = process(job, &jobs, &results, &wake);
                }
            })?;
        Ok(Self {
            tx,
            rx,
            active: None,
            cancelled: false,
            cache: HashMap::new(),
            tick: 0,
            bytes: 0,
        })
    }
    pub fn active(&self) -> Option<Key> {
        self.active
    }
    pub fn cancel(&mut self) {
        self.cancelled = self.active.is_some();
    }
    pub fn submit(&mut self, source: &Source, tile: Option<Tile>) -> bool {
        self.send(source, tile, &[])
    }
    /// Amortize host wakeups over a bounded batch of inexpensive headers.
    /// Keep PDF open/parse jobs individually cancellable.
    pub fn probe(&mut self, sources: &[Source]) -> bool {
        let Some((first, rest)) = sources.split_first() else {
            return false;
        };
        if sources.len() > PROBE_BATCH || rest.iter().any(|s| s.resource().kind() != Kind::Image) {
            return false;
        }
        self.send(first, None, rest)
    }
    fn send(&mut self, source: &Source, tile: Option<Tile>, headers: &[Source]) -> bool {
        if self.active.is_some() {
            return false;
        }
        if self
            .tx
            .try_send(Job {
                source: source.clone(),
                tile,
                headers: headers.to_vec(),
            })
            .is_err()
        {
            return false;
        }
        self.active = Some((source.into(), tile));
        true
    }
    /// Cancel obsolete work before polling. A late completion cannot populate
    /// either cache, even when a document switches away and back to the same PDF.
    pub fn poll(&mut self) -> Vec<Completion> {
        let Some(key) = self.active else {
            return vec![];
        };
        let (result, mut done) = match self.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return vec![],
            Err(mpsc::TryRecvError::Disconnected) => (Err(Error::Invalid), vec![]),
        };
        self.active = None;
        if std::mem::take(&mut self.cancelled) {
            return vec![];
        }
        done.push((
            key,
            result.map(|out| {
                let extent = out.extent;
                if key.1.is_some() {
                    self.store(key, out);
                }
                extent
            }),
        ));
        done
    }
    fn store(&mut self, key: Key, out: Output) {
        if let Some((old, _)) = self.cache.remove(&key) {
            self.bytes -= old.pixels.len();
        }
        while self.bytes + out.pixels.len() > CPU_BYTES || self.cache.len() >= 256 {
            let oldest = *self
                .cache
                .iter()
                .min_by_key(|(_, (_, time))| *time)
                .unwrap()
                .0;
            self.bytes -= self.cache.remove(&oldest).unwrap().0.pixels.len();
        }
        self.bytes += out.pixels.len();
        self.tick += 1;
        self.cache.insert(key, (out, self.tick));
    }
    pub fn pixels(&mut self, key: Key) -> Option<&[u8]> {
        let (out, time) = self.cache.get_mut(&key)?;
        self.tick += 1;
        *time = self.tick;
        Some(&out.pixels)
    }
    /// Reuse validated dimensions when rebuilding a GPU cache.
    pub fn extents(&self) -> impl Iterator<Item = (SourceKey, Point)> + '_ {
        self.cache.iter().map(|(k, (out, _))| (k.0, out.extent))
    }
    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }
}

// Keep a single original open for adjacent requests. Idle timeout also drops
// Hayro's document-local resources and the last whole-page scratch raster.
fn process(
    mut job: Job,
    jobs: &mpsc::Receiver<Job>,
    results: &mpsc::SyncSender<Reply>,
    wake: &impl Fn(),
) -> Option<Job> {
    let key = SourceKey::from(&job.source);
    let limits = Limits::default();
    let mut headers = job
        .headers
        .drain(..)
        .map(|src| {
            let size = std::panic::catch_unwind(|| {
                if src.resource().bytes().len() > limits.input_bytes {
                    return Err(Error::Limit);
                }
                super::image_extent(src.resource().bytes(), limits)
            })
            .unwrap_or(Err(Error::Invalid));
            ((SourceKey::from(&src), None), size)
        })
        .collect();
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let source = &job.source;
        if source.resource().bytes().len() > limits.input_bytes {
            return Err(Error::Limit);
        }
        match source.resource().kind() {
            Kind::Image => Ok((
                super::image_extent(source.resource().bytes(), limits)?,
                None,
            )),
            Kind::Pdf { pages } => {
                let pdf = pdf::open(source, pages)?;
                Ok((pdf::extent(&pdf, source)?, Some(pdf)))
            }
        }
    }))
    .unwrap_or(Err(Error::Invalid));
    let mut band: Option<Band> = None;
    let (extent, doc) = match opened {
        Ok(data) => data,
        Err(error) => {
            results.send((Err(error), headers)).ok()?;
            wake();
            return None;
        }
    };
    let renderer = doc.as_ref().map(pdf::Renderer::new);
    loop {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let source = &job.source;
            let Some(tile) = job.tile else {
                return Ok(Output {
                    extent,
                    pixels: vec![],
                });
            };
            let full = tile.full;
            if full.iter().any(|&n| n == 0 || n > MAX_SIDE) {
                return Err(Error::Limit);
            }
            let [start, size] = tile.window();
            if let Some(painter) = &renderer {
                // Translating the X origin can change nearest-neighbour PDF
                // image samples far from a seam. Keep X=0 for every grid
                // within the reference width, reusing a row of adjacent tiles.
                if full[0] > limits.max_side {
                    band = None;
                    return Ok(Output {
                        extent,
                        pixels: painter.region(source, full, start, size)?,
                    });
                }
                let (y, h) = if bytes(full) <= SCRATCH_BYTES && full[1] <= limits.max_side {
                    (0, full[1])
                } else {
                    (start[1], size[1])
                };
                if band.as_ref().is_none_or(|b| b.full != full || b.y != y) {
                    band = None;
                    let pixels = painter.region(source, full, [0, y], [full[0], h])?;
                    band = Some(Band { full, y, pixels });
                }
            } else {
                if band.is_none() {
                    let r = decode(source, 1., limits)?;
                    band = Some(Band {
                        full: r.size,
                        y: 0,
                        pixels: r.rgba,
                    });
                }
                let original = band.as_ref().unwrap();
                if original.full != full {
                    if full.iter().any(|&n| n > EDGE) {
                        return Err(Error::Invalid);
                    }
                    return Ok(Output {
                        extent,
                        pixels: original.preview(full),
                    });
                }
            }
            let b = band.as_ref().unwrap();
            if b.full != full {
                return Err(Error::Invalid);
            }
            Ok(Output {
                extent,
                pixels: b.cut(tile),
            })
        }));
        let failed = result.is_err();
        results
            .send((
                result.unwrap_or(Err(Error::Invalid)),
                std::mem::take(&mut headers),
            ))
            .ok()?;
        wake();
        if failed {
            return None;
        }
        job = match jobs.recv_timeout(Duration::from_secs(2)) {
            Ok(j) if j.headers.is_empty() && SourceKey::from(&j.source) == key => j,
            Ok(j) => return Some(j),
            Err(_) => return None,
        };
    }
}

struct Band {
    full: [u32; 2],
    y: u32,
    pixels: Vec<u8>,
}

impl Band {
    fn preview(&self, [w, h]: [u32; 2]) -> Vec<u8> {
        // Premultiplied channels must be averaged together. Borrow the
        // original pixels to avoid another full-size image allocation.
        let image = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
            self.full[0],
            self.full[1],
            self.pixels.as_slice(),
        )
        .unwrap();
        image::imageops::thumbnail(&image, w, h).into_raw()
    }

    fn cut(&self, tile: Tile) -> Vec<u8> {
        let [[x, y], [w, h]] = tile.window();
        let mut out = Vec::with_capacity(tile.bytes());
        for row in y..y + h {
            let start = ((row - self.y) as usize * tile.full[0] as usize + x as usize) * 4;
            out.extend_from_slice(&self.pixels[start..start + w as usize * 4]);
        }
        out
    }
}
