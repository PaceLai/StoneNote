//! CPU submission timings are diagnostic only. The assertions check work,
//! independent of adapter speed. Run this test alone with --nocapture.
use super::*;
use std::time::Instant;
use stonenote_core::StrokeStyle;
use stonenote_ink::Brush;

#[test]
fn cached_writing_after_a_thousand_strokes() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let format = TextureFormat::Bgra8Unorm;
    let mut s = Scene::new(d, q, format);
    let tex = s.device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 1920,
            height: 1080,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    let frame = |s: &mut Scene, c: &Canvas| {
        let start = Instant::now();
        s.render(
            c,
            Target {
                view: &view,
                cursor_dip: None,
                width: 1920,
                height: 1080,
                dpi: 1.,
            },
        );
        let ms = start.elapsed().as_secs_f64() * 1000.;
        s.device.poll(PollType::wait_indefinitely()).unwrap();
        ms
    };
    let mut c = Canvas::default();
    for i in 0..1000 {
        c.set_pen_style(StrokeStyle {
            brush: Brush::Fixed { width: 3. },
            rgb: [(i % 256) as u8, 90, 160],
            opacity: 180,
            ..Default::default()
        });
        for j in 0..32 {
            let x = (i % 40) as f64 * 47. + j as f64;
            let y = (i / 40) as f64 * 42. + 20. + 12. * (j as f64 * 0.2).sin();
            c.contact(1, j, [x, y], None, false);
        }
        c.end(1);
    }
    frame(&mut s, &c);
    assert_eq!(s.updated, 32000);
    let mut replan = vec![];
    let mut live = vec![];
    let mut finish = vec![];
    for i in 0..56 {
        s.antialias = !s.antialias;
        let ms = frame(&mut s, &c);
        assert_eq!(s.updated, 0);
        assert_eq!(s.plan.draws.len(), 1000);
        if i >= 8 {
            replan.push(ms);
        }
    }
    for i in 0..56 {
        for j in 0..3 {
            c.contact(1, i * 3 + j, [100. + (i * 3 + j) as f64, 80.], None, false);
        }
        let ms = frame(&mut s, &c);
        assert_eq!((s.visible, s.updated), (1001, 3));
        assert_eq!(s.plan.draws.len(), 1);
        assert_eq!(s.plan.draws[0].first_segment, i as u32 * 3);
        if i >= 8 {
            live.push(ms);
        }
    }
    for i in 0..56 {
        c.contact(1, 200 + i, [300., 120.], None, false);
        c.end(1);
        let ms = frame(&mut s, &c);
        assert_eq!(s.updated, 1);
        assert_eq!(s.plan.draws.len(), 1);
        assert_ne!(s.plan.draws[0].first_segment, 0);
        if i >= 8 {
            finish.push(ms);
        }
        c.contact(1, 201 + i, [50., 120.], None, false);
        frame(&mut s, &c);
    }
    for (label, mut times) in [("rebuild", replan), ("live", live), ("finish", finish)] {
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{label} CPU submit ms P50 {:.4} P95 {:.4}",
            times[23], times[45]
        );
    }
}
