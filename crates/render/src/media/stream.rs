use super::MediaView;
use super::{Layer, Scene, Sheet};
use std::collections::{HashMap, HashSet};
use stonenote_core::{
    Canvas, Point,
    media::{Kind, ObjectId, Placement, Source},
};
use stonenote_media::{
    SourceKey,
    tiles::{EDGE, Key, MAX_SIDE, PROBE_BATCH, Tile, Worker},
};
use wgpu::{Device, Queue};

const GPU_BYTES: usize = 64 << 20;
const UPLOAD_BYTES: usize = 1 << 20;
const MAX_REQUESTS: usize = 256;

// Every image tile needs the same complete decode. Retrying bad pixel
// data once per cell can cost dozens of full decodes for a single PNG.
// PDF detail regions can fail independently.
fn failure_key(key: Key) -> Key {
    if key.0.kind() == Kind::Image {
        (key.0, None)
    } else {
        key
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct MediaStatus {
    pub uploaded: usize,
    pub gpu_bytes: usize,
    pub cached_bytes: usize,
    /// Work is in flight. Wait for the wake callback, do not spin.
    pub waiting: bool,
    /// More cached tiles can be uploaded on the next frame.
    pub needs_frame: bool,
    pub failed: usize,
    pub limited: bool,
}

impl Scene {
    /// Opt in on the owning thread. Re-enable to invalidate font settings or
    /// transfer to another surface. Each worker has private completion channels.
    pub fn enable_media(&mut self, wake: impl Fn() + Send + 'static) -> std::io::Result<()> {
        let worker = Worker::new(wake)?;
        let mut layer = Layer::new(&self.device, self.composite.format);
        layer.stream = Some(Stream {
            worker,
            wanted: vec![],
            probes: vec![],
            extents: HashMap::new(),
            failed: HashSet::new(),
            targets: HashMap::new(),
            generation: None,
            tick: 0,
            status: MediaStatus::default(),
        });
        self.media = Some(layer);
        self.cache.key = None;
        Ok(())
    }

    pub fn media_status(&self) -> MediaStatus {
        self.media
            .as_ref()
            .and_then(|layer| layer.stream.as_ref())
            .map_or(MediaStatus::default(), |s| s.status)
    }
}

pub(super) struct Target {
    pub full: [u32; 2],
    pub preview: Tile,
    pub region: [Point; 2],
}

impl Target {
    fn new(
        kind: Kind,
        p: Placement,
        zoom: f64,
        extent: Point,
        region: [Point; 2],
        edge: u32,
    ) -> Self {
        let longest = extent[0].max(extent[1]);
        let grid =
            |scale: f64| extent.map(|n| (n * scale).ceil().clamp(1., MAX_SIDE as f64) as u32);
        let full = match kind {
            Kind::Image => extent.map(|n| (n as u32).clamp(1, MAX_SIDE)),
            Kind::Pdf { .. } => {
                let length = |[x, y]: Point| x.hypot(y);
                let density = length(p.x_axis).max(length(p.y_axis)) * zoom;
                grid(
                    2f64.powf(density.log2().ceil())
                        .min(MAX_SIDE as f64 / longest),
                )
            }
        };
        let small = if full.iter().all(|&n| n <= edge) {
            full
        } else {
            grid(edge as f64 / longest).map(|n| n.min(edge))
        };
        let preview = Tile::visible(small, [[0.; 2], [1.; 2]]).next().unwrap();
        Self {
            full,
            preview,
            region,
        }
    }
}

pub(crate) struct Stream {
    probes: Vec<Source>,
    worker: Worker,
    wanted: Vec<(Key, Source)>,
    pub(super) extents: HashMap<SourceKey, Point>,
    failed: HashSet<Key>,
    pub(super) targets: HashMap<ObjectId, Target>,
    generation: Option<(u64, [u32; 2])>,
    tick: u64,
    status: MediaStatus,
}

impl Stream {
    pub(super) fn reset(&mut self) {
        self.generation = None;
        self.worker.cancel();
        self.probes.clear();
        self.wanted.clear();
        self.extents.clear();
        self.failed.clear();
        self.targets.clear();
        self.status = MediaStatus::default();
    }

    fn plan(&mut self, c: &Canvas, sheets: &[Sheet], view: &MediaView) {
        let dpi = view.dpi;
        self.wanted.clear();
        self.targets.clear();
        self.status.limited = false;
        let mut sources = HashSet::new();
        self.probes.clear();
        let mut deferred = vec![];
        let mut visible_objects = vec![];
        let mut visible_sources = HashSet::new();
        for &sheet in sheets {
            let Some(media) = c.media(sheet.page) else {
                continue;
            };
            for obj in media.background().into_iter().chain(media.objects()) {
                let src = obj.source();
                let id = SourceKey::from(src);
                let p = view.placement(obj);
                let Some(bounds) = visible(sheet, p, dpi) else {
                    continue;
                };
                let first = sources.insert(id);
                if let Some(size) = src.known_extent() {
                    self.extents.entry(id).or_insert(size);
                }
                let Some(&extent) = self.extents.get(&id) else {
                    // Metadata has its own bounded queue. Do not charge a GPU
                    // slot before intersecting the actual source rectangle.
                    // Prioritize placements whose first source corner is
                    // already in the viewport over far-away unknown extents.
                    let queue = if bounds[0] == [0.; 2] {
                        &mut self.probes
                    } else {
                        &mut deferred
                    };
                    if first
                        && !self.failed.contains(&(id, None))
                        && queue.len() < PROBE_BATCH
                        && (queue.is_empty() || src.resource().kind() == Kind::Image)
                    {
                        queue.push(src.clone());
                    }
                    continue;
                };
                let region =
                    bounds.map(|v| std::array::from_fn(|i| (v[i] / extent[i]).clamp(0., 1.)));
                if (0..2).any(|i| region[0][i] >= region[1][i]) {
                    continue;
                }
                visible_sources.insert(id);
                visible_objects.push((obj, p, sheet.view.zoom * dpi, extent, region));
            }
        }
        if self.probes.is_empty() {
            self.probes = deferred;
        }
        // Up to 256 whole-source previews fit even with square originals.
        let edge = if visible_sources.len() > 64 {
            256
        } else {
            EDGE
        };
        let mut seen = HashSet::new();
        let mut budget = GPU_BYTES;
        let mut detail = vec![];
        for (obj, p, zoom, extent, region) in visible_objects {
            let src = obj.source();
            let id = SourceKey::from(src);
            let target = Target::new(src.resource().kind(), p, zoom, extent, region, edge);
            let preview = target.preview;
            let full = target.full;
            self.targets.insert(obj.id(), target);
            let key = (id, Some(preview));
            if seen.insert(key) {
                if self.wanted.len() == MAX_REQUESTS || preview.bytes() > budget {
                    self.status.limited = true;
                    continue;
                }
                self.wanted.push((key, src.clone()));
                budget -= preview.bytes();
            }
            if preview.full() == full || !self.probes.is_empty() {
                continue;
            }
            for t in Tile::visible(full, region) {
                if detail.len() == MAX_REQUESTS {
                    self.status.limited = true;
                    break;
                }
                if seen.insert((id, Some(t))) {
                    detail.push(((id, Some(t)), src.clone()));
                }
            }
        }
        for (key, src) in detail {
            let bytes = key.1.unwrap().bytes();
            if bytes > budget || self.wanted.len() >= MAX_REQUESTS {
                self.status.limited = true;
                continue;
            }
            self.wanted.push((key, src));
            budget -= bytes;
        }
        self.extents.retain(|id, _| sources.contains(id));
        let wanted: HashSet<_> = self.wanted.iter().map(|(key, _)| *key).collect();
        self.failed.retain(|k| {
            if k.1.is_none() {
                sources.contains(&k.0)
                    && (!self.extents.contains_key(&k.0) || visible_sources.contains(&k.0))
            } else {
                wanted.contains(k)
            }
        });
        if let Some(active) = self.worker.active()
            && !wanted.contains(&active)
            && !(active.1.is_none() && sources.contains(&active.0))
        {
            self.worker.cancel();
        }
    }

    pub(super) fn unavailable(&self, key: Key) -> bool {
        self.failed.contains(&failure_key(key)) || !self.wanted.iter().any(|(k, _)| *k == key)
    }

    pub(super) fn update(
        &mut self,
        layer: &mut Layer,
        (d, q): (&Device, &Queue),
        c: &Canvas,
        sheets: &[Sheet],
        view: &MediaView,
        rebuild: bool,
    ) -> Vec<Key> {
        self.status.uploaded = 0;
        if !rebuild && !self.status.needs_frame && !self.status.waiting {
            return vec![];
        }
        let generation = (c.layout().id(), view.size);
        if self.generation != Some(generation) {
            self.worker.cancel();
            self.generation = Some(generation);
            self.failed.clear();
        }
        if rebuild {
            // A return to an already resident source must select the correct
            // grid immediately even if no new tile needs to be uploaded.
            self.extents.extend(self.worker.extents());
            for (key, img) in &layer.images {
                self.extents.insert(key.0, img.extent);
            }
            self.plan(c, sheets, view);
        }
        let mut changed = vec![];
        let mut replan = false;
        for (key, result) in self.worker.poll() {
            if key.1.is_none() {
                replan = true;
                changed.push(key);
            }
            match result {
                Ok(extent) if key.1.is_none() => {
                    self.extents.insert(key.0, extent);
                }
                Ok(_) => {}
                Err(_) => {
                    self.failed.insert(failure_key(key));
                    changed.push(key);
                }
            }
        }
        if replan {
            self.plan(c, sheets, view);
        }
        if !rebuild && !self.status.needs_frame && self.worker.active().is_some() {
            return vec![];
        }
        self.tick += 1;
        for (k, _) in &self.wanted {
            if let Some(img) = layer.images.get_mut(k) {
                img.used = self.tick;
            }
        }
        self.status.needs_frame = false;
        for (k, src) in &self.wanted {
            let key = *k;
            if layer.images.contains_key(&key) || self.failed.contains(&failure_key(key)) {
                continue;
            }
            if let Some(tile) = key.1
                && let Some(bytes) = self.worker.pixels(key)
            {
                if self.status.uploaded + bytes.len() > UPLOAD_BYTES {
                    self.status.needs_frame = true;
                    continue;
                }
                while self.status.gpu_bytes + bytes.len() > GPU_BYTES
                    || layer.images.len() >= MAX_REQUESTS
                {
                    let victim = *layer
                        .images
                        .iter()
                        .min_by_key(|(_, img)| img.used)
                        .unwrap()
                        .0;
                    self.status.gpu_bytes -= victim.1.unwrap().bytes();
                    layer.images.remove(&victim);
                    changed.push(victim);
                }
                layer.insert(d, q, key, self.extents[&key.0], tile.window()[1], bytes);
                layer.images.get_mut(&key).unwrap().used = self.tick;
                self.status.gpu_bytes += bytes.len();
                self.status.uploaded += bytes.len();
                changed.push(key);
            } else if self.worker.active().is_none() && !self.worker.submit(src, key.1) {
                self.failed.insert(failure_key(key));
                changed.push(key);
            }
        }
        // Only one job is outstanding. Don't wait an extra frame after
        // uploading a preview to schedule the next group of headers.
        if self.worker.active().is_none()
            && !self.probes.is_empty()
            && !self.worker.probe(&self.probes)
        {
            for src in &self.probes {
                let key = (src.into(), None);
                self.failed.insert(key);
                changed.push(key);
            }
        }
        self.status.waiting = self.worker.active().is_some();
        self.status.cached_bytes = self.worker.cached_bytes();
        self.status.failed = self.failed.len();
        changed
    }
}

// Conservative inverse of the clipped viewport for affine placements.
fn visible(sheet: Sheet, p: Placement, dpi: f64) -> Option<[Point; 2]> {
    let [l, t, r, b] = sheet.clip;
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for xy in [[l, t], [r, t], [l, b], [r, b]] {
        let v = p.unmap(sheet.view.world(xy.map(|n| n as f64 / dpi)))?;
        for i in 0..2 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    let [a, b] = p.crop.unwrap_or([[0.; 2], [f64::INFINITY; 2]]);
    for i in 0..2 {
        lo[i] = lo[i].max(a[i]).max(0.);
        hi[i] = hi[i].min(b[i]);
        if lo[i] >= hi[i] {
            return None;
        }
    }
    Some([lo, hi])
}
