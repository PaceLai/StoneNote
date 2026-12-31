use super::*;
use stonenote_core::{
    PageSize,
    media::{Kind, PdfSheet, Placement, Resource, Source},
};
use stonenote_media::{Limits, Raster, decode};

#[path = "../../../media/tests/support/mod.rs"]
mod support;

fn sources() -> [Source; 3] {
    let pdf = Resource::new(Kind::Pdf { pages: 2 }, support::pdf()).unwrap();
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[255, 0, 0, 128, 0, 255, 0, 0])
            .unwrap();
    }
    let png = Resource::new(Kind::Image, bytes).unwrap();
    [
        pdf.source(0).unwrap(),
        pdf.source(1).unwrap(),
        png.source(0).unwrap(),
    ]
}
fn raster(s: &Source) -> Raster {
    decode(s, 1., Limits::default()).unwrap()
}

fn close(actual: [u8; 4], expected: [u8; 4]) {
    assert!(
        actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
        "{actual:?} vs {expected:?}"
    );
}

#[test]
fn selection_and_drag_are_transient_and_preserve_ink_order() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let [_, pdf, _] = sources();
    assert!(s.replace_media(&[&raster(&pdf)]));
    let mut c = Canvas::default();
    let id = c.insert_object(0, pdf, Placement::default()).unwrap();
    stroke(&mut c, RED, &[[10., 40.], [400., 40.]]);
    stroke(&mut c, GLASS, &[[10., 270.], [400., 270.]]);
    let before = snapshot(&mut s, &c);
    assert_eq!(s.displayed_objects()[&id], [160., 80.]);
    let revision = c.edit_revision();
    let moved = Placement {
        origin: [200., 10.],
        ..Default::default()
    };
    let frame = [[200., 10.], [360., 10.], [360., 90.], [200., 90.]];
    s.set_interaction(Some((id, moved)), Some((0, frame)));
    let pixels = snapshot(&mut s, &c);
    assert_eq!(s.plan.repairs, 2); // only the same crossing stroke, twice
    assert_eq!(s.plan.draws.len(), 2);
    close(pixel(&pixels, 30, 20), [255; 4]);
    close(pixel(&pixels, 240, 20), [0, 255, 255, 255]);
    close(pixel(&pixels, 240, 40), pixel(&before, 240, 40));
    close(pixel(&pixels, 200, 40), [0, 107, 97, 255]);
    close(pixel(&pixels, 200, 10), [255; 4]);
    assert_eq!(c.edit_revision(), revision);
    s.set_interaction(
        Some((
            id,
            Placement {
                origin: [1000., 0.],
                ..moved
            },
        )),
        None,
    );
    let away = snapshot(&mut s, &c);
    assert!(s.displayed_objects().is_empty());
    close(pixel(&away, 240, 20), [255; 4]);
    s.set_interaction(None, None);
    assert_eq!(snapshot(&mut s, &c), before);
    assert_eq!(
        c.media(0).unwrap().objects()[0].placement(),
        Placement::default()
    );
}

#[test]
fn infinite_canvas_composes_overlapping_objects_history_and_live_ink() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let [_, pdf, png] = sources();
    let (cyan, red) = (raster(&pdf), raster(&png));
    let mut c = Canvas::default();
    let origin = [1e10, -1e10];
    c.transform_view(0, origin, [0.; 2], 1.);
    stroke(&mut c, GLASS, &[[5., 40.], [120., 40.]]);
    c.insert_object(
        0,
        pdf,
        Placement {
            origin,
            ..Default::default()
        },
    )
    .unwrap();
    let top = c
        .insert_object(
            0,
            png,
            Placement {
                origin,
                x_axis: [80., 0.],
                y_axis: [0., 80.],
                crop: None,
            },
        )
        .unwrap();

    // A late arrival must invalidate the cached white background, including
    // when rebuilding the first history batch on an infinite canvas.
    let white = snapshot(&mut s, &c);
    assert_eq!(pixel(&white, 20, 20), [255; 4]);
    for scene in [&mut s, &mut reference] {
        assert!(scene.replace_media(&[&cyan, &red]));
    }
    let base = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.updated, 0);
    close(pixel(&base, 20, 20), [128, 127, 127, 255]);
    close(pixel(&base, 20, 40), [89, 89, 166, 255]);
    close(pixel(&base, 140, 20), [0, 255, 255, 255]);
    close(pixel(&base, 80, 20), [63, 192, 192, 255]);
    assert!(c.reorder_object(0, top, 0));
    assert_eq!(pixel(&snapshot(&mut s, &c), 20, 20), [0, 255, 255, 255]);
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), base);

    c.set_pen_style(MARKER);
    c.contact(2, 101, [20., 10.], None, false);
    snapshot(&mut s, &c);
    for y in [65., 10., 65.] {
        c.contact(2, 102, [20., y], None, false);
    }
    let live = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.plan.draws[0].first_segment, 1);
    assert_eq!(s.updated, 3);
    close(pixel(&live, 20, 20), [128, 117, 44, 255]);
    close(pixel(&live, 20, 40), [89, 82, 58, 255]);
    c.end(2);
    assert_eq!(snapshot(&mut s, &c), live);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 6 });
    c.contact(3, 103, [20., 20.], None, false);
    c.end(3);
    assert_eq!(snapshot(&mut s, &c), base);
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), live);
    assert!(!s.replace_media(&[&cyan, &cyan]));
    assert_eq!(snapshot(&mut s, &c), live);
    assert!(s.replace_media(&[]));
    assert_eq!(pixel(&snapshot(&mut s, &c), 140, 20), [255; 4]);
}

