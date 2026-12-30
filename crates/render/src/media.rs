//! GPU residency, clipped quads and invalidation of the opaque history.
mod stream;
use crate::{
    Scene,
    plan::{Rect, Sheet, intersect},
    upload, vertex_buffer,
};
use std::{collections::HashMap, sync::Arc};
use stonenote_core::media::{Kind, Object, ObjectId};
use stonenote_core::{Canvas, Point, media::Placement};
use stonenote_media::{
    Raster, SourceKey,
    tiles::{EDGE, Key, Tile},
};
pub use stream::MediaStatus;
use stream::Stream;
use wgpu::*;

/// Media-only view state. A preview must never invalidate the ink cache key.
pub(super) struct MediaView {
    pub size: [u32; 2],
    pub dpi: f64,
    pub preview: Option<(ObjectId, Placement)>,
    pub edited: Option<ObjectId>,
    pub elements: Option<stonenote_core::ElementPreview>,
}

impl MediaView {
    fn placement(&self, o: &stonenote_core::media::Object) -> Placement {
        if let Some(p) = &self.elements
            && p.members.contains(&stonenote_core::Element::Object(o.id()))
        {
            return o.placement().transformed(p.delta).unwrap_or(o.placement());
        }
        self.preview
            .filter(|(id, _)| *id == o.id())
            .map_or(o.placement(), |(_, p)| p)
    }
}

struct Image {
    extent: Point,
    binding: BindGroup,
    size: [u32; 2],
    used: u64,
}

#[derive(Clone, Copy)]
enum Paint {
    Pixels(Key),
    Placeholder { unavailable: bool },
}

pub(super) struct Layer {
    pipeline: RenderPipeline,
    placeholder: RenderPipeline,
    sampler: Sampler,
    images: HashMap<Key, Image>,
    stream: Option<Stream>,
    instances: Buffer,
    draws: Vec<(ObjectId, Paint, Rect)>,
    preview: Option<(ObjectId, Placement)>,
    track: bool,
    visible: Arc<HashMap<ObjectId, Point>>,
}

impl Scene {
    /// Metadata for hit testing the last presented set. No textures cross
    /// the rendering boundary and no map copy is needed on ink-only frames.
    pub fn displayed_objects(&self) -> Arc<HashMap<ObjectId, Point>> {
        self.media
            .as_ref()
            .map(|m| m.visible.clone())
            .unwrap_or_default()
    }
    /// Install a complete reference set, invalidating only display state.
    /// Called outside render. A rejected set leaves the previous image intact.
    pub fn replace_media(&mut self, rasters: &[&Raster]) -> bool {
        let max_side = self.device.limits().max_texture_dimension_2d;
        let mut remaining = 64usize << 20;
        let mut unique = HashMap::new();
        for &r in rasters {
            if r.size().iter().any(|&n| n > max_side) || unique.insert(r.key(), r).is_some() {
                return false;
            }
            let Some(bytes) = remaining.checked_sub(r.pixels().len()) else {
                return false;
            };
            remaining = bytes;
        }
        if unique.is_empty() {
            self.media = None;
        } else {
            let layer = self
                .media
                .get_or_insert_with(|| Layer::new(&self.device, self.composite.format));
            layer.stream = None;
            layer.images.clear();
            for r in unique.into_values() {
                layer.insert(
                    &self.device,
                    &self.queue,
                    (r.key(), None),
                    r.extent(),
                    r.size(),
                    r.pixels(),
                );
            }
        }
        self.cache.key = None;
        true
    }
}

impl Layer {
    pub fn reset(&mut self) -> bool {
        if let Some(stream) = &mut self.stream {
            stream.reset();
            self.images.clear();
            self.draws.clear();
            self.visible = Default::default();
            self.preview = None;
            self.track = false;
            return true;
        }
        false
    }

    pub fn track_ink(&self) -> bool {
        self.track
    }

    pub fn has_draws(&self) -> bool {
        !self.draws.is_empty()
    }

