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
        live: true,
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
            mesh.append(&d, &q, &mut encoder, &c.strokes()[0], Pipeline::default()),
            1
        );
        assert_eq!(
            mesh.append(&d, &q, &mut encoder, &c.strokes()[0], Pipeline::default()),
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
    snapshot_at(scene, c, None, 1.)
}
fn snapshot_at(scene: &mut Scene, c: &Canvas, cursor_dip: Option<[f64; 2]>, dpi: f64) -> Vec<u8> {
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
            cursor_dip,
            width: W,
            height: H,
            dpi,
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

#[test]
fn eraser_ring_moves_before_release_and_leaves_no_trail() {
    use stonenote_core::Tool;
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let mut scene = Scene::new(d, q, TextureFormat::Bgra8Unorm);
    let mut c = Canvas::default();
    for y in [50., 120.] {
        c.contact(1, 1, [110., y], Some(1.), false);
        c.end(1);
    }
    let dpi = 2.;
    let base = snapshot_at(&mut scene, &c, None, dpi);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 20 });
    let ring = |pixels: &[u8], x: usize| {
        let offset = (100 * W as usize + x + 20) * 4;
        pixels[offset + 1] > pixels[offset + 2] && pixels[offset + 2] < 120
    };
    let hover = snapshot_at(&mut scene, &c, Some([30., 50.]), dpi);
    assert!(ring(&hover, 60));
    assert_eq!(c.strokes().len(), 2);
    let mut previous = 60;
    for x in [60, 110, 180] {
        let p = [x as f64, 50.];
        c.contact(3, 2, p, None, false);
        assert!(c.is_erasing(3));
        let frame = snapshot_at(&mut scene, &c, Some(p), dpi);
        assert!(ring(&frame, x * 2));
        assert!(!ring(&frame, previous));
        assert_eq!(scene.updated, 0);
        assert_eq!(scene.visible, if x < 110 { 2 } else { 1 });
        previous = x * 2;
    }
    c.end(3);
    assert!(c.undo());
    assert_eq!(snapshot_at(&mut scene, &c, None, dpi), base);
    c.zoom(3, [0.; 2], 3.);
    let zoomed = snapshot_at(&mut scene, &c, Some([180., 50.]), dpi);
    assert!(ring(&zoomed, 360));
    c.set_tool(Tool::Pen);
    assert_eq!(
        snapshot_at(&mut scene, &c, Some([180., 50.]), dpi),
        snapshot_at(&mut scene, &c, None, dpi)
    );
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
    let mut c = ramp(false);
    let raw = c.strokes()[0].samples().to_vec();
    assert_eq!(c.geometry(), Geometry::Tangent);
    let tangent = snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 4);
    c.set_ink(c.ink(), Geometry::Projected);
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
    c.set_ink(c.ink(), Geometry::Tangent);
    assert_eq!(snapshot(&mut scene, &c), tangent);
    assert_eq!(scene.updated, 0);
    scene.antialias = false;
    let hard = snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 0);
    assert_ne!(hard, tangent);
    scene.antialias = true;
    c.set_ink(
        Pipeline {
            pressure: stonenote_ink::Pressure::Gamma(2.),
            ..c.ink()
        },
        c.geometry(),
    );
    assert_ne!(snapshot(&mut scene, &c), tangent);
    assert_eq!(scene.updated, 4);
    c.set_ink(Pipeline::default(), c.geometry());
    assert_eq!(snapshot(&mut scene, &c), tangent);
    assert_eq!(c.strokes()[0].samples(), raw);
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

#[test]
fn history_reuses_survivors_and_replaces_equal_length_strokes() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let mut scene = Scene::new(d, q, TextureFormat::Bgra8Unorm);
    let mut c = Canvas::default();
    let draw = |c: &mut Canvas, end: [f64; 2]| {
        c.contact(1, 1, [90., 90.], None, false);
        c.contact(1, 2, end, None, false);
        c.end(1);
    };
    draw(&mut c, [30., 90.]);
    let first = snapshot(&mut scene, &c);
    draw(&mut c, [90., 240.]);
    let both = snapshot(&mut scene, &c);
    assert_ne!(first, both);
    assert_eq!(scene.updated, 2);
    // No intervening frame. Same count, origin, pipeline and sample count.
    assert!(c.undo());
    draw(&mut c, [300., 90.]);
    let branch = snapshot(&mut scene, &c);
    assert_ne!(branch, both);
    assert_eq!(scene.updated, 2);
    assert_eq!(scene.meshes.len(), 2);
    assert!(c.undo());
    assert_eq!(snapshot(&mut scene, &c), first);
    assert_eq!(scene.updated, 0);
    assert_eq!(scene.meshes.len(), 1);
    assert!(c.redo());
    assert_eq!(snapshot(&mut scene, &c), branch);
    assert_eq!(scene.updated, 2);
    assert!(c.clear());
    assert!(snapshot(&mut scene, &c).iter().all(|&v| v == 255));
    assert!(scene.meshes.is_empty());
    assert!(c.undo());
    assert_eq!(snapshot(&mut scene, &c), branch);
}