#[test]
fn paper_partial_repairs_restore_pattern_and_tint_under_transparent_images() {
    use stonenote_core::paper::{Palette, PaperPreset, PaperScope};
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let [_, _, png] = sources();
    assert!(s.replace_media(&[&raster(&png)]));
    for (paged, preset) in [
        (false, PaperPreset::Blank),
        (false, PaperPreset::Grid),
        (true, PaperPreset::Grid),
    ] {
        let mut c = if paged {
            Canvas::paged(&[PageSize::new([200., 110.]).unwrap(); 2]).unwrap()
        } else {
            Canvas::default()
        };
        let page = usize::from(paged);
        let mut style = preset.style();
        style.colors = Palette::Midnight.colors();
        assert!(c.set_paper_style(PaperScope::Page(page), style));
        let y = if paged { 134. } else { 0. };
        stroke(&mut c, GLASS, &[[5., y + 30.], [150., y + 30.]]);
        let bare = snapshot_at(&mut s, &c, None, 1.25);
        let placement = Placement {
            x_axis: [60., 0.],
            y_axis: [0., 80.],
            ..Default::default()
        };
        let id = c.insert_object(page, png.clone(), placement).unwrap();
        let over = snapshot_at(&mut s, &c, None, 1.25);
        assert_ne!(over, bare);
        let uploads = s.paper.uploads;
        let draws = s.paper.draws;
        s.set_interaction(
            Some((
                id,
                Placement {
                    origin: [600., 0.],
                    ..placement
                },
            )),
            None,
        );
        let away = snapshot_at(&mut s, &c, None, 1.25);
        assert_eq!(s.paper.uploads, uploads);
        assert_eq!(s.paper.draws, draws + 1);
        assert_eq!(s.plan.repairs, 1);
        assert!(away == bare, "paper not restored after moving image");
        s.set_interaction(None, None);
        assert!(snapshot_at(&mut s, &c, None, 1.25) == over);
        assert!(c.remove_object(page, id));
        assert!(snapshot_at(&mut s, &c, None, 1.25) == bare);
    }
}

