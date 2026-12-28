use super::*;
use stonenote_core::{BlendMode, PageSize, StrokeStyle};
use stonenote_ink::Brush;

fn scene() -> Scene {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    Scene::new(d, q, TextureFormat::Bgra8Unorm)
}

fn blue(pixels: &[u8], x: usize, y: usize) -> u8 {
    pixels[(y * W as usize + x) * 4]
}

fn paper() -> Canvas {
    Canvas::paged(&[
        PageSize::new([200., 100.]).unwrap(),
        PageSize::new([100., 100.]).unwrap(),
    ])
    .unwrap()
}

#[test]
fn resize_reveals_original_ink_and_page_moves_reuse_the_mesh() {
    let mut scene = scene();
    let mut c = paper();
    c.contact(1, 1, [50., 50.], Some(1.), false);
    c.contact(1, 2, [240., 50.], Some(1.), false);
    c.end(1);
    let initial = snapshot(&mut scene, &c);
    let desk = blue(&initial, 250, 50);
    assert_eq!(blue(&initial, 220, 50), desk);
    let id = c.strokes()[0].id();
    assert!(c.resize_page(0, PageSize::new([100., 100.]).unwrap()));
    let small = snapshot(&mut scene, &c);
    assert_eq!(blue(&small, 130, 50), desk);
    assert_eq!(scene.updated, 0);
    assert!(c.resize_page(0, PageSize::new([260., 100.]).unwrap()));
    let large = snapshot(&mut scene, &c);
    assert!(blue(&large, 220, 50) < 64);
    assert_eq!(scene.updated, 0);
    assert!(c.move_page(0, 1));
    let moved = snapshot(&mut scene, &c);
    assert!(blue(&moved, 100, 174) < 64);
    assert_eq!(scene.updated, 0);
    assert_eq!(c.strokes_on(1)[0].id(), id);
    assert!(c.undo() && c.undo() && c.undo());
    assert_eq!(initial, snapshot(&mut scene, &c));
    assert_eq!(scene.updated, 0);
}

#[test]
fn paper_clips_live_and_completed_ink_at_fractional_dpi() {
    let mut scene = scene();
    let mut c = paper();
    let dpi = 1.25;
    let blank = snapshot_at(&mut scene, &c, None, dpi);
    let desk = blue(&blank, 300, 0);
    assert!(desk < 255);
    assert_eq!(blue(&blank, 249, 124), 255);
    assert_eq!(blue(&blank, 250, 124), desk);
    assert_eq!(blue(&blank, 125, 125), desk);
    assert_eq!(blue(&blank, 125, 155), 255);
    assert_eq!(blue(&blank, 50, 155), desk);
    c.set_pen_style(StrokeStyle {
        brush: Brush::Fixed { width: 16. },
        rgb: [255, 255, 0],
        opacity: 165,
        blend: BlendMode::Multiply,
    });
    c.contact(1, 1, [100., 80.], None, false);
    snapshot_at(&mut scene, &c, None, dpi);
    c.contact(1, 2, [100., 180.], None, false);
    let live = snapshot_at(&mut scene, &c, None, dpi);
    assert_eq!(scene.updated, 1);
    assert!(blue(&live, 125, 124) < 128);
    let tail = 125 * W as usize * 4;
    assert_eq!(&live[tail..], &blank[tail..]);
    c.end(1);
    assert_eq!(live, snapshot_at(&mut scene, &c, None, dpi));
    scene.clear();
    assert_eq!(live, snapshot_at(&mut scene, &c, None, dpi));
    assert!(c.undo());
    assert_eq!(blank, snapshot_at(&mut scene, &c, None, dpi));
    // Blank canvases with equal revision and camera still need distinct paper.
    let white = snapshot_at(&mut scene, &Canvas::default(), None, dpi);
    assert_eq!(blue(&white, 300, 0), 255);
    assert_eq!(blank, snapshot_at(&mut scene, &paper(), None, dpi));
}

