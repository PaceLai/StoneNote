use stonenote_core::{Canvas, Stroke};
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
    buffer: Buffer,
    used: usize,
}
impl Mesh {
    fn append(&mut self, d: &Device, q: &Queue, e: &mut CommandEncoder, s: &Stroke) -> usize {
        let points = &s.points;
        if self.used == points.len() {
            return 0;
        }
        let bytes = points.len() as u64 * 24;
        if self.buffer.size() < bytes {
            let bigger = vertex_buffer(d, bytes.next_power_of_two());
            // Copy the immutable prefix on the GPU. Queue writes touch only the suffix.
            if self.used > 0 {
                e.copy_buffer_to_buffer(&self.buffer, 0, &bigger, 0, self.used as u64 * 24);
            }
            self.buffer = bigger;
        }
        let o = points[0].pos;
        let local = |i: usize| {
            let p = points[i];
            [
                (p.pos[0] - o[0]) as f32,
                (p.pos[1] - o[1]) as f32,
                p.width * 0.5,
            ]
        };
        let rows: Vec<_> = (self.used..points.len())
            .map(|i| [local(i.saturating_sub(1)), local(i)])
            .collect();
        q.write_buffer(
            &self.buffer,
            self.used as u64 * 24,
            bytemuck::cast_slice(&rows),
        );
        self.used = points.len();
        rows.len()
    }
}

fn ink_pipeline(device: &Device, format: TextureFormat) -> RenderPipeline {
    let shader = device.create_shader_module(include_wgsl!("ink.wgsl"));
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
                    array_stride: 24,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3],
                }),
                Some(VertexBufferLayout {
                    array_stride: 20,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![2=>Float32x2,3=>Float32,4=>Float32x2],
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
pub struct Renderer {
    composition_scale: f64,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    device: Device,
    queue: Queue,
    pipeline: RenderPipeline,
    meshes: Vec<Option<Mesh>>,
    cameras: Buffer,
    pub adapter: String,
    pub visible: usize,
    pub updated: usize,
}
impl Renderer {
    /// # Safety
    /// panel must be a live WinUI 3 ISwapChainPanelNative, on its UI thread.
    pub unsafe fn new(panel: *mut std::ffi::c_void, w: u32, h: u32) -> Result<Self, String> {
        let instance = Instance::default();
        let surface =
            unsafe { instance.create_surface_unsafe(SurfaceTargetUnsafe::SwapChainPanel(panel)) }
                .map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
                .map_err(|e| e.to_string())?;
        let mut config = surface
            .get_default_config(&adapter, w, h)
            .ok_or("DX12 无可用的画布格式")?;
        if let Some(format) = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| *f == TextureFormat::Bgra8Unorm || *f == TextureFormat::Rgba8Unorm)
        {
            config.format = format;
        }
        config.present_mode = PresentMode::Fifo;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);
        let pipeline = ink_pipeline(&device, config.format);
        let cameras = vertex_buffer(&device, 4096);
        Ok(Self {
            composition_scale: 0.,
            surface,
            config,
            device,
            queue,
            pipeline,
            meshes: vec![],
            cameras,
            adapter: adapter.get_info().name,
            visible: 0,
            updated: 0,
        })
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        if (self.config.width, self.config.height) != (w, h) {
            self.composition_scale = 0.;
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.device, &self.config);
        }
    }
    pub fn clear(&mut self) {
        self.meshes.clear();
    }
    pub fn draw(&mut self, c: &Canvas, dpi: f64) -> Result<bool, String> {
        if dpi != self.composition_scale {
            // XAML applies a composition scale. Cancel it once because the
            // render target and the shader already use physical pixels.
            let matrix = windows::Win32::Graphics::Dxgi::DXGI_MATRIX_3X2_F {
                _11: 1. / dpi as f32,
                _22: 1. / dpi as f32,
                ..Default::default()
            };
            unsafe {
                let hal = self
                    .surface
                    .as_hal::<hal::api::Dx12>()
                    .ok_or("Missing DX12 surface")?;
                let sc = hal.swap_chain().ok_or("Missing DXGI swap chain")?;
                sc.SetMatrixTransform(&matrix).map_err(|e| e.to_string())?;
            }
            self.composition_scale = dpi;
        }
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                self.composition_scale = 0.;
                return Ok(false);
            }
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(false),
            err => return Err(format!("DX12 画布不可用 {err:?}")),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let w = self.config.width;
        let h = self.config.height;
        let mut cameras = vec![];
        let mut visible = vec![];
        self.updated = 0;
        self.meshes.resize_with(c.strokes.len(), || None);
        for (s, slot) in c.strokes.iter().zip(&mut self.meshes) {
            if !s.visible(c.view, [w as f64 / dpi, h as f64 / dpi]) {
                continue;
            }
            let mesh = slot.get_or_insert_with(|| Mesh {
                buffer: vertex_buffer(&self.device, 1024),
                used: 0,
            });
            self.updated += mesh.append(&self.device, &self.queue, &mut encoder, s);
            visible.push(mesh);
            let [x, y] = c.view.screen(s.points[0].pos);
            cameras.push(
                [[
                    (x * dpi) as f32,
                    (y * dpi) as f32,
                    (c.view.zoom * dpi) as f32,
                    w as f32,
                    h as f32,
                ]; 6],
            );
        }
        self.visible = visible.len();
        if !visible.is_empty() {
            let data = bytemuck::cast_slice(&cameras);
            if self.cameras.size() < data.len() as u64 {
                self.cameras = vertex_buffer(&self.device, data.len().next_power_of_two() as u64);
            }
            self.queue.write_buffer(&self.cameras, 0, data);
        }
        let view = frame.texture.create_view(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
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
            for (i, mesh) in visible.into_iter().enumerate() {
                pass.set_vertex_buffer(0, mesh.buffer.slice(..));
                pass.set_vertex_buffer(1, self.cameras.slice(i as u64 * 120..));
                pass.draw(0..6, 0..mesh.used as u32);
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
