//! CPU submission timings are diagnostic only. The assertions check work,
//! independent of adapter speed. Run this test alone with --nocapture.
use super::*;
use std::time::Instant;
use stonenote_core::StrokeStyle;
use stonenote_ink::Brush;

#[test]
fn cached_writing_after_a_thousand_strokes() {
    cached_writing(false);
}

#[test]
fn cached_writing_after_a_thousand_strokes_on_grid_paper() {
    cached_writing(true);
}

fn cached_writing(grid: bool) {
    use stonenote_core::paper::{PaperPreset, PaperScope};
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
    if grid {
        assert!(c.set_paper_style(PaperScope::Page(0), PaperPreset::Grid.style()));
    }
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
    let paper = (s.paper.uploads, s.paper.draws);
    assert!(paper.0 > 0);
    assert_eq!(paper.1, if grid { paper.0 } else { 0 });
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
    assert_eq!((s.paper.uploads, s.paper.draws), paper);
    for (label, mut times) in [("rebuild", replan), ("live", live), ("finish", finish)] {
        times.sort_by(f64::total_cmp);
        eprintln!(
            "grid={grid} {label} CPU submit ms P50 {:.4} P95 {:.4}",
            times[23], times[45]
        );
    }
}

/// Keep the visible workload fixed while growing both document types.
/// Timings include synchronous DX12 readback and are diagnostic only.
#[test]
#[ignore = "large DX12 workload"]
fn hundred_thousand_strokes_with_recovery() {
    use stonenote_core::{PageSize, storage::recovery::Journal};
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let mut scene = Scene::new(d, q, TextureFormat::Bgra8Unorm);
    for paged in [false, true] {
        scene.clear();
        let mut c = if paged {
            Canvas::paged(&[PageSize::new([512., 320.]).unwrap(); 1000]).unwrap()
        } else {
            Canvas::default()
        };
        let mut journal = Journal::default();
        let mut pan = Vec::new();
        let mut live = Vec::new();
        for page in 0..1000 {
            for i in 0..100 {
                let y = page as f64 * 344. + 10. + (i / 10) as f64 * 30.;
                for t in 0..32 {
                    c.contact(
                        1,
                        t,
                        [10. + (i % 10) as f64 * 50. + t as f64, y],
                        Some(0.5),
                        false,
                    );
                }
                c.end(1);
            }
        }
        let base = journal.capture(&mut c).unwrap();
        for page in [0, 100, 200, 300, 999, 0, 100, 200, 300, 999] {
            c.view.origin[1] = page as f64 * 344.;
            let start = Instant::now();
            snapshot(&mut scene, &c);
            pan.push(start.elapsed().as_secs_f64() * 1000.);
            assert_eq!(scene.visible, 100);
            assert!(scene.updated <= 3200);
            assert_eq!(scene.plan.draws.len(), 100);
            if paged {
                assert_eq!(scene.meshes.len(), 100);
            }
        }
        c.view.origin = [0.; 2];
        snapshot(&mut scene, &c);
        let mut pixels = vec![];
        for i in 0..48 {
            for k in 0..3 {
                c.contact(2, 3 * i + k, [30. + (3 * i + k) as f64, 180.], None, false);
            }
            let start = Instant::now();
            pixels = snapshot(&mut scene, &c);
            if i >= 8 {
                live.push(start.elapsed().as_secs_f64() * 1000.);
            }
            assert_eq!((scene.updated, scene.plan.draws.len()), (3, 1));
        }
        drop(base);
        scene.clear();
        assert_eq!(pixels, snapshot(&mut scene, &c));
        pan.sort_by(f64::total_cmp);
        live.sort_by(f64::total_cmp);
        eprintln!(
            "paged={paged} 100k strokes DX12 readback ms jump P50 {:.3} live P50 {:.3} P95 {:.3}",
            pan[4], live[19], live[37]
        );
    }
}
