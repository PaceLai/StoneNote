//! Temporary selection above all ink. Vertices use logical screen coordinates.
use super::vertex_buffer;
use stonenote_core::Point;
use wgpu::*;

pub(super) struct Outline {
    pipeline: RenderPipeline,
    vertices: Buffer,
}

impl Outline {
    pub fn new(d: &Device, format: TextureFormat) -> Self {
        let shader = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("Object selection"),
            source: ShaderSource::Wgsl(include_str!("shaders/selection.wgsl").into()),
        });
        let pipeline = d.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Object selection"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 12,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x2,1=>Float32],
                })],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("paint"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            vertices: vertex_buffer(d, 16 * 6 * 12),
        }
    }

    pub fn draw(
        &mut self,
        pass: &mut RenderPass<'_>,
        (device, queue): (&Device, &Queue),
        lines: Option<&[[Point; 2]]>,
        frame: Option<[Point; 4]>,
        size: [u32; 2],
        dpi: f64,
    ) {
        let mut data = Vec::with_capacity(16 * 6);
        let mut quad = |v: [Point; 4], color: f32| {
            for i in [0, 1, 2, 2, 3, 0] {
                let [x, y] = v[i];
                data.push([
                    (2. * x * dpi / size[0] as f64 - 1.) as f32,
                    (1. - 2. * y * dpi / size[1] as f64) as f32,
                    color,
                ]);
            }
        };
        let border = frame.map(|p| [[p[0], p[1]], [p[1], p[2]], [p[2], p[3]], [p[3], p[0]]]);
        let knob = frame.map(stonenote_core::rotation_handle);
        let edges = lines
            .or_else(|| border.as_ref().map(|b| b.as_slice()))
            .unwrap_or(&[]);
        for (radius, color) in [(1.8, 0.), (0.85, 1.)] {
            for &[[x, y], [u, v]] in edges.iter().chain(knob.iter()) {
                let len = (u - x).hypot(v - y);
                if len < 0.001 {
                    let r = radius + 1.;
                    quad(
                        [
                            [x - r, y - r],
                            [x + r, y - r],
                            [x + r, y + r],
                            [x - r, y + r],
                        ],
                        color,
                    );
                    continue;
                }
                let (a, b) = ((v - y) * radius / len, (x - u) * radius / len);
                quad(
                    [
                        [x - a, y - b],
                        [x + a, y + b],
                        [u + a, v + b],
                        [u - a, v - b],
                    ],
                    color,
                );
            }
        }
        if let Some(points) = frame {
            for [x, y] in points.into_iter().chain(knob.map(|k| k[1])) {
                for (r, color) in [(5.5, 1.), (3.5, 0.)] {
                    quad(
                        [
                            [x - r, y - r],
                            [x + r, y - r],
                            [x + r, y + r],
                            [x - r, y + r],
                        ],
                        color,
                    );
                }
            }
        }
        if data.is_empty() {
            return;
        }
        super::upload(
            device,
            queue,
            &mut self.vertices,
            bytemuck::cast_slice(&data),
        );
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..data.len() as u32, 0..1);
    }
}
