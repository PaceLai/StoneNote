use crate::scene::Scene;
use std::ops::Range;
use wgpu::{util::DeviceExt, *};

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
const MASK: TextureFormat = TextureFormat::R8Unorm;
const CAMERA: u64 = 11 * 4 * 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Mono,
    ColorMin,
    Alpha,
    Serial,
    Atlas,
    Live,
}
pub struct Gpu {
    pub d: Device,
    pub q: Queue,
    direct: [RenderPipeline; 3],
    coverage: RenderPipeline,
    composite: [RenderPipeline; 2],
}

// Specialize a copy at build/run time. Keep the actual vertex transform,
// external tangent distance, AA and monochrome fragment from v0.0.9.
fn shader_source() -> String {
    let vertex = include_str!("../../crates/render/src/shaders/vertex.wgsl")
        .replace(
            "struct Edge {",
            "struct Edge { @location(5) @interpolate(flat) color: vec4f,",
        )
        .replace(
            "@vertex fn vertex(",
            "@vertex fn vertex(@location(7) color:vec4f,",
        )
        .replace("return Edge(", "return Edge(color,");
    let raster = include_str!("../../crates/render/src/shaders/raster.wgsl");
    format!(
        "{vertex}\n{}\n{raster}\n{}",
        include_str!("../../crates/render/src/shaders/geometry.wgsl"),
        include_str!("coverage.wgsl")
    )
}

impl Gpu {
    pub fn new(backend: Backends) -> Self {
        let instance = Instance::new(InstanceDescriptor {
            backends: backend,
            ..InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .expect("GPU adapter");
        let info = adapter.get_info();
        println!(
            "{:?} {} | {} {}",
            info.backend, info.name, info.driver, info.driver_info
        );
        let features = Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            required_features: features,
            ..Default::default()
        }))
        .expect("timestamp queries required for the benchmark");
        let shader = |source: String| {
            d.create_shader_module(ShaderModuleDescriptor {
                label: None,
                source: ShaderSource::Wgsl(source.into()),
            })
        };
        let ink = shader(shader_source());
        let quad = shader(include_str!("compose.wgsl").into());
        let rows = [
            VertexBufferLayout {
                array_stride: 32,
                step_mode: VertexStepMode::Instance,
                attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3,6=>Float32x2],
            },
            VertexBufferLayout {
                array_stride: CAMERA / 6,
                step_mode: VertexStepMode::Vertex,
                attributes: &vertex_attr_array![2=>Float32x2,3=>Float32,4=>Float32x2,5=>Float32x2,7=>Float32x4],
            },
        ];
        let rects = [VertexBufferLayout {
            array_stride: 40,
            step_mode: VertexStepMode::Instance,
            attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x2,2=>Float32x4],
        }];
        let rows = rows.map(Some);
        let rects = rects.map(Some);
        let make = |entry: &str, blend: BlendState| {
            let (module, vs, buffers) = if entry == "compose" {
                (&quad, "quad", rects.as_slice())
            } else {
                (&ink, "vertex", rows.as_slice())
            };
            d.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: VertexState {
                    module,
                    entry_point: Some(vs),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState {
                        format: if entry == "mask" { MASK } else { FORMAT },
                        blend: Some(blend),
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                multisample: Default::default(),
                depth_stencil: None,
                multiview_mask: None,
                cache: None,
            })
        };
        let extremum = |operation| BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation,
            },
            alpha: BlendComponent::REPLACE,
        };
        let normal = BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let mut multiply = normal;
        multiply.color.src_factor = BlendFactor::Dst;
        let min = extremum(BlendOperation::Min);
        let direct = [
            make("ink", min),
            make("color_min", min),
            make("direct", normal),
        ];
        let coverage = make("mask", extremum(BlendOperation::Max));
        let composite = [make("compose", normal), make("compose", multiply)];
        Self {
            d,
            q,
            direct,
            coverage,
            composite,
        }
    }

    pub fn allocated(&self) -> u64 {
        self.d
            .generate_allocator_report()
            .unwrap()
            .total_allocated_bytes
    }
    pub fn sync(&self) {
        self.d.poll(PollType::wait_indefinitely()).unwrap();
    }
    pub fn vertex(&self, bytes: &[u8]) -> Buffer {
        self.d.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage: BufferUsages::VERTEX,
        })
    }
    pub fn texture(&self, size: [u32; 2], mask: bool) -> Texture {
        self.d.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if mask { MASK } else { FORMAT },
            usage: TextureUsages::RENDER_ATTACHMENT
                | if mask {
                    TextureUsages::TEXTURE_BINDING
                } else {
                    TextureUsages::COPY_SRC | TextureUsages::COPY_DST
                },
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }
}

pub struct Plan {
    mode: Mode,
    pub pages: Vec<Range<usize>>,
    cameras: Buffer,
    rects: Buffer,
    mask: Option<TextureView>,
    bindings: Vec<BindGroup>,
    pub history: Option<Texture>,
}