#[test]
fn paged_background_rotated_crop_paper_edges_and_reopen() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let [first, second, png] = sources();
    let mut c = Canvas::paged(&[PageSize::new([100., 60.]).unwrap()]).unwrap();
    let sheet = |page, size| PdfSheet {
        page,
        size: PageSize::new(size).unwrap(),
        placement: Placement::default(),
    };
    assert!(c.insert_pdf(
        0,
        first.resource(),
        &[sheet(0, [60., 100.]), sheet(1, [160., 80.])]
    ));
    let placement = Placement {
        origin: [80., 20.],
        x_axis: [0., 60.],
        y_axis: [-50., 0.],
        crop: Some([[0.25, 0.], [1., 1.]]),
    };
    c.insert_object(0, png.clone(), placement).unwrap();
    // The first sheet fixes the layout centre. Bring the widest sheet into view.
    c.transform_view(0, [-50., 0.], [0.; 2], 1.);
    let bytes = c.snapshot().unwrap().encode().unwrap();
    let mut c = Canvas::decode(&bytes).unwrap();
    let state = (c.content_state(), c.edit_revision());
    let blank = snapshot(&mut s, &c);
    let desk = pixel(&blank, 0, 0);
    assert_ne!(desk, [255; 4]);
    let image = raster(&png);
    let background = raster(&first);
    let other = raster(&second);
    assert!(s.replace_media(&[&image, &background, &other]));
    let drawn = snapshot(&mut s, &c);
    assert_eq!(pixel(&drawn, 55, 5), [255, 0, 0, 255]);
    assert_eq!(pixel(&drawn, 70, 34), [0, 0, 0, 255]);
    assert_eq!(pixel(&drawn, 55, 90), [0, 0, 255, 255]);
    assert_eq!(pixel(&drawn, 95, 34), [0, 255, 0, 255]);
    close(pixel(&drawn, 95, 35), [128, 127, 0, 255]);
    close(pixel(&drawn, 95, 79), [128, 127, 0, 255]);
    assert_eq!(pixel(&drawn, 95, 80), [255, 255, 0, 255]);
    assert_eq!(pixel(&drawn, 110, 50), desk);
    assert_eq!(pixel(&drawn, 55, 100), desk);
    assert_eq!(pixel(&drawn, 10, 124), [0, 255, 255, 255]);
    assert_eq!(pixel(&drawn, 35, 229), [255; 4]);
    assert!(!c.is_modified() && !c.can_undo());
    assert_eq!(state, (c.content_state(), c.edit_revision()));
    assert_eq!(bytes, c.snapshot().unwrap().encode().unwrap());
    let scaled = snapshot_at(&mut s, &c, None, 1.25);
    close(pixel(&scaled, 136, 60), [128, 127, 0, 255]);
    assert_eq!(pixel(&scaled, 137, 60), desk);
    assert!(c.clear_at([80., 50.]));
    assert_eq!(pixel(&snapshot(&mut s, &c), 95, 50), [0, 255, 0, 255]);
    assert!(c.undo());
    assert_eq!(drawn, snapshot(&mut s, &c));
}

use std::{sync::mpsc, time::Duration};

fn enable(s: &mut Scene) -> mpsc::Receiver<()> {
    let (tx, rx) = mpsc::channel();
    s.enable_media(move || {
        let _ = tx.send(());
    })
    .unwrap();
    rx
}

fn wait(rx: &mpsc::Receiver<()>) {
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
}

fn finish(s: &mut Scene, c: &Canvas, rx: &mpsc::Receiver<()>) {
    for _ in 0..300 {
        let status = s.media_status();
        assert!(
            status.uploaded <= 1 << 20
                && status.cached_bytes <= 32 << 20
                && status.gpu_bytes <= 64 << 20
        );
        assert_eq!(status.failed, 0);
        if !status.needs_frame {
            if !status.waiting {
                return;
            }
            wait(rx);
        }
        snapshot(s, c);
    }
    panic!("media did not settle");
}

#[test]
fn late_tile_repairs_only_intersecting_history_and_preserves_live_prefix() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let rx = enable(&mut s);
    let [_, pdf, _] = sources();
    let mut c = Canvas::default();
    use stonenote_core::paper::{PaperPreset, PaperScope};
    assert!(c.set_paper_style(PaperScope::Page(0), PaperPreset::Grid.style()));
    c.insert_object(0, pdf.clone(), Placement::default())
        .unwrap();
    stroke(&mut c, GLASS, &[[5., 40.], [320., 40.]]);
    stroke(&mut c, MARKER, &[[30., 10.], [30., 140.], [30., 10.]]);
    stroke(&mut c, RED, &[[320., 200.], [410., 200.]]);
    c.set_pen_style(MARKER);
    c.contact(2, 101, [60., 10.], None, false);
    snapshot(&mut s, &c);
    wait(&rx);
    snapshot(&mut s, &c);
    wait(&rx);
    for y in [70., 10., 150.] {
        c.contact(2, 102, [60., y], None, false);
    }
    let before = (c.edit_revision(), c.content_state());
    assert!(reference.replace_media(&[&raster(&pdf)]));
    let pixels = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(before, (c.edit_revision(), c.content_state()));
    assert_eq!(s.plan.repairs, 2);
    assert_eq!(s.visible, 4);
    assert_eq!(s.plan.draws.last().unwrap().first_segment, 1);
    assert_eq!(s.updated, 3);
    assert!(!s.media_status().waiting);
    c.end(2);
    assert_eq!(snapshot(&mut s, &c), pixels);
    assert_eq!(s.plan.repairs, 0);
    assert_eq!(s.media_status().uploaded, 0);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 6 });
    c.contact(3, 103, [30., 10.], None, false);
    c.end(3);
    compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), pixels);
}

