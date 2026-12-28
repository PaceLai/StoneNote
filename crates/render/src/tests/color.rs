use super::*;
use stonenote_core::{BlendMode, Point, StrokeStyle, Tool};
use stonenote_ink::{Brush, Pressure};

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
    reference.clear();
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
