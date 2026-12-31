use super::*;
use stonenote_core::{BlendMode, Point, StrokeStyle, Tool};
use stonenote_ink::{Brush, Pressure};

#[path = "media.rs"]
mod media;
#[path = "paper.rs"]
mod paper;

const RED: StrokeStyle = StrokeStyle {
    brush: Brush::Fixed { width: 12. },
    rgb: [255, 0, 0],
    opacity: 255,
    blend: BlendMode::Normal,
};
const BLUE: StrokeStyle = StrokeStyle {
    rgb: [0, 0, 255],
    ..RED
};
const GLASS: StrokeStyle = StrokeStyle {
    opacity: 77,
    ..BLUE
};
const MARKER: StrokeStyle = StrokeStyle {
    rgb: [255, 224, 0],
    opacity: 166,
    blend: BlendMode::Multiply,
    ..RED
};

fn scene(format: TextureFormat) -> Scene {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    Scene::new(d, q, format)
}

fn stroke(c: &mut Canvas, style: StrokeStyle, points: &[Point]) -> StrokeId {
    c.set_pen_style(style);
    let mut id = None;
    for p in points {
        id = c.contact(1, 100, *p, Some(0.6), false);
    }
    c.end(1);
    id.unwrap()
}

// A separate, uncached render uses one full-screen mask per stroke, with
// no culling, atlas translations, scissoring to bounds or retained prefix.
fn compare(
    scene: &mut Scene,
    reference: &mut Scene,
    c: &Canvas,
    dpi: f64,
    size: [u32; 2],
) -> Vec<u8> {
    // Rebuild all ink from scratch while retaining the same source pixels.
    reference.cache = Cache::default();
    reference.meshes.clear();
    reference.plan.serial = true;
    reference.antialias = scene.antialias;
    let [w, h] = size;
    let frame = snapshot_size(scene, c, None, dpi, w, h);
    let full = snapshot_size(reference, c, None, dpi, w, h);
    if let Some((i, (a, b))) = frame
        .iter()
        .zip(&full)
        .enumerate()
        .find(|(_, (a, b))| a.abs_diff(**b) > 1)
    {
        panic!(
            "channel mismatch at ({},{}), {} vs {}",
            i / 4 % w as usize,
            i / 4 / w as usize,
            a,
            b
        );
    }
    frame
}
fn pixel(frame: &[u8], x: usize, y: usize) -> [u8; 4] {
    let p = (y * W as usize + x) * 4;
    frame[p..p + 4].try_into().unwrap()
}

#[test]
fn pressure_gaps_remain_blank_with_live_and_cached_ink() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let mut c = Canvas::default();
    c.set_pen_style(StrokeStyle {
        brush: Brush::default(),
        ..RED
    });
    let filter = stonenote_ink::PressureFilter::new(150, true).unwrap();
    let point = |c: &mut Canvas, x: u64, p| {
        c.contact_with_filter(1, x, [x as f64, 50.], Some(p), false, filter);
    };
    point(&mut c, 10, 0.1);
    let blank = snapshot(&mut s, &c);
    point(&mut c, 40, 1.);
    point(&mut c, 80, 1.);
    let first = snapshot(&mut s, &c);
    point(&mut c, 100, 0.05);
    assert_eq!(snapshot(&mut s, &c), first);
    point(&mut c, 150, 1.);
    point(&mut c, 180, 1.);
    let live = compare(&mut s, &mut reference, &c, 1., [W, H]);
    point(&mut c, 220, 0.);
    c.end(1);
    assert_eq!(snapshot(&mut s, &c), live);
    for x in [10, 110, 220] {
        assert_eq!(pixel(&live, x, 50), [255; 4]);
    }
    for x in [60, 160] {
        assert_eq!(pixel(&live, x, 50), [255, 0, 0, 255]);
    }
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), blank);
    assert!(c.redo());
    assert_eq!(snapshot(&mut s, &c), live);
}

#[test]
fn document_order_rgb_only_edits_and_multiply_on_opaque_paper() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    let horizontal = |x: f64| [[x - 25., 50.], [x + 25., 50.]];
    let vertical = |x: f64| [[x, 25.], [x, 75.]];
    stroke(&mut c, RED, &horizontal(50.));
    let top = stroke(&mut c, BLUE, &vertical(50.));
    stroke(&mut c, BLUE, &horizontal(120.));
    stroke(&mut c, RED, &vertical(120.));
    let black = StrokeStyle { rgb: [0; 3], ..RED };
    stroke(&mut c, black, &horizontal(190.));
    let marker = stroke(&mut c, MARKER, &vertical(190.));
    stroke(&mut c, black, &horizontal(260.));
    stroke(
        &mut c,
        StrokeStyle {
            blend: BlendMode::Normal,
            ..MARKER
        },
        &vertical(260.),
    );
    stroke(
        &mut c,
        StrokeStyle { opacity: 0, ..BLUE },
        &horizontal(260.),
    );
    let original = snapshot(&mut s, &c);
    assert_eq!(pixel(&original, 50, 50), [0, 0, 255, 255]);
    assert_eq!(pixel(&original, 120, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&original, 190, 50), [0, 0, 0, 255]);
    assert_eq!(pixel(&original, 260, 50), [166, 146, 0, 255]);
    assert_eq!(pixel(&original, 190, 30), [255, 235, 89, 255]);
    assert!(c.recolor(&[marker, top], [0, 255, 0]));
    let changed = snapshot(&mut s, &c);
    assert_eq!(s.updated, 0);
    assert_eq!(pixel(&changed, 50, 50), [0, 255, 0, 255]);
    assert_eq!(pixel(&changed, 190, 50), [0, 0, 0, 255]);
    assert_eq!(pixel(&changed, 190, 30), [89, 255, 89, 255]);
    assert!(c.undo());
    assert_eq!(original, snapshot(&mut s, &c));
    assert!(c.redo());
    assert_eq!(changed, snapshot(&mut s, &c));
    assert!(c.clear());
    assert!(snapshot(&mut s, &c).iter().all(|&x| x == 255));
    assert!(c.undo());
    assert_eq!(changed, snapshot(&mut s, &c));
}