#[test]
fn reject_late_tiles_after_undo_reopen_switch_resize_and_zoom() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let rx = enable(&mut s);
    let [pdf, _, _] = sources();
    let mut c = Canvas::default();
    c.insert_object(0, pdf.clone(), Placement::default())
        .unwrap();
    let bytes = c.snapshot().unwrap().encode().unwrap();
    snapshot(&mut s, &c);
    wait(&rx);
    snapshot(&mut s, &c);
    wait(&rx);
    assert!(c.undo());
    let blank = snapshot(&mut s, &c);
    assert_eq!(s.media_status().cached_bytes, 0);
    assert!(!s.media_status().waiting);
    assert!(c.redo());
    snapshot(&mut s, &c);
    wait(&rx);
    snapshot(&mut s, &c);
    wait(&rx);
    c = Canvas::decode(&bytes).unwrap();
    // Same content and same digest, but the layout belongs to a new document.
    // Validated dimensions can be reused, but not the cancelled pixels.
    let pending = snapshot(&mut s, &c);
    close(pixel(&pending, 10, 10), [237, 242, 245, 255]);
    assert_eq!(pixel(&pending, 200, 200), [255; 4]);
    assert_eq!(s.media_status().gpu_bytes, 0);
    assert_eq!(s.media_status().cached_bytes, 0);
    wait(&rx);
    snapshot_size(&mut s, &c, None, 1., 256, H);
    assert_eq!(s.media_status().cached_bytes, 0);
    wait(&rx);
    assert_eq!(snapshot(&mut s, &Canvas::default()), blank);
    assert_eq!(s.media_status().gpu_bytes, 0);
    snapshot(&mut s, &c);
    finish(&mut s, &c, &rx);
    let original = snapshot(&mut s, &c);
    assert_ne!(original, blank);
    c.zoom(1, [0.; 2], 2.);
    assert_eq!(pixel(&snapshot(&mut s, &c), 10, 10), [255, 0, 0, 255]);
    wait(&rx);
    c.zoom(2, [0.; 2], 32.);
    snapshot(&mut s, &c);
    assert_eq!(s.media_status().uploaded, 0);
    for z in [16., 4., 32., 8.] {
        c.zoom(3, [0.; 2], z);
        snapshot(&mut s, &c);
    }
    finish(&mut s, &c, &rx);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    reference.replace_media(&[&decode(&pdf, 8., Limits::default()).unwrap()]);
    compare(&mut s, &mut reference, &c, 1., [W, H]);
    c.zoom(4, [0.; 2], 1.);
    assert_eq!(snapshot(&mut s, &c), original);
    assert_eq!(s.media_status().uploaded, 0);
    assert!(!c.is_modified() && !c.can_undo());
}

fn transparent_grid() -> Source {
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1024, 640);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<_> = (0..640)
            .flat_map(|y| {
                (0..1024)
                    .flat_map(move |x| [x as u8, y as u8, 90, if x % 2 == 0 { 64 } else { 160 }])
            })
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
    Resource::new(Kind::Image, bytes)
        .unwrap()
        .source(0)
        .unwrap()
}

#[test]
fn shared_translucent_tiles_across_page_clips_match_full_and_cpu_reupload_is_bounded() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let rx = enable(&mut s);
    let [_, pdf, _] = sources();
    let img = transparent_grid();
    let mut c = Canvas::paged(&[PageSize::new([500., 300.]).unwrap()]).unwrap();
    assert!(c.insert_pdf(
        0,
        pdf.resource(),
        &[PdfSheet {
            page: 1,
            size: PageSize::new([500., 300.]).unwrap(),
            placement: Placement::default()
        }]
    ));
    for origin in [[0., 0.], [10., 20.]] {
        c.insert_object(
            0,
            img.clone(),
            Placement {
                origin,
                x_axis: [0.5, 0.],
                y_axis: [0., 0.5],
                crop: Some([[1., 1.], [1023., 639.]]),
            },
        )
        .unwrap();
    }
    stroke(&mut c, GLASS, &[[4., 60.], [460., 60.]]);
    stroke(&mut c, MARKER, &[[254., 15.], [254., 290.]]);
    reference.replace_media(&[&raster(&img), &raster(&pdf)]);
    snapshot(&mut s, &c);
    finish(&mut s, &c, &rx);
    let frame = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.media_status().gpu_bytes, s.media_status().cached_bytes);
    let cached = s.media_status().cached_bytes;
    let preview_bytes = 508 * 318 * 4;
    assert!(cached - preview_bytes < 3 << 20);
    s.clear();
    snapshot(&mut s, &c);
    assert!(!s.media_status().waiting);
    let mut deferred = false;
    for _ in 0..12 {
        let status = s.media_status();
        assert!(status.uploaded <= 1 << 20);
        if status.needs_frame {
            deferred = true;
        } else if status.waiting {
            wait(&rx);
        } else {
            break;
        }
        snapshot(&mut s, &c);
    }
    assert!(deferred);
    assert_eq!(frame, snapshot(&mut s, &c));
    assert_eq!(cached, s.media_status().gpu_bytes);
}

