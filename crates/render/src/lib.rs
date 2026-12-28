mod cursor;
use std::collections::HashMap;
use stonenote_core::{Canvas, Stroke, StrokeId};
use stonenote_ink::{Geometry, Pipeline};
// Two local discs + their common tangent, independent of zoom and display mode.
const SEGMENT_BYTES: u64 = 8 * 4;
const CAMERA_ROW: u64 = 7 * 4;
const CAMERA_BYTES: u64 = 6 * CAMERA_ROW;
use wgpu::*;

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

fn ink_pipeline(device: &Device, format: TextureFormat) -> RenderPipeline {
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("StoneNote ink"),
        source: ShaderSource::Wgsl(
            concat!(
                include_str!("shaders/vertex.wgsl"),
                "\n",
                include_str!("shaders/geometry.wgsl"),
                "\n",
                include_str!("shaders/raster.wgsl")
            )
            .into(),
        ),
    });
    // Min combines overlapping edges without making repeated samples darker.
    let blend = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Min,
    };
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("Linear pressure pen"),
        layout: None,
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[
                Some(VertexBufferLayout {
                    array_stride: SEGMENT_BYTES,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3,6=>Float32x2],
                }),
                Some(VertexBufferLayout {
                    array_stride: CAMERA_ROW,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![2=>Float32x2,3=>Float32,4=>Float32x2,5=>Float32x2],
                }),
            ],
        },
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("ink"),
            compilation_options: Default::default(),
            targets: &[Some(ColorTargetState {
                format,
                blend: Some(BlendState {
                    color: blend,
                    alpha: BlendComponent::REPLACE,
                }),
                write_mask: ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        depth_stencil: None,
        multiview_mask: None,
        cache: None,
    })
}

pub struct Target<'a> {
    pub view: &'a TextureView,
    pub cursor_dip: Option<stonenote_core::Point>,
    pub width: u32,
    pub height: u32,
    pub dpi: f64,
}
pub struct Scene {
    cursor: cursor::Cursor,
    device: Device,
    queue: Queue,
    pipeline: RenderPipeline,
    meshes: HashMap<StrokeId, Mesh>,
    cameras: Buffer,
    pub visible: usize,
    pub updated: usize,
    pub antialias: bool,
}
impl Scene {
    pub fn new(device: Device, queue: Queue, format: TextureFormat) -> Self {
        let pipeline = ink_pipeline(&device, format);
        let cameras = vertex_buffer(&device, 4096);
        Self {
            cursor: cursor::Cursor::new(&device, format),
            device,
            queue,
            pipeline,
            cameras,
            meshes: HashMap::new(),
            visible: 0,
            updated: 0,
            antialias: true,
        }
    }
    pub fn clear(&mut self) {
        self.meshes.clear()
    }
    pub fn render(&mut self, c: &Canvas, target: Target<'_>) {
        let Target {
            view,
            cursor_dip,
            width: w,
            height: h,
            dpi,
        } = target;
        let mut encoder = self.device.create_command_encoder(&Default::default());

        let mut cameras = vec![];
        let mut visible = vec![];
        self.updated = 0;
        // Keep the document's draw order independent of cache keys. Retain
        // offscreen buffers but release ink that left the document.
        for s in c.strokes() {
            if !s.visible(
                c.view,
                [w as f64 / dpi, h as f64 / dpi],
                c.ink().brush.max_radius(),
            ) {
                if let Some(mesh) = self.meshes.get_mut(&s.id()) {
                    mesh.live = true;
                }
                continue;
            }
            let mesh = self.meshes.entry(s.id()).or_insert_with(|| Mesh {
                live: true,
                buffer: vertex_buffer(&self.device, 1024),
                used: 0,
                ink: c.ink(),
            });
            self.updated += mesh.append(&self.device, &self.queue, &mut encoder, s, c.ink());
            mesh.live = true;
            visible.push(s.id());
            let [x, y] = c.view.screen(s.origin());
            cameras.push(
                [[
                    (x * dpi) as f32,
                    (y * dpi) as f32,
                    (c.view.zoom * dpi) as f32,
                    w as f32,
                    h as f32,
                    match c.geometry() {
                        Geometry::Projected => 0.,
                        Geometry::Tangent => 1.,
                    },
                    f32::from(self.antialias),
                ]; 6],
            );
        }
        self.meshes.retain(|_, mesh| std::mem::take(&mut mesh.live));
        self.visible = visible.len();
        if !visible.is_empty() {
            let data = bytemuck::cast_slice(&cameras);
            if self.cameras.size() < data.len() as u64 {
                self.cameras = vertex_buffer(&self.device, data.len().next_power_of_two() as u64);
            }
            self.queue.write_buffer(&self.cameras, 0, data);
        }

        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::WHITE),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            for (i, id) in visible.into_iter().enumerate() {
                let mesh = &self.meshes[&id];
                pass.set_vertex_buffer(0, mesh.buffer.slice(..));
                pass.set_vertex_buffer(1, self.cameras.slice(i as u64 * CAMERA_BYTES..));
                pass.draw(0..6, 0..mesh.used as u32);
            }
            self.cursor
                .draw(&mut pass, &self.queue, c.tool(), cursor_dip, [w, h], dpi);
        }
        self.queue.submit([encoder.finish()]);
    }
}
#[cfg(all(test, target_os = "windows"))]
mod tests;
