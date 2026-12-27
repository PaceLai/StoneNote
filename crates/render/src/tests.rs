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
        buffer: vertex_buffer(&d, 24),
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
