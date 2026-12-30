#[path = "support/fonts.rs"]
mod fonts;
mod support;
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use stonenote_core::media::{Kind, Placement, Resource, Source};
use stonenote_media::{Error, Limits, Raster, decode};

fn source(bytes: Vec<u8>, kind: Kind) -> Source {
    Resource::new(kind, bytes).unwrap().source(0).unwrap()
}
fn at(r: &Raster, x: usize, y: usize) -> [u8; 4] {
    let i = (r.size()[0] as usize * y + x) * 4;
    r.pixels()[i..i + 4].try_into().unwrap()
}

#[test]
fn rotated_cropped_clipboard_export_excludes_other_objects_pages_and_camera() {
    use stonenote_core::{Canvas, Element};
    use stonenote_media::{export_png, read_import};
    let pdf = source(support::pdf(), Kind::Pdf { pages: 2 });
    let mut c = Canvas::default();
    let p = Placement {
        origin: [400., 200.],
        x_axis: [0., 1.],
        y_axis: [-1., 0.],
        crop: Some([[0., 0.], [40., 10.]]),
    };
    let id = c.insert_object(0, pdf.clone(), p).unwrap();
    c.insert_object(0, pdf.resource().source(1).unwrap(), Placement::default())
        .unwrap();
    let path = std::env::temp_dir().join(format!("sn-clip-{}.png", std::process::id()));
    let export = |c: &mut Canvas| {
        let f = c.copy_elements(0, &[Element::Object(id)]).unwrap();
        export_png(&f, &path).unwrap();
        let image = read_import(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        image
    };
    let image = export(&mut c);
    assert_eq!(image.pdf_pages(), 0);
    let r = decode(&image.original.source(0).unwrap(), 1., Limits::default()).unwrap();
    assert_eq!(r.size(), [20, 80]);
    assert_eq!(at(&r, 15, 4), [255, 0, 0, 255]);
    c.zoom(1, [200., 200.], 30.);
    assert_eq!(image.original.bytes(), export(&mut c).original.bytes());
}

#[test]
fn pdf_source_coordinates_are_stable_across_resolution() {
    let pdf = source(support::pdf(), Kind::Pdf { pages: 2 });
    let placement = Placement {
        origin: [1e10, -1e10],
        x_axis: [0.25, 2.],
        y_axis: [-3., 0.],
        crop: None,
    };
    for scale in [1, 3] {
        let r = decode(&pdf, scale as f64, Limits::default()).unwrap();
        assert_eq!(r.extent(), [80., 160.]);
        assert_eq!(r.size(), [80 * scale as u32, 160 * scale as u32]);
        for (x, y, color) in [
            (2, 2, [255, 0, 0, 255]),
            (77, 2, [0, 255, 0, 255]),
            (2, 157, [0, 0, 255, 255]),
            (77, 157, [255, 255, 0, 255]),
            (20, 34, [0, 0, 0, 255]),
        ] {
            assert_eq!(at(&r, x * scale, y * scale), color);
            let p = [x as f64, y as f64];
            assert_eq!(placement.unmap(placement.map(p)), Some(p));
        }
        let second = decode(&pdf.resource().source(1).unwrap(), 1., Limits::default()).unwrap();
        assert_ne!(r.key(), second.key());
        assert_eq!(second.extent(), [160., 80.]);
        assert_eq!(at(&second, 70, 30), [0, 255, 255, 255]);
    }
}

fn png() -> Vec<u8> {
    let mut bytes = vec![];
    PngEncoder::new(&mut bytes)
        .write_image(
            &[200, 102, 10, 128, 255, 99, 44, 0],
            2,
            1,
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    bytes
}

#[test]
fn import_detects_contents_and_preserves_complete_original() {
    let path = std::env::temp_dir().join(format!("stonenote-import-{}.tmp", std::process::id()));
    let read = |data: &[u8]| {
        std::fs::write(&path, data).unwrap();
        let file = stonenote_media::read_import(&path);
        std::fs::remove_file(&path).unwrap();
        file
    };
    let pdf = read(&support::pdf()).unwrap();
    assert_eq!(pdf.pdf_pages(), 2);
    assert_eq!(*pdf.extents, [[80., 160.], [160., 80.]]);
    assert_eq!(
        pdf.original.source(1).unwrap().known_extent(),
        Some([160., 80.])
    );
    assert_eq!(pdf.original.bytes(), support::pdf());
    let image = read(&png()).unwrap();
    assert_eq!(image.pdf_pages(), 0);
    assert_eq!(*image.extents, [[2., 1.]]);
    assert_eq!(
        image.original.source(0).unwrap().known_extent(),
        Some([2., 1.])
    );
    for data in [&b"%PDF-broken"[..], b"unknown", &png()[..20]] {
        assert!(read(data).is_err());
    }
}

#[test]
fn png_is_premultiplied_before_filtering() {
    let r = decode(&source(png(), Kind::Image), 1., Limits::default()).unwrap();
    assert_eq!(r.pixels(), &[100, 51, 5, 128, 0, 0, 0, 0]);
}

#[test]
fn jpeg_exif_rotates_once() {
    let mut bytes = vec![];
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 100);
    // Little-endian TIFF IFD0 with orientation 6 (clockwise quarter turn).
    encoder
        .set_exif_metadata(
            b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec(),
        )
        .unwrap();
    let mut rgb = vec![];
    for y in 0..16 {
        for x in 0..32 {
            rgb.extend_from_slice(&[if x < 16 { 255 } else { 0 }, if y < 8 { 255 } else { 0 }, 0]);
        }
    }
    encoder
        .write_image(&rgb, 32, 16, ExtendedColorType::Rgb8)
        .unwrap();
    let jpeg = source(bytes, Kind::Image);
    let r = decode(&jpeg, 1., Limits::default()).unwrap();
    assert_eq!(r.extent(), [16., 32.]);
    let (tx, rx) = std::sync::mpsc::channel();
    let mut worker = stonenote_media::tiles::Worker::new(move || {
        let _ = tx.send(());
    })
    .unwrap();
    let batch = [
        jpeg,
        source(vec![1, 2, 3], Kind::Image),
        source(png(), Kind::Image),
    ];
    assert!(worker.probe(&batch));
    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    let sizes: std::collections::HashMap<_, _> = worker.poll().into_iter().collect();
    assert_eq!(sizes[&((&batch[0]).into(), None)], Ok(r.extent()));
    assert_eq!(sizes[&((&batch[1]).into(), None)], Err(Error::Unsupported));
    assert_eq!(sizes[&((&batch[2]).into(), None)], Ok([2., 1.]));
    assert_eq!(worker.cached_bytes(), 0);
    for (x, y, red, green) in [
        (3, 3, true, false),
        (12, 3, true, true),
        (3, 28, false, false),
        (12, 28, false, true),
    ] {
        let [r, g, _, a] = at(&r, x, y);
        assert_eq!((r > 128, g > 128, a), (red, green, 255));
    }
}

#[test]
fn declarations_and_budgets_are_checked_before_rasterization() {
    let pdf = Kind::Pdf { pages: 2 };
    let check = |bytes, kind, scale, limits| decode(&source(bytes, kind), scale, limits).err();
    let limits = Limits::default();
    assert_eq!(
        check(support::pdf(), Kind::Image, 1., limits),
        Some(Error::Unsupported)
    );
    assert_eq!(check(png(), pdf, 1., limits), Some(Error::Unsupported));
    assert_eq!(
        check(b"%PDF-placeholder".to_vec(), pdf, 1., limits),
        Some(Error::Invalid)
    );
    assert_eq!(
        check(support::pdf(), Kind::Pdf { pages: 3 }, 1., limits),
        Some(Error::PageCount)
    );
    assert_eq!(
        check(support::pdf(), pdf, f64::NAN, limits),
        Some(Error::Invalid)
    );
    assert_eq!(check(support::pdf(), pdf, 1e30, limits), Some(Error::Limit));
    for (bytes, kind) in [(png(), Kind::Image), (support::pdf(), pdf)] {
        for budget in [
            Limits {
                input_bytes: 1,
                ..limits
            },
            Limits {
                max_side: 1,
                ..limits
            },
            Limits {
                raster_bytes: 4,
                ..limits
            },
        ] {
            assert_eq!(check(bytes.clone(), kind, 1., budget), Some(Error::Limit));
        }
    }
}

#[test]
#[ignore = "local trusted media-bench samples and installed CJK fonts"]
fn local_pdf_samples() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/media-bench");
    for (name, pages, page) in [
        ("tmp/pdfs/ctex.pdf", 202, 5),
        ("tmp/pdfs/scan.pdf", 1, 0),
        ("fonts2/zh.pdf", 1, 0),
    ] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let src = Resource::new(Kind::Pdf { pages }, bytes)
            .unwrap()
            .source(page)
            .unwrap();
        let r = decode(&src, 1.5, Limits::default()).unwrap();
        let dark = r
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 180)
            .count();
        eprintln!("{name} {:?} dark={dark}", r.size());
        assert!(dark > 1000);
        if name.ends_with("zh.pdf") {
            assert_eq!(r.size(), [1536, 1080]);
            if let Some(path) = std::env::var_os("STONENOTE_FONT_PREVIEW") {
                use image::ImageEncoder;
                let out = std::fs::File::create_new(path).unwrap();
                image::codecs::png::PngEncoder::new(out)
                    .write_image(r.pixels(), 1536, 1080, image::ExtendedColorType::Rgba8)
                    .unwrap();
            }
            // Two pixels per PDF point. Ignore Latin labels. Check Chinese,
            // Latin, digits and math symbols in the same CID font row.
            let columns = "中文试卷Aa09π∑√∞≤≥±∫".chars().count();
            for row in 0..9 {
                let cells = (0..columns)
                    .filter(|column| {
                        let x = (232 + 32 * column) * 2;
                        (row * 120..(row + 1) * 120)
                            .any(|y| (x..x + 64).any(|x| at(&r, x, y)[0] < 180))
                    })
                    .count();
                assert_eq!(cells, columns, "row {}", row + 1);
            }
        }
    }
}
