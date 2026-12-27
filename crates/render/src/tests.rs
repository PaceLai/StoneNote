use super::*;

#[test]
fn offscreen_dx12_incremental_ink() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    eprintln!("Adapter: {}", adapter.get_info().name);
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let format = TextureFormat::Bgra8Unorm;
    let pipeline = ink_pipeline(&d, format);
    let size = Extent3d {
        width: 64,
        height: 64,
        depth_or_array_layers: 1,
    };
    let target = d.create_texture(&TextureDescriptor {
        label: None,
        size,
        format,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    let mut c = Canvas::default();
    let mut mesh = Mesh {
        buffer: vertex_buffer(&d, SEGMENT_BYTES),
        used: 0,
        ink: Pipeline::default(),
    };
    let camera = vertex_buffer(&d, CAMERA_BYTES);
    q.write_buffer(
        &camera,
        0,
        bytemuck::cast_slice(&[[8.5f32, 16.5, 1., 64., 64., 0., 1.]; 6]),
    );
    for (i, (pos, pressure)) in [
        ([8.5, 16.5], None),
        ([48.5, 16.5], None),
        ([48.5, 48.5], Some(0.0)),
        ([8.5, 48.5], Some(1.0)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut encoder = d.create_command_encoder(&Default::default());
        c.contact(1, i as u64, pos, pressure, false);
        assert_eq!(
            mesh.append(&d, &q, &mut encoder, &c.strokes[0], Pipeline::default()),
            1
        );
        assert_eq!(
            mesh.append(&d, &q, &mut encoder, &c.strokes[0], Pipeline::default()),
            0
        );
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
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, mesh.buffer.slice(..));
            pass.set_vertex_buffer(1, camera.slice(..));
            pass.draw(0..6, 0..mesh.used as u32);
        }
        let read = d.create_buffer(&BufferDescriptor {
            label: None,
            size: 64 * 256,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: None,
                },
            },
            size,
        );
        q.submit([encoder.finish()]);
        let slice = read.slice(..);
        slice.map_async(MapMode::Read, |result| result.unwrap());
        d.poll(PollType::wait_indefinitely()).unwrap();
        let pixels = slice.get_mapped_range().unwrap();
        let blue = |x: usize, y: usize| pixels[y * 256 + x * 4];
        assert_eq!(blue(0, 0), 255);
        assert!(blue(8, 16) < 64);
        assert!((64..255).contains(&blue(8, 17)));
        assert_eq!(blue(32, 16) < 64, i >= 1);
        if i == 3 {
            // The last segment ramps from light on the right to heavy on the left.
            let thickness = |x| (38..59).filter(|&y| blue(x, y) < 128).count();
            assert_eq!([thickness(42), thickness(28), thickness(14)], [3, 7, 11]);
        }
    }
}

// Exercise the real scene, including culling, cached stroke uploads and
// display-mode changes. Texture rows are naturally 256-byte aligned.
const W: u32 = 512;
const H: u32 = 320;
fn snapshot(scene: &mut Scene, c: &Canvas) -> Vec<u8> {
    let size = Extent3d {
        width: W,
        height: H,
        depth_or_array_layers: 1,
    };
    let tex = scene.device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Bgra8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    scene.render(
        c,
        Target {
            view: &tex.create_view(&Default::default()),
            width: W,
            height: H,
            dpi: 1.,
        },
    );
    let d = &scene.device;
    let read = d.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(W * H * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = d.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        tex.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &read,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(W * 4),
                rows_per_image: None,
            },
        },
        size,
    );
    scene.queue.submit([encoder.finish()]);
    let slice = read.slice(..);
    slice.map_async(MapMode::Read, |result| result.unwrap());
    d.poll(PollType::wait_indefinitely()).unwrap();
    slice.get_mapped_range().unwrap().to_vec()
}

fn ramp(reverse: bool) -> Canvas {
    let mut c = Canvas::default();
    c.zoom(0, [0., 0.], 22.);
    for i in 0..4 {
        let j = if reverse { 3 - i } else { i } as f64;
        c.contact(
            1,
            i + 1,
            [64. + 86. * j, 160.],
            Some(0.08 + 0.30 * j),
            false,
        );
    }
    c
}

#[test]
fn offscreen_envelope_matches_dense_disc_sweep_and_switches_without_reupload() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let mut scene = Scene::new(d, q, TextureFormat::Bgra8Unorm);
    let c = ramp(false);
    let raw = c.strokes[0].samples().to_vec();
    assert_eq!(scene.geometry, Geometry::Tangent);
    let tangent = snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 4);
    scene.geometry = Geometry::Projected;
    let old = snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 0);
    if let Some(dir) = std::env::var_os("STONENOTE_CAPTURE_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::write(dir.join("projected.bgra"), &old).unwrap();
        std::fs::write(dir.join("tangent.bgra"), &tangent).unwrap();
    }
    let mut filled = 0;
    // Independent reference: sweep 4097 circles with linearly varying radii.
    // No angle, line intersection or tangent formulas in this test oracle.
    for x in (40..454).step_by(3) {
        let mut height = 0.0f64;
        for j in 0..=4096 {
            let t = j as f64 / 4096.;
            let radius = 11. * (0.6 + 12. * (0.08 + 0.90 * t));
            let dx = x as f64 + 0.5 - (64. + 258. * t);
            height = height.max(radius * radius - dx * dx);
        }
        for y in 0..H {
            let k = ((y * W + x) * 4) as usize;
            let delta = (y as f64 + 0.5 - 160.).abs() - height.sqrt();
            if delta.abs() > 0.2 {
                assert_eq!(tangent[k] < 145, delta < 0., "x={x}, y={y}");
            }
            if old[k] > 220 && tangent[k] < 65 {
                filled += 1
            }
        }
    }
    assert!(filled > 20);
    scene.geometry = Geometry::Tangent;
    assert_eq!(snapshot(&mut scene, &c), tangent);
    assert_eq!(scene.updated, 0);
    scene.antialias = false;
    let hard = snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 0);
    assert_ne!(hard, tangent);
    scene.antialias = true;
    scene.ink.pressure = stonenote_ink::Pressure::Gamma(2.);
    assert_ne!(snapshot(&mut scene, &c), tangent);
    assert_eq!(scene.updated, 4);
    scene.ink = Pipeline::default();
    assert_eq!(snapshot(&mut scene, &c), tangent);
    assert_eq!(c.strokes[0].samples(), raw);
    scene.clear();
    let reverse = snapshot(&mut scene, &ramp(true));
    assert!(tangent.iter().zip(reverse).all(|(x, y)| x.abs_diff(y) <= 1));

    // A large, stationary pressure increase and an enclosed small disc
    // must be indistinguishable from a single tap at full pressure.
    scene.clear();
    let mut tap = Canvas::default();
    tap.contact(1, 1, [80., 80.], Some(1.), false);
    let dot = snapshot(&mut scene, &tap);
    tap.contact(1, 2, [80., 80.], Some(0.), false);
    tap.contact(1, 3, [81., 80.], Some(0.2), false);
    assert_eq!(snapshot(&mut scene, &tap), dot);
    assert_eq!(scene.updated, 2);
}