#[test]
fn retained_mask_handles_growth_self_crossing_and_multiple_pen_ups_between_frames() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let mut c = Canvas::default();
    c.set_pen_style(GLASS);
    let point = [350.5, 200.5];
    c.contact(1, 1, point, None, false);
    let tap = snapshot(&mut s, &c);
    assert_eq!(pixel(&tap, 350, 200), [178, 178, 255, 255]);
    for i in 2..=64 {
        c.contact(1, i, point, None, false);
    }
    assert_eq!(tap, compare(&mut s, &mut reference, &c, 1., [W, H]));
    assert_eq!(s.updated, 63);
    assert_eq!(s.plan.draws[0].first_segment, 1);
    assert_eq!(tap, snapshot(&mut s, &c));
    for p in [[90.5, 60.5], [90.5, 200.5], [350.5, 60.5], point] {
        c.contact(1, 65, p, None, false);
    }
    let drawn = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.plan.draws[0].first_segment, 64);
    assert_eq!(s.updated, 4);
    assert_eq!(pixel(&drawn, 220, 130), [178, 178, 255, 255]);
    // The final batch arrives with pen-up and another complete stroke.
    c.contact(1, 66, [390.5, 240.5], None, false);
    c.end(1);
    stroke(&mut c, GLASS, &[point]);
    c.set_pen_style(MARKER);
    c.contact(2, 101, [400., 180.], None, false);
    let next = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.plan.draws[0].first_segment, 68);
    assert_eq!(s.updated, 3);
    assert_eq!(pixel(&next, 350, 200), [124, 124, 255, 255]);
    assert_eq!(pixel(&next, 390, 240), [178, 178, 255, 255]);
    c.end(2);
    assert_eq!(next, snapshot(&mut s, &c));
    assert_eq!(next, snapshot(&mut s, &c));
    assert!(s.plan.draws.is_empty());
    assert!(s.cache.mask.is_none());
}

#[test]
fn atlas_matches_serial_across_clips_pages_dpi_resize_and_live_algorithm_changes() {
    let mut s = scene(TextureFormat::Bgra8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let mut c = Canvas::default();
    c.view.origin = [1e10, -1e10];
    c.zoom(0, [0.; 2], 32.);
    for i in 0..32 {
        let style = [GLASS, MARKER, RED, GLASS][i % 4];
        let x = (i * 77 % 560) as f64 - 40.5;
        let y = (i * 51 % 340) as f64 - 17.25;
        stroke(
            &mut c,
            StrokeStyle {
                brush: Brush::Fixed { width: 0.425 },
                ..style
            },
            &[[x, y], [x + 65., y + 28.]],
        );
    }
    for style in [GLASS, MARKER, GLASS] {
        stroke(
            &mut c,
            StrokeStyle {
                brush: Brush::Fixed { width: 0.8 },
                ..style
            },
            &[[-400., -220.], [820., 480.]],
        );
    }
    c.set_pen_style(StrokeStyle {
        brush: Brush::PressurePen { min: 0.1, max: 1.5 },
        ..GLASS
    });
    c.contact(2, 101, [110., 90.], Some(0.3), false);
    c.contact(2, 102, [160., 160.], Some(0.8), false);
    compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert!(s.plan.batches.len() > 3);
    assert!(s.plan.batches.iter().any(|page| page.len() > 1));
    c.view.origin[0] += 0.25;
    compare(&mut s, &mut reference, &c, 1.5, [W, H]);
    c.set_algorithms(Pressure::Gamma(2.), Geometry::Projected);
    compare(&mut s, &mut reference, &c, 1.5, [W, H]);
    assert_eq!(s.updated, 2);
    s.antialias = false;
    compare(&mut s, &mut reference, &c, 1.25, [384, 200]);
    c.zoom(103, [128., 64.], 64.);
    c.contact(2, 104, [40., 30.], Some(0.9), false);
    compare(&mut s, &mut reference, &c, 1.25, [384, 200]);
    c.cancel();
    compare(&mut s, &mut reference, &c, 1.25, [384, 200]);
}

#[test]
fn translucent_cut_caps_are_independent_and_reversible() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    stroke(&mut c, GLASS, &[[30.5, 60.5], [180.5, 60.5]]);
    let before = snapshot(&mut s, &c);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    c.contact(2, 101, [100.5, 67.5], None, false);
    c.end(2);
    let cut = snapshot(&mut s, &c);
    assert_eq!(c.strokes().len(), 2);
    assert_eq!(pixel(&before, 100, 60), [178, 178, 255, 255]);
    assert_eq!(pixel(&cut, 100, 60), [124, 124, 255, 255]);
    let id = c.strokes()[1].id();
    assert!(c.recolor(&[id], RED.rgb));
    let red = snapshot(&mut s, &c);
    assert_eq!(s.updated, 0);
    assert_eq!(pixel(&red, 100, 60), [201, 124, 178, 255]);
    assert!(c.undo() && c.undo());
    assert_eq!(before, snapshot(&mut s, &c));
    assert!(c.redo() && c.redo());
    assert_eq!(red, snapshot(&mut s, &c));
}

