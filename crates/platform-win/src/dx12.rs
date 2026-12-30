use stonenote_core::{Canvas, Point};
use stonenote_render::{Scene, Target};
use wgpu::*;
pub struct Renderer {
    composition_scale: f64,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    device: Device,
    queue: Queue,
    pub scene: Scene,
    pub adapter: String,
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
        let scene = Scene::new(device.clone(), queue.clone(), config.format);
        Ok(Self {
            composition_scale: 0.,
            surface,
            config,
            device,
            queue,
            scene,
            adapter: adapter.get_info().name,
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
    pub fn draw(
        &mut self,
        c: &Canvas,
        dpi: f64,
        cursor_dip: Option<Point>,
    ) -> Result<bool, String> {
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
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.scene.clear();
                self.surface.configure(&self.device, &self.config);
                self.composition_scale = 0.;
                return Ok(false);
            }
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(false),
            err => return Err(format!("DX12 画布不可用 {err:?}")),
        };
        let view = frame.texture.create_view(&Default::default());
        self.scene.render(
            c,
            Target {
                view: &view,
                cursor_dip,
                width: self.config.width,
                height: self.config.height,
                dpi,
            },
        );
        self.queue.present(frame);
        Ok(true)
    }
}
