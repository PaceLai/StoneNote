mod composite;
mod cursor;
mod selection;
use stonenote_core::{
    Point,
    media::{ObjectId, Placement},
};
mod media;
pub use media::MediaStatus;
mod plan;
use std::collections::HashMap;
use std::ops::Range;
use stonenote_core::{Canvas, Stroke, StrokeId};
use stonenote_ink::Pipeline;
use wgpu::*;
// Two local discs + their common tangent, independent of zoom and display mode.
const SEGMENT_BYTES: u64 = 8 * 4;
const CAMERA_ROW: u64 = 9 * 4;
const CAMERA_BYTES: u64 = 6 * CAMERA_ROW;

fn vertex_buffer(d: &Device, bytes: u64) -> Buffer {
    d.create_buffer(&BufferDescriptor {
        label: None,
        size: bytes,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}
struct Mesh {
    live: bool,
    buffer: Buffer,
    used: usize,
    ink: Pipeline,
}
impl Mesh {
    fn append(
        &mut self,
        d: &Device,
        q: &Queue,
        e: &mut CommandEncoder,
        s: &Stroke,
        ink: Pipeline,
    ) -> usize {
        let count = s.point_count();
        if self.ink != ink {
            self.ink = ink;
            self.used = 0;
        }
        if self.used == count {
            return 0;
        }
        let bytes = count as u64 * SEGMENT_BYTES;
        if self.buffer.size() < bytes {
            let bigger = vertex_buffer(d, bytes.next_power_of_two());
            // Copy the immutable prefix on the GPU. Queue writes touch only the suffix.
            if self.used > 0 {
                e.copy_buffer_to_buffer(
                    &self.buffer,
                    0,
                    &bigger,
                    0,
                    self.used as u64 * SEGMENT_BYTES,
                );
            }
            self.buffer = bigger;
        }
        let o = s.origin();
        let mut rows = Vec::with_capacity(count - self.used);
        s.for_each_segment(ink, self.used, |segment| {
            let [[x0, y0, r0], [x1, y1, r1]] = segment.local_discs(o);
            let [tx, ty] = segment.external_tangent().unwrap_or([0., 0.]);
            rows.push([x0, y0, r0, x1, y1, r1, tx, ty]);
        });
        q.write_buffer(
            &self.buffer,
            self.used as u64 * SEGMENT_BYTES,
            bytemuck::cast_slice(&rows),
        );
        self.used = count;
        rows.len()
    }
}

pub struct Target<'a> {
    pub view: &'a TextureView,
    pub cursor_dip: Option<stonenote_core::Point>,
    pub width: u32,
    pub height: u32,
    pub dpi: f64,
}
fn upload(d: &Device, q: &Queue, buffer: &mut Buffer, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    if buffer.size() < bytes.len() as u64 {
        *buffer = vertex_buffer(d, bytes.len().next_power_of_two() as u64);
    }
    q.write_buffer(buffer, 0, bytes);
}

#[derive(Default)]
struct Cache {
    key: Option<plan::Key>,
    visible: usize,
    mask: Option<(StrokeId, usize)>,
}

pub struct Scene {
    cursor: cursor::Cursor,
    selection: selection::Outline,
    elements: Option<stonenote_core::ElementPreview>,
    preview: Option<(ObjectId, Placement)>,
    frame: Option<(usize, [Point; 4])>,
    lines: Option<(usize, Vec<[Point; 2]>)>,
    device: Device,
    queue: Queue,
    composite: composite::Composite,
    layers: Option<composite::Layers>,
    media: Option<media::Layer>,
    cache: Cache,
    plan: plan::Plan,
    meshes: HashMap<StrokeId, Mesh>,
    cameras: Buffer,
    quads: Buffer,
    pub visible: usize,
    pub updated: usize,
    pub antialias: bool,
}
impl Scene {
    pub fn new(device: Device, queue: Queue, format: TextureFormat) -> Self {
        Self {
            selection: selection::Outline::new(&device, format),
            elements: None,
            preview: None,
            frame: None,
            lines: None,
            cursor: cursor::Cursor::new(&device, format),
            composite: composite::Composite::new(&device, format),
            cameras: vertex_buffer(&device, 4096),
            quads: vertex_buffer(&device, 1024),
            device,
            queue,
            layers: None,
            media: None,
            cache: Cache::default(),
            plan: plan::Plan::default(),
            meshes: HashMap::new(),
            visible: 0,
            updated: 0,
            antialias: true,
        }
    }
    pub fn set_interaction(
        &mut self,
        preview: Option<(ObjectId, Placement)>,
        frame: Option<(usize, [Point; 4])>,
    ) {
        self.set_element_preview(None);
        self.preview = preview;
        self.frame = frame;
        self.lines = None;
    }
    pub fn set_element_preview(&mut self, elements: Option<stonenote_core::ElementPreview>) {
        // A mixed preview changes the cached ink composition but keeps meshes valid.
        if elements.is_some() || self.elements.is_some() {
            self.cache.key = None;
        }
        self.elements = elements;
    }
    pub fn set_selection_lines(&mut self, lines: Option<(usize, Vec<[Point; 2]>)>) {
        self.lines = lines;
    }

    pub fn clear(&mut self) {
        self.set_interaction(None, None);
        self.meshes.clear();
        if !self.media.as_mut().is_some_and(media::Layer::reset) {
            self.media = None;
        }
        self.cache = Cache::default();
    }

    fn prepare(
        &mut self,
        c: &Canvas,
        key: plan::Key,
        encoder: &mut CommandEncoder,
    ) -> (bool, Vec<plan::Rect>) {
        if self.layers.as_ref().is_none_or(|l| l.size != key.size) {
            self.layers = Some(self.composite.layers(&self.device, key.size));
        }
        let edited = self.cache.key.and_then(|old| old.object_change(key, c));
        let rebuild = self.cache.key != Some(key) && edited.is_none();
        if edited.is_some() {
            self.cache.key = Some(key);
        }
        let prune = if c.layout().is_paged() {
            // Bound paged mesh storage to sheets intersecting the viewport.
            rebuild
        } else {
            self.cache.key.is_none_or(|old| !old.same_prefix(key))
        };
        if rebuild {
            self.cache = Cache {
                key: Some(key),
                ..Default::default()
            };
            self.plan.rebuild_sheets(c, key);
        }
        let damage = self.media.as_mut().map_or_else(Vec::new, |m| {
            if edited.is_some() && !m.track_ink() {
                self.plan.index_completed(c, key.dpi);
            }
            m.prepare(
                &self.device,
                &self.queue,
                c,
                &self.plan.sheets,
                &media::MediaView {
                    size: key.size,
                    dpi: key.dpi,
                    preview: self.preview,
                    elements: self.elements.clone(),
                    edited,
                },
                rebuild,
            )
        });
        self.plan.prepare(
            c,
            key,
            &damage,
            self.media.as_ref().is_some_and(media::Layer::track_ink),
            self.cache.mask,
            self.elements.as_ref(),
        );
        if self.plan.repairs > 0 && self.cache.mask.is_some() {
            let layers = self.layers.as_mut().unwrap();
            layers
                .scratch
                .get_or_insert_with(|| self.composite.mask(&self.device, key.size));
        }
        if prune && !self.meshes.is_empty() {
            for sheet in &self.plan.sheets {
                for s in c.strokes_on(sheet.page) {
                    if let Some(m) = self.meshes.get_mut(&s.id()) {
                        m.live = true;
                    }
                }
            }
            self.meshes.retain(|_, m| std::mem::take(&mut m.live));
        }
        self.updated = 0;
        for draw in &self.plan.draws {
            let s = &c.strokes_on(draw.page)[draw.index];
            let ink = s.pipeline(c.pressure());
            let mesh = self.meshes.entry(s.id()).or_insert_with(|| Mesh {
                live: false,
                buffer: vertex_buffer(&self.device, 1024),
                used: 0,
                ink,
            });
            self.updated += mesh.append(&self.device, &self.queue, encoder, s, ink);
        }
        upload(
            &self.device,
            &self.queue,
            &mut self.cameras,
            bytemuck::cast_slice(&self.plan.cameras),
        );
        upload(
            &self.device,
            &self.queue,
            &mut self.quads,
            bytemuck::cast_slice(&self.plan.quads),
        );
        self.visible = self.cache.visible + self.plan.draws.len() - self.plan.repairs;
        self.cache.visible = self.visible - usize::from(self.plan.live);
        self.cache.mask = if self.plan.live {
            let draw = self.plan.draws.last().unwrap();
            let s = &c.strokes_on(draw.page)[draw.index];
            Some((s.id(), s.point_count()))
        } else {
            None
        };
        (rebuild, damage)
    }

    fn cover(&self, encoder: &mut CommandEncoder, mask: &composite::Mask, page: Range<usize>) {
        let first = &self.plan.draws[page.start];
        let load = if first.first_segment > 0 {
            // A retained page is always a single stroke.
            if first.first_segment == self.meshes[&first.id].used as u32 {
                return;
            }
            LoadOp::Load
        } else {
            LoadOp::Clear(Color::TRANSPARENT)
        };
        let mut pass = composite::pass(encoder, &mask.view, load);
        pass.set_pipeline(&self.composite.coverage);
        for i in page {
            let draw = &self.plan.draws[i];
            let mesh = &self.meshes[&draw.id];
            let [x, y, w, h] = draw.scissor;
            // Geometry outside the viewport must not leak into adjacent slots.
            pass.set_scissor_rect(x, y, w, h);
            pass.set_vertex_buffer(0, mesh.buffer.slice(..));
            pass.set_vertex_buffer(1, self.cameras.slice(i as u64 * CAMERA_BYTES..));
            pass.draw(0..6, draw.first_segment..mesh.used as u32);
        }
    }

    fn compose(&self, pass: &mut RenderPass<'_>, mask: &composite::Mask, page: Range<usize>) {
        pass.set_vertex_buffer(0, self.quads.slice(..));
        let mut i = page.start;
        while i < page.end {
            let start = i;
            let mode = self.plan.draws[i].blend;
            i += 1;
            while i < page.end && self.plan.draws[i].blend == mode {
                i += 1;
            }
            self.composite
                .paint(pass, mask, mode, start as u32..i as u32);
        }
    }

    pub fn render(&mut self, c: &Canvas, target: Target<'_>) {
        let size = [target.width, target.height];
        let key = plan::Key::new(c, size, target.dpi, self.antialias);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let (rebuild, damage) = self.prepare(c, key, &mut encoder);
        let layers = self.layers.as_ref().unwrap();
        let n = self.plan.batches.len() - usize::from(self.plan.live);
        let (history, live) = self.plan.batches.split_at(n);
        let paper = c.layout().is_paged();
        let has_media = self.media.as_ref().is_some_and(media::Layer::has_draws);
        if !damage.is_empty() || (rebuild && (paper || has_media || history.is_empty())) {
            let desk = Color {
                r: 0.89,
                g: 0.91,
                b: 0.92,
                a: 1.,
            };
            let background = if paper { desk } else { Color::WHITE };
            let load = if rebuild {
                LoadOp::Clear(background)
            } else {
                LoadOp::Load
            };
            let mut pass = composite::pass(&mut encoder, &layers.history, load);
            if !damage.is_empty() {
                self.composite.paper(
                    &mut pass,
                    self.plan
                        .sheets
                        .iter()
                        .flat_map(|s| damage.iter().filter_map(|&r| plan::intersect(r, s.clip))),
                );
            } else if paper {
                self.composite
                    .paper(&mut pass, self.plan.sheets.iter().map(|s| s.clip));
            }
            if let Some(media) = &self.media {
                media.paint(&mut pass, &damage);
            }
        }
        for (i, page) in history.iter().enumerate() {
            // Repairs must not overwrite retained live coverage, including a
            // stroke that ends in the exact frame a tile arrives.
            let mask = if i < self.plan.repair_batches {
                layers.scratch.as_ref().unwrap_or(&layers.mask)
            } else {
                &layers.mask
            };
            self.cover(&mut encoder, mask, page.clone());
            let load = if rebuild && !paper && !has_media && i == 0 {
                LoadOp::Clear(Color::WHITE)
            } else {
                LoadOp::Load
            };
            let mut pass = composite::pass(&mut encoder, &layers.history, load);
            self.compose(&mut pass, mask, page.clone());
        }
        if let Some(page) = live.first() {
            self.cover(&mut encoder, &layers.mask, page.clone());
        }
        {
            // No COPY_DST requirement on the swap chain. Neither the live
            // color nor the cursor is ever baked into the history twice.
            let mut pass = composite::pass(&mut encoder, target.view, LoadOp::Clear(Color::WHITE));
            self.composite.restore(&mut pass, layers);
            if let Some(page) = live.first() {
                self.compose(&mut pass, &layers.mask, page.clone());
            }
            if let Some(page) = self
                .lines
                .as_ref()
                .map(|l| l.0)
                .or_else(|| self.frame.map(|f| f.0))
                && let Some(sheet) = self.plan.sheets.iter().find(|s| s.page == page)
            {
                let [x, y, r, b] = sheet.clip;
                pass.set_scissor_rect(x, y, r - x, b - y);
                self.selection.draw(
                    &mut pass,
                    (&self.device, &self.queue),
                    self.lines.as_ref().map(|l| l.1.as_slice()),
                    self.frame.map(|f| f.1),
                    size,
                    target.dpi,
                );
                pass.set_scissor_rect(0, 0, size[0], size[1]);
            }
            self.cursor.draw(
                &mut pass,
                &self.queue,
                c.effective_tool(),
                target.cursor_dip,
                size,
                target.dpi,
            );
        }
        self.queue.submit([encoder.finish()]);
    }
}
#[cfg(all(test, target_os = "windows"))]
mod tests;