#[test]
fn pan_across_wide_pdf_evicts_old_tiles_without_losing_the_visible_page() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let rx = enable(&mut s);
    let [_, pdf, _] = sources();
    let mut c = Canvas::default();
    c.insert_object(0, pdf, Placement::default()).unwrap();
    c.zoom(0, [0.; 2], 64.);
    let mut last = [0.; 2];
    let mut peak = 0;
    // 10,240 x 5,120 is larger than the whole-page limit and both LRUs.
    for index in (0..40).chain([0]) {
        let pos = [(index % 10) as f64 * 1016., (index / 10) as f64 * 508.];
        c.transform_view(1, [pos[0] - last[0], pos[1] - last[1]], [0.; 2], 64.);
        last = pos;
        snapshot(&mut s, &c);
        if index == 0 && peak > 0 {
            assert!(s.media_status().waiting);
        }
        finish(&mut s, &c, &rx);
        let frame = snapshot(&mut s, &c);
        for x in [0, 507, 508, 511] {
            assert_eq!(pixel(&frame, x, 150), [0, 255, 255, 255]);
        }
        peak = peak.max(s.media_status().gpu_bytes);
        assert!(!s.media_status().limited);
    }
    assert!(peak > 63 << 20);
}

#[test]
fn broken_source_is_not_retried_on_each_ink_frame() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let rx = enable(&mut s);
    let mut c = Canvas::default();
    let broken = Resource::new(Kind::Image, vec![1, 2, 3])
        .unwrap()
        .source(0)
        .unwrap();
    c.insert_object(0, broken, Placement::default()).unwrap();
    snapshot(&mut s, &c);
    wait(&rx);
    for x in 0..4 {
        c.contact(3, 103, [x as f64, 20.], None, false);
        snapshot(&mut s, &c);
        assert_eq!(s.media_status().failed, 1);
        assert!(!s.media_status().waiting && !s.media_status().needs_frame);
    }
}

#[test]
fn pen_up_in_the_upload_frame_composes_once_across_two_placements() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let rx = enable(&mut s);
    let [_, _, image] = sources();
    let mut c = Canvas::default();
    for x in [35., 285.] {
        c.insert_object(
            0,
            image.clone(),
            Placement {
                origin: [x, 40.],
                x_axis: [0., 90.],
                y_axis: [80., 0.],
                crop: Some([[0.2, 0.1], [1.75, 0.95]]),
            },
        )
        .unwrap();
    }
    stroke(&mut c, MARKER, &[[5., 90.], [490., 90.]]);
    stroke(&mut c, BLUE, &[[170., 95.], [220., 95.]]);
    c.set_pen_style(GLASS);
    c.contact(2, 101, [90., 15.], None, false);
    snapshot(&mut s, &c);
    wait(&rx);
    snapshot(&mut s, &c);
    wait(&rx);
    c.contact(2, 102, [90., 190.], None, false);
    c.end(2);
    reference.replace_media(&[&raster(&image)]);
    let frame = compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.media_status().uploaded, 8);
    assert_eq!(s.plan.repairs, 2);
    assert_eq!(s.plan.draws[0].id, s.plan.draws[1].id);
    assert_eq!(s.plan.draws[2].first_segment, 1);
    assert_eq!(s.visible, 3);
    assert_eq!(s.updated, 1);
    assert_eq!(snapshot(&mut s, &c), frame);
}

