use crate::{CAMERA_ROW, SEGMENT_BYTES};
use stonenote_core::BlendMode;
use wgpu::*;

const MASK: TextureFormat = TextureFormat::R8Unorm;

pub(super) struct Composite {
    pub coverage: RenderPipeline,
    ink: [RenderPipeline; 2],
    restore: RenderPipeline,
    pub paper: RenderPipeline,
    pub format: TextureFormat,
}

/// One viewport-sized scratch atlas and one opaque history, independent of
/// document length. The last atlas page doubles as the live pen mask.
pub(super) struct Layers {
    pub size: [u32; 2],
    pub mask: Mask,
    pub scratch: Option<Mask>,
    pub history: TextureView,
    background: BindGroup,
}
pub(super) struct Mask {
    pub view: TextureView,
    masks: [BindGroup; 2],
}

impl Composite {
    pub fn new(d: &Device, format: TextureFormat) -> Self {
        let geometry = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("Stroke coverage"),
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
        let color = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("Stroke composition"),
            source: ShaderSource::Wgsl(include_str!("shaders/compose.wgsl").into()),
        });
        let make = |module: &ShaderModule,
                    vertex: &str,
                    fragment: &str,
                    buffers: &[Option<VertexBufferLayout>],
                    format,
                    blend| {
            d.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(fragment),
                layout: None,
                vertex: VertexState {
                    module,
                    entry_point: Some(vertex),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend,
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
        let segments = [
            Some(VertexBufferLayout {
                array_stride: SEGMENT_BYTES,
                step_mode: VertexStepMode::Instance,
                attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3,6=>Float32x2],
            }),
            Some(VertexBufferLayout {
                array_stride: CAMERA_ROW,
                step_mode: VertexStepMode::Vertex,
                attributes: &vertex_attr_array![2=>Float32x2,3=>Float32,4=>Float32x2,5=>Float32x2,7=>Float32x2],
            }),
        ];
        let max = BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Max,
            },
            alpha: BlendComponent::REPLACE,
        };
        let coverage = make(&geometry, "vertex", "mask", &segments, MASK, Some(max));
        let rects = [Some(VertexBufferLayout {
            array_stride: 10 * 4,
            step_mode: VertexStepMode::Instance,
            attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x2,2=>Float32x4],
        })];
        let normal = BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let mut multiply = normal;
        // Opaque paper: a*C*D + (1-a)*D. Keep alpha source-over.
        multiply.color.src_factor = BlendFactor::Dst;
        let ink = [normal, multiply]
            .map(|blend| make(&color, "quad", "compose", &rects, format, Some(blend)));
        let restore = make(&color, "fullscreen", "restore", &[], format, None);
        let paper = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("Paper patterns"),
            source: ShaderSource::Wgsl(include_str!("shaders/paper.wgsl").into()),
        });
        let sheets = [Some(VertexBufferLayout {
            array_stride: crate::paper::STRIDE,
            step_mode: VertexStepMode::Instance,
            attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4,5=>Float32x4],
        })];
        Self {
            coverage,
            ink,
            restore,
            paper: make(&paper, "sheet", "paper", &sheets, format, None),
            format,
        }
    }

    pub fn layers(&self, d: &Device, size: [u32; 2]) -> Layers {
        let history = Self::texture(d, size, "Completed strokes", self.format);
        let background = Self::bind(d, &self.restore, &history);
        Layers {
            size,
            mask: self.mask(d, size),
            scratch: None,
            history,
            background,
        }
    }

    fn texture(d: &Device, size: [u32; 2], label: &str, format: TextureFormat) -> TextureView {
        d.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
    }
    fn bind(d: &Device, p: &RenderPipeline, view: &TextureView) -> BindGroup {
        d.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &p.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(view),
            }],
        })
    }

    pub fn mask(&self, d: &Device, size: [u32; 2]) -> Mask {
        let view = Self::texture(d, size, "Stroke masks", MASK);
        let masks = self.ink.each_ref().map(|p| Self::bind(d, p, &view));
        Mask { view, masks }
    }

    pub fn restore(&self, pass: &mut RenderPass<'_>, layers: &Layers) {
        pass.set_pipeline(&self.restore);
        pass.set_bind_group(0, &layers.background, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn paint(
        &self,
        pass: &mut RenderPass<'_>,
        mask: &Mask,
        mode: BlendMode,
        range: std::ops::Range<u32>,
    ) {
        let i = match mode {
            BlendMode::Normal => 0,
            BlendMode::Multiply => 1,
        };
        pass.set_pipeline(&self.ink[i]);
        pass.set_bind_group(0, &mask.masks[i], &[]);
        pass.draw(0..6, range);
    }
}

pub(super) fn pass<'a>(
    encoder: &'a mut CommandEncoder,
    view: &TextureView,
    load: LoadOp<Color>,
) -> RenderPass<'a> {
    encoder.begin_render_pass(&RenderPassDescriptor {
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