    fn new(d: &Device, format: TextureFormat) -> Self {
        let shader = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("Document media"),
            source: ShaderSource::Wgsl(include_str!("shaders/media.wgsl").into()),
        });
        let create = |entry| {
            d.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Document media"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("quad"),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 16 * 4,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some(entry),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        })
        };
        let sampler = d.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline: create("sample_media"),
            placeholder: create("placeholder"),
            sampler,
            images: HashMap::new(),
            stream: None,
            instances: vertex_buffer(d, 1024),
            draws: vec![],
            preview: None,
            track: false,
            visible: Default::default(),
        }
    }

    fn insert(
        &mut self,
        d: &Device,
        q: &Queue,
        key: Key,
        extent: Point,
        [width, height]: [u32; 2],
        pixels: &[u8],
    ) {
        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = d.create_texture(&TextureDescriptor {
            label: Some("Document source"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        q.write_texture(
            texture.as_image_copy(),
            pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        let view = texture.create_view(&Default::default());
        let binding = d.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.images.insert(
            key,
            Image {
                extent,
                size: [width, height],
                used: 0,
                binding,
            },
        );
    }

    pub fn prepare(
        &mut self,
        d: &Device,
        q: &Queue,
        c: &Canvas,
        sheets: &[Sheet],
        key: &MediaView,
        rebuild: bool,
    ) -> Vec<Rect> {
        let mut damage = vec![];
        let mut changed = vec![];
        let previous = self.preview;
        self.preview = key.preview;
        let moved = previous != key.preview || key.edited.is_some();
        let affected = |id| {
            key.edited == Some(id)
                || moved
                    && (previous.is_some_and(|p| p.0 == id)
                        || key.preview.is_some_and(|p| p.0 == id))
        };
        if rebuild {
            // Keep the stroke index even if the dragged object temporarily
            // leaves the viewport. Returning must restore all overlapping ink.
            self.track = sheets
                .iter()
                .any(|sheet| c.media(sheet.page).is_some_and(|m| !m.is_empty()));
        }
        self.track |= key.edited.is_some();
        if let Some(mut stream) = self.stream.take() {
            changed = stream.update(self, (d, q), c, sheets, key, rebuild || moved);
            self.stream = Some(stream);
        }
        if !rebuild && !moved && changed.is_empty() {
            return damage;
        }
        let mut old_placeholders = HashMap::new();
        if !rebuild {
            for &(id, paint, rect) in &self.draws {
                match paint {
                    Paint::Placeholder { unavailable } => {
                        old_placeholders.insert(id, (rect, unavailable));
                    }
                    Paint::Pixels(k) if affected(id) || changed.contains(&k) => {
                        add_area(&mut damage, rect)
                    }
                    Paint::Pixels(_) => {}
                }
            }
        }
        let mut draws = std::mem::take(&mut self.draws);
        draws.clear();
        let mut visible = HashMap::new();
        let mut quads = Vec::new();
        for &sheet in sheets {
            let Some(media) = c.media(sheet.page) else {
                continue;
            };
            for obj in media.background().into_iter().chain(media.objects()) {
                let id = obj.id();
                let start = draws.len();
                self.emit_object(sheet, key, obj, |paint, vertices, rect| {
                    quads.push(vertices);
                    draws.push((id, paint, rect));
                    if rebuild {
                        return;
                    }
                    let repaint = match paint {
                        Paint::Pixels(k) => changed.contains(&k),
                        Paint::Placeholder { unavailable } => {
                            if old_placeholders.get(&id) == Some(&(rect, unavailable))
                                && !affected(id)
                            {
                                old_placeholders.remove(&id);
                                false
                            } else {
                                true
                            }
                        }
                    };
                    if affected(id) || repaint {
                        add_area(&mut damage, rect);
                    }
                });
                if draws.len() > start {
                    let extent = match draws[start].1 {
                        Paint::Pixels(k) => self.images[&k].extent,
                        Paint::Placeholder { .. } => {
                            self.stream.as_ref().unwrap().extents[&SourceKey::from(obj.source())]
                        }
                    };
                    visible.insert(id, extent);
                }
            }
        }
        // A placeholder can disappear even if every detail tile was cached.
        for (rect, _) in old_placeholders.into_values() {
            add_area(&mut damage, rect);
        }
        self.draws = draws;
        self.visible = Arc::new(visible);
        upload(d, q, &mut self.instances, bytemuck::cast_slice(&quads));
        damage
    }

    fn emit_object(
        &self,
        sheet: Sheet,
        key: &MediaView,
        obj: &Object,
        mut push: impl FnMut(Paint, [f32; 16], Rect),
    ) {
        let src = SourceKey::from(obj.source());
        let placement = key.placement(obj);
        let Some(stream) = &self.stream else {
            let k = (src, None);
            if let Some(image) = self.images.get(&k)
                && let Some((v, r)) = quad(sheet, key, placement, k, image, None)
            {
                push(Paint::Pixels(k), v, r);
            }
            return;
        };
        let Some(target) = stream.targets.get(&obj.id()) else {
            return;
        };
        let extent = stream.extents[&src];
        let preview = (src, Some(target.preview));
        // An older complete level remains useful during zoom. A
        // partial level alone must never expose an object underneath.
        let base = if self.images.contains_key(&preview) {
            Some(preview)
        } else {
            self.images
                .keys()
                .filter(|k| k.0 == src && k.1.is_some_and(|t| t.full().iter().all(|&n| n <= EDGE)))
                .max_by_key(|k| k.1.unwrap().full())
                .copied()
        };
        let Some(base) = base else {
            let unavailable = stream.unavailable(preview);
            if let Some((v, r)) = placeholder(sheet, key, placement, extent, unavailable) {
                push(Paint::Placeholder { unavailable }, v, r);
            }
            return;
        };
        if obj.source().resource().kind() == Kind::Image {
            // Partition the native grid once. Every cell samples
            // exactly one level, even for rotated translucent images.
            for cell in Tile::visible(target.full, target.region) {
                let detail = (src, Some(cell));
                let texture = if self.images.contains_key(&detail) {
                    detail
                } else {
                    base
                };
                if let Some((v, r)) = quad(
                    sheet,
                    key,
                    placement,
                    texture,
                    &self.images[&texture],
                    Some(cell),
                ) {
                    push(Paint::Pixels(texture), v, r);
                }
            }
            return;
        }
        // PDF levels are opaque. The target grid paints last.
        let mut candidates = vec![];
        for (&k, image) in &self.images {
            if k.0 == src
                && let Some((v, r)) = quad(sheet, key, placement, k, image, None)
            {
                candidates.push((k, v, r));
            }
        }
        candidates.sort_unstable_by_key(|(k, _, _)| {
            let level = k.1.unwrap().full();
            (level == target.full, level)
        });
        for &(k, v, r) in &candidates {
            push(Paint::Pixels(k), v, r);
        }
    }

    pub fn paint(&self, pass: &mut RenderPass<'_>, damage: &[Rect]) {
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for (i, (_, key, bounds)) in self.draws.iter().copied().enumerate() {
            let mut draw = |[l, t, r, b]: Rect| {
                pass.set_scissor_rect(l, t, r - l, b - t);
                if let Paint::Pixels(key) = key {
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &self.images[&key].binding, &[]);
                } else {
                    pass.set_pipeline(&self.placeholder);
                }
                pass.draw(0..6, i as u32..i as u32 + 1);
            };
            if damage.is_empty() {
                draw(bounds);
            } else {
                for &area in damage {
                    if let Some(clip) = intersect(bounds, area) {
                        draw(clip);
                    }
                }
            }
        }
    }
}

// Keep the union disjoint so translucent ink and images blend only once.
fn add_area(areas: &mut Vec<Rect>, mut r: Rect) {
    let mut i = 0;
    while i < areas.len() {
        if intersect(areas[i], r).is_some() {
            let a = areas.swap_remove(i);
            r = [
                r[0].min(a[0]),
                r[1].min(a[1]),
                r[2].max(a[2]),
                r[3].max(a[3]),
            ];
            i = 0;
        } else {
            i += 1;
        }
    }
    areas.push(r);
}

// Compute the interior in source units. UVs may sample the padded border,
// but the actual crop (independent of the tile) still clamps interpolation.
fn quad(
    sheet: Sheet,
    view: &MediaView,
    p: Placement,
    key: Key,
    image: &Image,
    cell: Option<Tile>,
) -> Option<([f32; 16], Rect)> {
    let extent = image.extent;
    let full = key.1.map_or(image.size, |t| t.full());
    let [a, b] = key.1.map_or([[0; 2], full], |t| t.interior());
    let start = key.1.map_or([0; 2], |t| t.window()[0]);
    let [min, max] = p.crop.unwrap_or([[0.; 2], extent]);
    let mut lo = [0.; 2];
    let mut hi = [0.; 2];
    let mut uv = [0.; 4];
    let mut clamp = [0.; 4];
    for i in 0..2 {
        let unit = extent[i] / full[i] as f64;
        lo[i] = min[i].max(a[i] as f64 * unit);
        hi[i] = max[i].min(b[i] as f64 * unit);
        if let Some(cell) = cell {
            let [start, end] = cell.interior();
            lo[i] = lo[i].max(start[i] as f64);
            hi[i] = hi[i].min(end[i] as f64);
        }
        if lo[i] >= hi[i] {
            return None;
        }
        let coord = |x: f64| ((x / unit - start[i] as f64) / image.size[i] as f64) as f32;
        uv[i] = coord(lo[i]);
        uv[i + 2] = coord(hi[i]);
        clamp[i] = coord(min[i]).max(0.);
        clamp[i + 2] = coord(max[i]).min(1.);
    }
    let (mut data, rect) = vertices(sheet, view, p, lo, hi)?;
    data[8..12].copy_from_slice(&uv);
    data[12..].copy_from_slice(&clamp);
    data.iter().all(|n| n.is_finite()).then_some((data, rect))
}

fn placeholder(
    sheet: Sheet,
    view: &MediaView,
    p: Placement,
    extent: Point,
    unavailable: bool,
) -> Option<([f32; 16], Rect)> {
    let [lo, hi] = p.crop.unwrap_or([[0.; 2], extent]);
    let lo = lo.map(|v| v.max(0.));
    let hi = std::array::from_fn(|i| hi[i].min(extent[i]));
    let (mut data, rect) = vertices(sheet, view, p, lo, hi)?;
    data[8..12].copy_from_slice(&[0., 0., 1., 1.]);
    data[12] = if unavailable { 1. } else { 0. };
    Some((data, rect))
}

fn vertices(
    sheet: Sheet,
    view: &MediaView,
    p: Placement,
    lo: Point,
    hi: Point,
) -> Option<([f32; 16], Rect)> {
    let [w, h] = view.size;
    let dpi = view.dpi;
    let mut data = [0.; 16];
    let mut bounds = [w, h, 0, 0];
    for j in 0..4 {
        let [x, y] = sheet.view.screen(p.map([
            if j & 1 == 0 { lo[0] } else { hi[0] },
            if j < 2 { lo[1] } else { hi[1] },
        ]));
        let (x, y) = (x * dpi, y * dpi);
        data[2 * j] = (x * 2. / w as f64 - 1.) as f32;
        data[2 * j + 1] = (1. - y * 2. / h as f64) as f32;
        bounds[0] = bounds[0].min(x.floor() as u32);
        bounds[1] = bounds[1].min(y.floor() as u32);
        bounds[2] = bounds[2].max(x.ceil() as u32);
        bounds[3] = bounds[3].max(y.ceil() as u32);
    }
    let rect = intersect(sheet.clip, bounds)?;
    data.iter().all(|n| n.is_finite()).then_some((data, rect))
}