#[test]
#[ignore = "creates a trusted V4 fixture for host wake and PixelCopy tests"]
fn export_media_note() {
    let dir = std::path::PathBuf::from(std::env::var_os("STONENOTE_INTEROP_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Canvas::default();
    let [_, pdf, png] = sources();
    std::fs::write(dir.join("sample.pdf"), pdf.resource().bytes()).unwrap();
    std::fs::write(dir.join("sample.png"), png.resource().bytes()).unwrap();
    c.insert_object(
        0,
        pdf,
        Placement {
            x_axis: [8., 0.],
            y_axis: [0., 8.],
            ..Default::default()
        },
    )
    .unwrap();
    c.insert_object(
        0,
        png,
        Placement {
            origin: [30., 30.],
            x_axis: [80., 0.],
            y_axis: [0., 80.],
            crop: Some([[0., 0.], [1., 1.]]),
        },
    )
    .unwrap();
    stroke(&mut c, RED, &[[30., 150.], [290., 150.]]);
    c.snapshot()
        .unwrap()
        .save(&dir.join("media.stonenote"))
        .unwrap();
    let mut overlap = overlapping_images(0.05);
    overlap
        .insert_object(
            0,
            png_source(corrupt_png()),
            Placement {
                origin: [180., 0.],
                crop: Some([[0., 0.], [96., 96.]]),
                ..Default::default()
            },
        )
        .unwrap();
    overlap
        .snapshot()
        .unwrap()
        .save(&dir.join("overlap.stonenote"))
        .unwrap();
}

// Warm DX12 device, cold media caches. Wait for GPU completion, without
// texture readback or a compositor. The 120 Hz input cadence is synthetic.
#[test]
#[ignore = "local trusted PDF samples and DX12 timing"]
fn media_while_writing() {
    use std::time::{Duration, Instant};
    let mut s = scene(TextureFormat::Bgra8Unorm);
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/media-bench/tmp/pdfs");
    let (width, height) = (1920, 1080);
    let tex = s.device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: s.composite.format,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    let frame = |s: &mut Scene, c: &Canvas| {
        s.render(
            c,
            Target {
                view: &view,
                cursor_dip: None,
                width,
                height,
                dpi: 1.,
            },
        );
        s.device.poll(PollType::wait_indefinitely()).unwrap();
    };
    for (name, pages, index) in [("ctex", 202, 5), ("scan", 1, 0)] {
        let pdf = Resource::new(
            Kind::Pdf { pages },
            std::fs::read(dir.join(format!("{name}.pdf"))).unwrap(),
        )
        .unwrap();
        let mut c = Canvas::default();
        for i in 0..1000 {
            let x = 10. + (i % 40) as f64 * 47.;
            let y = 10. + (i / 40) as f64 * 42.;
            stroke(
                &mut c,
                if i % 2 == 0 { GLASS } else { MARKER },
                &[[x, y], [x + 32., y + 12.]],
            );
        }
        let _rx = enable(&mut s);
        frame(&mut s, &c);
        c.insert_object(
            0,
            pdf.source(index).unwrap(),
            Placement {
                x_axis: [2., 0.],
                y_axis: [0., 2.],
                ..Default::default()
            },
        )
        .unwrap();
        c.set_pen_style(GLASS);
        let start = Instant::now();
        frame(&mut s, &c);
        let mut first = None;
        let mut detail = None;
        let mut hd = None;
        let mut uploads = vec![];
        let mut times = vec![];
        let mut next = start;
        for n in 0..240 {
            next += Duration::from_secs_f64(1. / 120.);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            let begin = Instant::now();
            for j in 0..3 {
                let t = n * 3 + j;
                c.contact(
                    2,
                    1000 + t,
                    [60. + 2. * t as f64, 480. + 100. * (t as f64 * 0.12).sin()],
                    None,
                    false,
                );
            }
            frame(&mut s, &c);
            times.push(begin.elapsed().as_secs_f64() * 1000.);
            assert_eq!(s.updated, 3);
            let m = s.media_status();
            assert!(!m.limited && m.failed == 0 && m.uploaded <= 1 << 20);
            if m.uploaded > 0 {
                // The only small upload before detail is the page overview.
                // The top-left full-density tile has two unpadded edges.
                if m.uploaded == 510 * 510 * 4 {
                    detail.get_or_insert(start.elapsed());
                }
                first.get_or_insert(start.elapsed());
                uploads.push(m.uploaded);
            }
            if !m.waiting && !m.needs_frame {
                hd.get_or_insert(start.elapsed());
            }
        }
        // Verify this fixed probe area contains ink in the source itself.
        // Decode after timing, so the probe does not warm the measured path.
        let reference = decode(&pdf.source(index).unwrap(), 2., Limits::default()).unwrap();
        let dark = reference
            .pixels()
            .chunks_exact(reference.size()[0] as usize * 4)
            .take(508)
            .flat_map(|row| row.as_chunks::<4>().0.iter().take(508))
            .filter(|p| p[0] < 180)
            .count();
        assert!(dark > 1000, "{name} probe is blank: {dark}");
        times.sort_by(f64::total_cmp);
        let over = times.iter().filter(|&&ms| ms > 1000. / 120.).count();
        eprintln!(
            "{name}: preview={:?} detail={:?} dark={dark} hd={:?} uploads={uploads:?} P50={:.3} P95={:.3} max={:.3} ms over={over}/240",
            first.unwrap(),
            detail.unwrap(),
            hd.unwrap(),
            times[119],
            times[227],
            times[239]
        );
    }
}

fn solid_png(size: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba.repeat((size * size) as usize))
            .unwrap();
    }
    bytes
}