#[test]
fn rotating_placed_ink_invalidates_cached_geometry_and_replays_at_new_position() {
    use stonenote_core::{Element, ElementEdit, Transform};
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    let id = stroke(&mut c, RED, &[[10., 20.], [110., 20.]]);
    let before = snapshot(&mut s, &c);
    assert_eq!(pixel(&before, 50, 20), [255, 0, 0, 255]);
    let delta = Transform::new([0., 1.], [240., 10.]).unwrap();
    assert!(c.edit_elements(
        0,
        &[Element::Ink(id)],
        ElementEdit::Transform {
            delta,
            scale_width: false
        }
    ));
    let rotated = snapshot(&mut s, &c);
    assert_eq!(pixel(&rotated, 50, 20), [255; 4]);
    assert_eq!(pixel(&rotated, 220, 60), [255, 0, 0, 255]);
    let opened = Canvas::decode(&c.snapshot().unwrap().encode().unwrap()).unwrap();
    assert_eq!(snapshot(&mut s, &opened), rotated);
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), before);
}

#[test]
fn long_selection_overlay_resizes_clips_to_start_page_and_disappears() {
    use stonenote_core::PageSize;
    let mut scene = scene(TextureFormat::Rgba8Unorm);
    let size = PageSize::new([180., 100.]).unwrap();
    let c = Canvas::paged(&[size, size]).unwrap();
    let before = snapshot(&mut scene, &c);
    let lines = (0..250)
        .map(|y| [[42., y as f64], [42., (y + 1) as f64]])
        .collect();
    scene.set_selection_lines(Some((0, lines)));
    let during = snapshot(&mut scene, &c);
    assert_eq!(pixel(&during, 42, 50), [0, 107, 97, 255]);
    for y in [110, 160] {
        assert_eq!(pixel(&during, 42, y), pixel(&before, 42, y));
    }
    scene.set_selection_lines(None);
    assert_eq!(snapshot(&mut scene, &c), before);
    assert!(!c.can_undo());
}

#[test]
#[ignore = "DX12 selection preview timing, with queue completion"]
fn time_dense_selection_preview() {
    use std::time::Instant;
    use stonenote_core::{Element, ElementPreview, Transform};
    let mut scene = scene(TextureFormat::Rgba8Unorm);
    let (width, height) = (1280, 800);
    let tex = scene.device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    let mut c = Canvas::default();
    let mut ids = std::collections::HashSet::new();
    for count in [1000, 10000] {
        for i in ids.len()..count {
            let x = 120. + (i % 100) as f64 * 10.;
            let y = 100. + (i / 100) as f64 * 6.;
            let id = stroke(
                &mut c,
                StrokeStyle {
                    brush: Brush::Fixed { width: 2. },
                    ..RED
                },
                &[[x, y], [x + 5., y + 3.]],
            );
            ids.insert(Element::Ink(id));
        }
        let mut preview = ElementPreview {
            members: std::sync::Arc::new(ids.clone()),
            delta: Transform::default(),
            scale_width: true,
        };
        let mut times = vec![];
        scene.set_element_preview(None);
        for i in 0..54 {
            preview.delta =
                Transform::around([620., 400.], 1., i as f64 * 0.002, [i as f64, 0.]).unwrap();
            let start = Instant::now();
            if i > 0 {
                scene.set_element_preview(Some(preview.clone()));
            }
            scene.render(
                &c,
                Target {
                    view: &view,
                    cursor_dip: None,
                    width,
                    height,
                    dpi: 1.,
                },
            );
            scene.device.poll(PollType::wait_indefinitely()).unwrap();
            if i >= 4 {
                times.push(start.elapsed().as_secs_f64() * 1000.);
                assert_eq!(scene.updated, 0);
            }
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{count} visible strokes, 50 frames ms p50={:.3} p95={:.3} p99={:.3} over8.33={}",
            times[24],
            times[47],
            times[49],
            times.iter().filter(|&&x| x > 8.33).count()
        );
    }
}