fn pass<'a>(e: &'a mut CommandEncoder, view: &TextureView, load: LoadOp<Color>) -> RenderPass<'a> {
    e.begin_render_pass(&RenderPassDescriptor {
        color_attachments: &[Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

pub struct Frame<'a> {
    pub gpu: &'a Gpu,
    pub scene: &'a Scene,
    pub rows: &'a Buffer,
    pub target: &'a Texture,
    pub view: &'a TextureView,
}

impl Plan {
    pub fn new(g: &Gpu, s: &Scene, mode: Mode) -> Self {
        let [w, h] = s.size;
        let mut pages = Vec::new();
        let mut cameras = Vec::new();
        let mut rects = Vec::new();
        let (mut x, mut y, mut row, mut first) = (0, 0, 0, 0);
        // Shelf pack padded bounding boxes, never reorder strokes.
        for (i, stroke) in s.strokes.iter().enumerate() {
            let [l, t, r, b] = stroke.rect;
            let (dx, dy) = (r - l, b - t);
            if x + dx > w {
                x = 0;
                y += row;
                row = 0;
            }
            if i > first
                && (mode == Mode::Serial
                    || y + dy > h
                    || (mode == Mode::Live && i + 1 == s.strokes.len()))
            {
                pages.push(first..i);
                first = i;
                x = 0;
                y = 0;
                row = 0;
            }
            let (ox, oy) = if matches!(mode, Mode::Atlas | Mode::Live) {
                (x as f32 - l as f32, y as f32 - t as f32)
            } else {
                (0., 0.)
            };
            x += dx;
            row = row.max(dy);
            let [red, green, blue, a] = stroke.color;
            cameras.extend([[ox, oy, 1., w as f32, h as f32, 1., 1., red, green, blue, a]; 6]);
            rects.push([
                l as f32, t as f32, r as f32, b as f32, ox, oy, red, green, blue, a,
            ]);
        }
        pages.push(first..s.strokes.len());
        let masked = matches!(mode, Mode::Serial | Mode::Atlas | Mode::Live);
        if !masked {
            pages.clear();
            pages.push(0..s.strokes.len());
        }
        let mask = masked.then(|| g.texture(s.size, true).create_view(&Default::default()));
        let mut bindings = Vec::new();
        if let Some(m) = &mask {
            for p in &g.composite {
                bindings.push(g.d.create_bind_group(&BindGroupDescriptor {
                    label: None,
                    layout: &p.get_bind_group_layout(0),
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(m),
                    }],
                }));
            }
        }
        Self {
            mode,
            pages,
            mask,
            bindings,
            cameras: g.vertex(bytemuck::cast_slice(&cameras)),
            rects: g.vertex(bytemuck::cast_slice(&rects)),
            history: (mode == Mode::Live).then(|| g.texture(s.size, false)),
        }
    }

    fn draw(
        &self,
        f: &Frame,
        e: &mut CommandEncoder,
        range: Range<usize>,
        load: LoadOp<Color>,
        live: Range<u32>,
    ) {
        let g = f.gpu;
        let (view, pipeline) = match &self.mask {
            None => (f.view, &g.direct[self.mode as usize]),
            Some(m) => (m, &g.coverage),
        };
        let mut p = pass(e, view, load);
        p.set_pipeline(pipeline);
        p.set_vertex_buffer(0, f.rows.slice(..));
        for i in range {
            let mut segments = f.scene.strokes[i].segments.clone();
            if i + 1 == f.scene.strokes.len() {
                segments = segments.start + live.start..segments.start + live.end;
            }
            p.set_vertex_buffer(1, self.cameras.slice(i as u64 * CAMERA..));
            p.draw(0..6, segments);
        }
    }

    fn compose(
        &self,
        f: &Frame,
        e: &mut CommandEncoder,
        range: Range<usize>,
        target: &TextureView,
        load: LoadOp<Color>,
    ) {
        let mut p = pass(e, target, load);
        p.set_vertex_buffer(0, self.rects.slice(..));
        let mut i = range.start;
        while i < range.end {
            let mult = f.scene.strokes[i].multiply;
            let begin = i;
            while i < range.end && f.scene.strokes[i].multiply == mult {
                i += 1;
            }
            p.set_pipeline(&f.gpu.composite[mult as usize]);
            p.set_bind_group(0, &self.bindings[mult as usize], &[]);
            p.draw(0..6, begin as u32..i as u32);
        }
    }

    fn rebuild(
        &self,
        f: &Frame,
        e: &mut CommandEncoder,
        pages: &[Range<usize>],
        target: &TextureView,
        end: u32,
    ) {
        for (i, page) in pages.iter().enumerate() {
            self.draw(
                f,
                e,
                page.clone(),
                LoadOp::Clear(Color::TRANSPARENT),
                0..end,
            );
            self.compose(
                f,
                e,
                page.clone(),
                target,
                if i == 0 {
                    LoadOp::Clear(Color::WHITE)
                } else {
                    LoadOp::Load
                },
            );
        }
    }

    pub fn prepare(&self, f: &Frame, e: &mut CommandEncoder, prefix: u32) {
        if let Some(cache) = &self.history {
            let (last, rest) = self.pages.split_last().unwrap();
            self.rebuild(f, e, rest, &cache.create_view(&Default::default()), 0);
            self.draw(
                f,
                e,
                last.clone(),
                LoadOp::Clear(Color::TRANSPARENT),
                0..prefix,
            );
        }
    }

    pub fn encode(&self, f: &Frame, e: &mut CommandEncoder, end: u32) {
        if let Some(cache) = &self.history {
            // The output is always restored from the same opaque history.
            // Loading yesterday's blended pixels would darken the live stroke.
            e.copy_texture_to_texture(
                cache.as_image_copy(),
                f.target.as_image_copy(),
                cache.size(),
            );
            let last = self.pages.last().unwrap();
            self.draw(f, e, last.clone(), LoadOp::Load, end - 1..end);
            self.compose(f, e, last.clone(), f.view, LoadOp::Load);
        } else if self.mask.is_some() {
            self.rebuild(f, e, &self.pages, f.view, end);
        } else {
            self.draw(
                f,
                e,
                0..f.scene.strokes.len(),
                LoadOp::Clear(Color::WHITE),
                0..end,
            );
        }
    }
}