fn png_source(bytes: Vec<u8>) -> Source {
    Resource::new(Kind::Image, bytes)
        .unwrap()
        .source(0)
        .unwrap()
}

#[test]
fn offscreen_headers_do_not_use_visible_slots_or_delay_the_first_preview() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let rx = enable(&mut s);
    let mut c = Canvas::default();
    for i in 0..300 {
        c.insert_object(
            0,
            png_source(solid_png(8, [i as u8, (i / 256) as u8, 0, 255])),
            Placement {
                origin: [-100. - 10. * i as f64, 10.],
                ..Default::default()
            },
        )
        .unwrap();
    }
    let front = c
        .insert_object(
            0,
            png_source(solid_png(8, [0, 0, 255, 255])),
            Placement::default(),
        )
        .unwrap();
    snapshot(&mut s, &c);
    assert!(s.displayed_objects().is_empty());
    wait(&rx);
    snapshot(&mut s, &c);
    assert_eq!(s.displayed_objects()[&front], [8., 8.]);
    wait(&rx);
    assert_eq!(pixel(&snapshot(&mut s, &c), 3, 3), [0, 0, 255, 255]);
    for _ in 0..12 {
        if !s.media_status().waiting {
            break;
        }
        wait(&rx);
        snapshot(&mut s, &c);
    }
    let status = s.media_status();
    assert_eq!(status.gpu_bytes, 256);
    assert_eq!(s.displayed_objects().len(), 1);
    assert!(!status.waiting && !status.needs_frame && !status.limited && status.failed == 0);
}

fn overlapping_images(scale: f64) -> Canvas {
    let mut c = Canvas::default();
    for rgba in [[255, 0, 0, 255], [0, 0, 255, 128]] {
        c.insert_object(
            0,
            png_source(solid_png(3200, rgba)),
            Placement {
                x_axis: [scale, 0.],
                y_axis: [0., scale],
                ..Default::default()
            },
        )
        .unwrap();
    }
    c
}

#[test]
fn limited_overlapping_images_keep_their_preview_without_double_blending() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let rx = enable(&mut s);
    let c = overlapping_images(0.08);
    snapshot(&mut s, &c);
    // Metadata, then a complete preview of each layer before any detail.
    for _ in 0..3 {
        wait(&rx);
        snapshot(&mut s, &c);
    }
    for _ in 0..120 {
        let status = s.media_status();
        assert!(status.uploaded <= 1 << 20 && status.gpu_bytes <= 64 << 20 && status.failed == 0);
        if !status.needs_frame && !status.waiting {
            break;
        }
        if !status.needs_frame {
            wait(&rx);
        }
        let pixels = snapshot(&mut s, &c);
        for y in [20, 40, 41, 225, 255] {
            close(pixel(&pixels, 120, y), [127, 0, 128, 255]);
        }
    }
    let status = s.media_status();
    assert!(status.limited && !status.needs_frame && !status.waiting);
    for obj in c.media(0).unwrap().objects() {
        assert_eq!(s.displayed_objects()[&obj.id()], [3200., 3200.]);
    }
    let pixels = snapshot(&mut s, &c);
    for y in 0..256 {
        for x in 0..256 {
            close(pixel(&pixels, x, y), [127, 0, 128, 255]);
        }
    }
}

fn corrupt_png() -> Vec<u8> {
    // Needs both an overview and a detail grid. One failed decode must
    // terminate all of the image's tile requests.
    let mut bytes = solid_png(1024, [0, 255, 0, 255]);
    let i = bytes.windows(4).position(|s| s == b"IDAT").unwrap();
    bytes[i + 4] ^= 255; // Intact dimensions, corrupt deflate stream.
    bytes
}

#[test]
fn corrupt_pixels_keep_a_clipped_movable_placeholder_and_preserve_ink() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let rx = enable(&mut s);
    let bytes = corrupt_png();
    let mut c = Canvas::default();
    let p = Placement {
        origin: [100., 10.],
        x_axis: [0., 1.],
        y_axis: [-1., 0.],
        crop: Some([[10., 5.], [90., 80.]]),
    };
    let id = c.insert_object(0, png_source(bytes), p).unwrap();
    stroke(&mut c, RED, &[[10., 80.], [300., 80.]]);
    snapshot(&mut s, &c);
    wait(&rx);
    let loading = snapshot(&mut s, &c);
    close(pixel(&loading, 30, 30), [237, 242, 245, 255]);
    wait(&rx);
    let error = snapshot(&mut s, &c);
    assert_eq!(s.media_status().failed, 1);
    assert!(!s.media_status().waiting);
    close(pixel(&error, 30, 30), [255, 240, 230, 255]);
    close(pixel(&error, 18, 30), [255; 4]);
    close(pixel(&error, 30, 80), [255, 0, 0, 255]);
    assert_eq!(s.displayed_objects()[&id], [1024., 1024.]);
    assert!(c.place_object(
        0,
        id,
        Placement {
            origin: [200., 10.],
            ..p
        }
    ));
    let moved = snapshot(&mut s, &c);
    close(pixel(&moved, 30, 30), [255; 4]);
    close(pixel(&moved, 130, 30), [255, 240, 230, 255]);
    assert!(c.remove_object(0, id));
    close(pixel(&snapshot(&mut s, &c), 130, 30), [255; 4]);
    assert!(s.displayed_objects().is_empty());
}