#[test]
fn erasing_middle_stroke_keeps_surviving_meshes_and_restores_pixels() {
    use stonenote_core::Tool;
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let mut scene = Scene::new(d, q, TextureFormat::Bgra8Unorm);
    let mut c = Canvas::default();
    for y in [40., 100., 160.] {
        c.contact(1, 1, [10., y], None, false);
        c.contact(1, 2, [300., y], None, false);
        c.end(1);
    }
    let original = snapshot(&mut scene, &c);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 20 });
    c.contact(2, 3, [150., 100.], None, false);
    let erased = snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 0);
    assert_eq!(scene.visible, 2);
    for y in 0..H {
        let i = (y * W * 4) as usize;
        let row = i..i + (W * 4) as usize;
        if (95..105).contains(&y) {
            assert!(erased[row].iter().all(|&v| v == 255));
        } else {
            assert_eq!(original[row.clone()], erased[row]);
        }
    }
    assert_ne!(original, erased);
    c.end(2);
    assert!(c.undo());
    assert_eq!(snapshot(&mut scene, &c), original);
    assert_eq!(scene.updated, 2);
    assert!(c.redo());
    assert_eq!(snapshot(&mut scene, &c), erased);
    assert_eq!(scene.updated, 0);
}

#[test]
fn area_eraser_renders_round_caps_live_and_reuses_unaffected_meshes() {
    use stonenote_core::Tool;
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let mut scene = Scene::new(d, q, TextureFormat::Bgra8Unorm);
    let mut c = Canvas::default();
    c.set_ink(
        Pipeline {
            brush: stonenote_ink::Brush::Fixed { width: 10. },
            ..Default::default()
        },
        Geometry::Tangent,
    );
    for y in [50.5, 150.5] {
        c.contact(1, 1, [20.5, y], None, false);
        c.contact(1, 2, [450.5, y], None, false);
        c.end(1);
    }
    let before = snapshot(&mut scene, &c);
    c.set_tool(Tool::AreaEraser { diameter_dip: 20 });
    let at = [120.5, 50.5];
    c.contact(2, 3, at, None, false);
    let ring = snapshot_at(&mut scene, &c, Some(at), 1.);
    assert_eq!((scene.visible, scene.updated), (3, 4));
    let first = snapshot(&mut scene, &c);
    assert_ne!(first, ring);
    assert_eq!(scene.updated, 0);
    let blue = |x: usize, y: usize| first[4 * (W as usize * y + x)];
    let solid = before[4 * (50 * W as usize + 120)];
    assert!(solid < 64);
    assert_eq!([blue(109, 50), blue(131, 50)], [solid; 2]);
    assert!(blue(109, 54) > 220 && blue(131, 54) > 220);
    assert!((111..130).all(|x| blue(x, 50) == 255));
    // Move above the stroke, then back down for a second cut in one gesture.
    for pos in [[120.5, 10.5], [260.5, 10.5], [260.5, 50.5]] {
        c.contact(2, 4, pos, None, false);
    }
    let after = snapshot(&mut scene, &c);
    assert_eq!((scene.visible, scene.updated), (4, 4));
    assert!(c.strokes()[1].samples().is_empty());
    assert_eq!(after[4 * (50 * W as usize + 190)], solid);
    assert_eq!(after[4 * (50 * W as usize + 260)], 255);
    let bottom = 4 * 100 * W as usize;
    assert_eq!(after[bottom..], before[bottom..]);
    c.end(2);
    assert!(c.undo());
    assert_eq!(snapshot(&mut scene, &c), before);
    assert_eq!(scene.updated, 2);
    assert!(c.redo());
    assert_eq!(snapshot(&mut scene, &c), after);
    assert_eq!(scene.updated, 6);
    c.set_tool(Tool::Pen);
    c.contact(3, 5, [400., 260.], None, false);
    snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 1);
    c.contact(3, 6, [420., 260.], None, false);
    snapshot(&mut scene, &c);
    assert_eq!(scene.updated, 1);
}
