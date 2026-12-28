use super::vertex_buffer;
use stonenote_core::{Point, Tool};
use wgpu::*;

/// Screen-space overlay, drawn after the ink in the same swap-chain frame.
/// Its vertices and colour blending are independent of the stroke cache.
pub(super) struct Cursor {
    pipeline: RenderPipeline,
    data: Buffer,
}

impl Cursor {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Eraser cursor"),
            source: ShaderSource::Wgsl(include_str!("shaders/cursor.wgsl").into()),
        });
        let bytes = std::mem::size_of::<[f32; 6]>() as u64;
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Eraser cursor"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: bytes,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Float32x2],
                })],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("ring"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            data: vertex_buffer(device, bytes),
        }
    }

    pub fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        queue: &Queue,
        tool: Tool,
        position: Option<Point>,
        size: [u32; 2],
        dpi: f64,
    ) {
        let (Some(diameter_dip), Some([x, y])) = (tool.eraser_diameter(), position) else {
            return;
        };
        let row = [
            (x * dpi) as f32,
            (y * dpi) as f32,
            (f64::from(diameter_dip) * 0.5 * dpi) as f32,
            dpi as f32,
            size[0] as f32,
            size[1] as f32,
        ];
        queue.write_buffer(&self.data, 0, bytemuck::cast_slice(&row));
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.data.slice(..));
        pass.draw(0..6, 0..1);
    }
}