#[test]
fn object_edits_repair_only_intersections_including_first_insert_and_history() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut reference = Scene::new(s.device.clone(), s.queue.clone(), s.composite.format);
    let [_, pdf, png] = sources();
    let (a, b) = (raster(&pdf), raster(&png));
    for scene in [&mut s, &mut reference] {
        assert!(scene.replace_media(&[&a, &b]));
    }
    let mut c = Canvas::default();
    stroke(&mut c, GLASS, &[[5., 30.], [490., 30.]]);
    stroke(&mut c, MARKER, &[[5., 205.], [490., 205.]]);
    let check = |s: &mut Scene, r: &mut Scene, c: &Canvas, repairs: usize| {
        compare(s, r, c, 1., [W, H]);
        assert_eq!(s.plan.repairs, repairs);
        assert_eq!(s.plan.draws.len(), repairs);
        assert_eq!(s.updated, 0);
    };
    snapshot(&mut s, &c);
    let first = c.insert_object(0, pdf, Placement::default()).unwrap();
    check(&mut s, &mut reference, &c, 1);
    let p = Placement {
        x_axis: [50., 0.],
        y_axis: [0., 60.],
        ..Default::default()
    };
    let second = c.insert_object(0, png, p).unwrap();
    check(&mut s, &mut reference, &c, 1);
    assert!(c.reorder_object(0, second, 0));
    check(&mut s, &mut reference, &c, 1);
    let moved = Placement {
        origin: [250., 0.],
        ..p
    };
    s.set_interaction(Some((second, moved)), None);
    snapshot(&mut s, &c);
    assert!(c.place_object(0, second, moved));
    s.set_interaction(None, None);
    check(&mut s, &mut reference, &c, 1);
    assert!(c.undo());
    check(&mut s, &mut reference, &c, 2);
    assert!(c.redo());
    check(&mut s, &mut reference, &c, 2);
    assert!(c.remove_object(0, first));
    check(&mut s, &mut reference, &c, 1);
    assert!(c.undo());
    check(&mut s, &mut reference, &c, 1);
    // A skipped revision cannot reuse the single-change hint.
    assert!(c.undo());
    assert!(c.undo());
    compare(&mut s, &mut reference, &c, 1., [W, H]);
    assert_eq!(s.plan.draws.len(), 2);
    assert_eq!(s.plan.repairs, 0);
}

#[test]
fn mixed_preview_preserves_order_and_matches_commit_without_new_meshes() {
    use stonenote_core::{Element, ElementEdit, ElementPreview, Transform};
    let mut scene = scene(TextureFormat::Rgba8Unorm);
    let [_, pdf, _] = sources();
    assert!(scene.replace_media(&[&raster(&pdf)]));
    let mut c = Canvas::default();
    let obj = c.insert_object(0, pdf, Placement::default()).unwrap();
    let ink = stroke(&mut c, GLASS, &[[20., 40.], [120., 40.]]);
    stroke(&mut c, MARKER, &[[10., 40.], [400., 40.]]);
    let original = snapshot(&mut scene, &c);
    let ids = [Element::Ink(ink), Element::Object(obj)];
    for scale_width in [false, true] {
        let delta = Transform::new([0., 1.5], [300., 10.]).unwrap();
        let preview = ElementPreview {
            members: std::sync::Arc::new(ids.into()),
            delta,
            scale_width,
        };
        scene.set_element_preview(Some(preview));
        let during = snapshot(&mut scene, &c);
        assert_eq!(scene.updated, 0);
        assert_ne!(during, original);
        scene.set_element_preview(None);
        assert_eq!(snapshot(&mut scene, &c), original);
        assert!(c.edit_elements(0, &ids, ElementEdit::Transform { delta, scale_width }));
        assert_eq!(snapshot(&mut scene, &c), during);
        assert!(c.undo());
        assert_eq!(snapshot(&mut scene, &c), original);
    }
}