#[test]
fn earlier_page_live_mask_and_another_page_can_finish_in_the_same_frame() {
    let mut scene = scene();
    let mut c = paper();
    c.contact(1, 1, [90., 150.], Some(1.), false);
    c.end(1);
    c.contact(1, 2, [20., 20.], Some(1.), false);
    let frame = snapshot(&mut scene, &c);
    assert!(blue(&frame, 90, 150) < 64 && blue(&frame, 20, 20) < 64);
    assert_eq!(scene.plan.draws.last().unwrap().page, 0);
    for i in 1..=3 {
        c.contact(1, 2 + i, [20. + i as f64, 20.], Some(1.), false);
    }
    snapshot(&mut scene, &c);
    assert_eq!((scene.updated, scene.plan.draws.len()), (3, 1));
    assert_eq!(scene.plan.draws[0].first_segment, 1);
    c.end(1);
    c.contact(1, 6, [110., 150.], Some(1.), false);
    snapshot(&mut scene, &c);
    c.contact(1, 7, [150., 150.], Some(1.), false);
    c.end(1);
    // Finish the second sheet's retained mask while a new stroke on the
    // first sheet already needs the same atlas.
    c.contact(1, 8, [70., 20.], Some(1.), false);
    c.end(1);
    let cached = snapshot(&mut scene, &c);
    scene.clear();
    assert_eq!(cached, snapshot(&mut scene, &c));
    assert!(blue(&cached, 130, 150) < 64);
    assert_eq!(scene.visible, 4);
}

#[test]
fn offscreen_sheets_do_not_accumulate_gpu_meshes() {
    let mut scene = scene();
    let mut c = Canvas::paged(&[PageSize::new([500., 400.]).unwrap(); 500]).unwrap();
    for page in 0..500 {
        c.contact(1, page, [50., 424. * page as f64 + 20.], Some(1.), false);
        c.end(1);
    }
    for page in [0, 200, 499, 0] {
        c.view.origin[1] = page as f64 * 424.;
        let pixels = snapshot(&mut scene, &c);
        assert!(blue(&pixels, 50, 20) < 64);
        assert_eq!(scene.plan.sheets.len(), 1);
        assert_eq!(scene.plan.sheets[0].page, page);
        assert_eq!(
            (scene.visible, scene.updated, scene.meshes.len()),
            (1, 1, 1)
        );
        assert_eq!(pixels, snapshot(&mut scene, &c));
        assert_eq!(scene.updated, 0);
    }
}

#[test]
fn native_file_preserves_layering_clips_and_incremental_writing() {
    use stonenote_ink::Pressure;
    let mut scene = scene();
    let mut c = paper();
    c.set_algorithms(Pressure::Gamma(1.85), Geometry::Projected);
    for x in [10., 80., 250.] {
        c.contact(1, 1, [x, 40.], Some(x / 100.), false);
    }
    c.end(1);
    c.set_pen_style(StrokeStyle {
        brush: Brush::Fixed { width: 15. },
        rgb: [255, 220, 12],
        opacity: 166,
        blend: BlendMode::Multiply,
    });
    for x in [63., 70.] {
        c.contact(1, 2, [x, 15.], None, false);
        c.contact(1, 3, [x, 150.], None, false);
        c.end(1);
    }
    c.contact(1, 4, [86., 160.], None, false);
    c.end(1);
    let pixels = snapshot(&mut scene, &c);
    let bytes = c.snapshot().unwrap().encode().unwrap();
    assert_eq!(pixels, snapshot(&mut scene, &c));
    assert_eq!(scene.updated, 0);
    let mut opened = Canvas::decode(&bytes).unwrap();
    assert_eq!(pixels, snapshot(&mut scene, &opened));
    opened.contact(1, 5, [32., 42.], None, false);
    snapshot(&mut scene, &opened);
    assert_eq!(scene.updated, 1);
    opened.contact(1, 6, [34., 44.], None, false);
    snapshot(&mut scene, &opened);
    assert_eq!(scene.updated, 1);
    opened.end(1);
    assert!(opened.undo());
    assert_eq!(pixels, snapshot(&mut scene, &opened));
}
