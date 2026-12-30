//! Offscreen A/B. No platform events, Surface or display timing.
use crate::{
    raster::{Raster, TILE},
    stats,
};
use hayro::{hayro_syntax::Pdf, vello_cpu::Pixmap};
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use stonenote_core::{Canvas, StrokeStyle};
use stonenote_render::{Scene, Target};
use wgpu::*;

const SIDE: u32 = TILE as u32 * 2;
const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
const SIZE: Extent3d = Extent3d {
    width: SIDE,
    height: SIDE,
    depth_or_array_layers: 1,
};
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 120);
type Tile = (usize, Pixmap);

struct Gpu {
    device: Device,
    queue: Queue,
    pdf: Texture,
    ink: TextureView,
    output: Texture,
    pipeline: RenderPipeline,
    bind: BindGroup,
}
impl Gpu {
    fn new() -> crate::Result<Self> {
        let adapter = pollster::block_on(Instance::default().request_adapter(&Default::default()))?;
        println!(
            "adapter={} backend={:?}",
            adapter.get_info().name,
            adapter.get_info().backend
        );
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))?;
        let texture = |usage| {
            device.create_texture(&TextureDescriptor {
                label: None,
                size: SIZE,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: FORMAT,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let pdf = texture(TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING);
        let ink = texture(TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING)
            .create_view(&Default::default());
        let output = texture(TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: None,
            source: ShaderSource::Wgsl(include_str!("combine.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("combine"),
                compilation_options: Default::default(),
                targets: &[Some(FORMAT.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        });
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&pdf.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&ink),
                },
            ],
        });
        Ok(Self {
            device,
            queue,
            pdf,
            ink,
            output,
            pipeline,
            bind,
        })
    }
    fn upload(&self, (i, pm): Tile) {
        let mut dest = self.pdf.as_image_copy();
        dest.origin.x = (i % 2 * TILE) as u32;
        dest.origin.y = (i / 2 * TILE) as u32;
        let edge = TILE as u32;
        self.queue.write_texture(
            dest,
            pm.data_as_u8_slice(),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(edge * 4),
                rows_per_image: None,
            },
            Extent3d {
                width: edge,
                height: edge,
                depth_or_array_layers: 1,
            },
        );
    }
    fn present_offscreen(&self, scene: &mut Scene, c: &Canvas) {
        scene.render(
            c,
            Target {
                view: &self.ink,
                cursor_dip: None,
                width: SIDE,
                height: SIDE,
                dpi: 1.,
            },
        );
        let mut enc = self.device.create_command_encoder(&Default::default());
        let view = self.output.create_view(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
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
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        self.device.poll(PollType::wait_indefinitely()).unwrap();
    }
    fn readback(&self) -> Vec<u8> {
        let buf = self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: u64::from(SIDE * SIDE * 4),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            self.output.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buf,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIDE * 4),
                    rows_per_image: None,
                },
            },
            SIZE,
        );
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(MapMode::Read, |r| r.unwrap());
        self.device.poll(PollType::wait_indefinitely()).unwrap();
        slice.get_mapped_range().unwrap().to_vec()
    }

    fn trial(&self, n: usize, rx: Option<&Receiver<Tile>>) -> Vec<u8> {
        let mut scene = Scene::new(self.device.clone(), self.queue.clone(), FORMAT);
        let mut canvas = Canvas::default();
        canvas.set_pen_style(StrokeStyle {
            rgb: [0; 3],
            ..Default::default()
        });
        let mut times = Vec::with_capacity(n);
        let mut uploaded = 0;
        let mut late = 0;
        let mut samples = 0;
        let mut next = Instant::now();
        for f in 0..n + 24 {
            // Pace starts at 120 Hz. Avoid a burst after a missed slot.
            thread::sleep(next.saturating_duration_since(Instant::now()));
            let start = Instant::now();
            if f >= 24 && start > next + FRAME {
                late += 1;
            }
            next = if start > next + FRAME {
                start + FRAME
            } else {
                next + FRAME
            };
            let count = 2 + f % 2;
            for _ in 0..count {
                let x = (samples % 300) as f64;
                canvas.contact(
                    1,
                    samples,
                    [50. + x * 3., 400. + 80. * (x * 0.08).sin()],
                    Some(0.6),
                    false,
                );
                samples += 1;
                if samples % 300 == 0 {
                    canvas.end(1);
                }
            }
            if let Some(tile) = rx.and_then(|r| r.try_recv().ok()) {
                self.upload(tile);
                uploaded += usize::from(f >= 24);
            }
            self.present_offscreen(&mut scene, &canvas);
            let elapsed = start.elapsed();
            assert_eq!(
                scene.updated, count,
                "only new pen segments should be uploaded"
            );
            if f >= 24 {
                times.push(elapsed);
            }
        }
        assert_eq!(
            canvas
                .strokes()
                .iter()
                .map(|s| s.point_count())
                .sum::<usize>(),
            samples as usize
        );
        let over = times.iter().filter(|&&v| v > FRAME).count();
        println!(
            "refresh={} frames={n} uploaded_mib={uploaded} over_budget={over} late_starts={late} {}",
            rx.is_some(),
            stats(&mut times)
        );
        self.readback()
    }
}

fn tile(page: &Raster<'_>, i: usize) -> Tile {
    let [w, h] = page.size();
    let origin = [
        w.saturating_sub(1024) / 2 + i % 2 * TILE,
        h.saturating_sub(1024) / 2 + i / 2 * TILE,
    ];
    (i, page.region(1, origin, [TILE; 2], 0))
}

pub fn run(
    page: &Raster<'_>,
    bytes: Arc<Vec<u8>>,
    idx: usize,
    n: usize,
    settings: hayro::hayro_interpret::InterpreterSettings,
) -> crate::Result<()> {
    let gpu = Gpu::new()?;
    // Same tiles in both trials. Artificial invalidations keep the worker busy.
    for i in 0..4 {
        gpu.upload(tile(page, i));
    }
    let baseline = gpu.trial(n, None);
    let (tx, rx) = sync_channel(2);
    let worker = thread::spawn(move || {
        let pdf = Pdf::new(bytes).unwrap();
        let page = Raster::new(&pdf.pages()[idx], settings);
        for i in (0..4).cycle() {
            if tx.send(tile(&page, i)).is_err() {
                break;
            }
        }
        page.warnings()
    });
    gpu.upload(rx.recv()?);
    let refresh = gpu.trial(n, Some(&rx));
    drop(rx);
    let warnings = worker.join().map_err(|_| "PDF worker failed")?;
    if refresh != baseline {
        return Err("A/B final GPU images differ".into());
    }
    println!("identical_final_pixels=true worker_warnings={warnings}");
    Ok(())
}
