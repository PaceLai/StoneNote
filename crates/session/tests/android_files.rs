//! Optional two-way test with Android's real JNI and Vulkan editor. The
//! Android half edits a copy, never the user's own documents.
use std::path::PathBuf;
use stonenote_core::media::{Kind, PdfSheet, Placement, Resource};
use stonenote_core::{BlendMode, Canvas, PageSize, StrokeStyle, Tool};
use stonenote_session::Session;

fn root() -> PathBuf {
    std::env::var_os("STONENOTE_INTEROP_DIR")
        .expect("set STONENOTE_INTEROP_DIR")
        .into()
}

#[test]
#[ignore = "creates fixtures for Android CanvasTest"]
fn export_windows_notes() {
    let dir = root();
    std::fs::create_dir_all(&dir).unwrap();
    for paged in [false, true] {
        let mut c = if paged {
            Canvas::paged(&[PageSize::A4, PageSize::from_mm([297., 210.]).unwrap()]).unwrap()
        } else {
            Canvas::default()
        };
        use stonenote_core::paper::{PaperPreset, PaperScope};
        assert!(c.set_paper_style(PaperScope::Page(0), PaperPreset::Grid.style()));
        if paged {
            assert!(c.set_paper_style(PaperScope::Page(1), PaperPreset::Cornell.style()));
            assert!(c.set_paper_style(PaperScope::NewPages, PaperPreset::Dotted.style()));
        }
        c.set_input_clock(10_000_000.try_into().unwrap());
        c.set_pen_style(StrokeStyle {
            rgb: [0x0c, 0x31, 0xd7],
            opacity: 140,
            blend: BlendMode::Multiply,
            ..Default::default()
        });
        for (time, x) in [(101, 30.123456789), (102, 1100.)] {
            c.contact(1, time, [x, 40.], Some(1.15), false);
        }
        c.end(1);
        c.set_tool(Tool::AreaEraser { diameter_dip: 12 });
        c.contact(2, 103, [90., 40.], None, false);
        c.end(2);
        assert_eq!(c.stroke_count(), 2);
        // Optional V4 media pass uses the same real editor and byte-for-byte
        // assertions. The opaque PDF fixture tests storage, not decoding.
        if std::env::var_os("STONENOTE_INTEROP_MEDIA").is_some() {
            let pdf = Resource::new(
                Kind::Pdf { pages: 2 },
                b"%PDF-1.7\nStorage fixture\n%%EOF".to_vec(),
            )
            .unwrap();
            let png = Resource::new(
                Kind::Image,
                include_bytes!("../../../docs/color-comparison.png").to_vec(),
            )
            .unwrap();
            let placement = Placement {
                origin: [410.125, 720.25],
                ..Placement::default()
            };
            for i in 0..2 {
                c.insert_object(
                    0,
                    png.source(0).unwrap(),
                    Placement {
                        origin: [500. + i as f64 * 10., 600.],
                        ..placement
                    },
                )
                .unwrap();
            }
            c.insert_object(0, pdf.source(1).unwrap(), placement)
                .unwrap();
            if paged {
                assert!(c.remove_page(1));
                assert!(c.insert_pdf(
                    1,
                    &pdf,
                    &[PdfSheet {
                        page: 0,
                        size: PageSize::from_mm([297., 210.]).unwrap(),
                        placement
                    }]
                ));
            }
        }
        use stonenote_core::{Element, ElementEdit, Transform};
        let mut members: Vec<_> = c
            .strokes_on(0)
            .iter()
            .map(|s| Element::Ink(s.id()))
            .collect();
        if let Some(o) = c.media(0).unwrap().objects().first() {
            members.push(Element::Object(o.id()));
        }
        assert!(c.edit_elements(0, &members, ElementEdit::Group));
        let delta = Transform::around([20., 40.], 0.8, 0.22, [30., 58.]).unwrap();
        assert!(c.edit_elements(
            0,
            &members[..1],
            ElementEdit::Transform {
                delta,
                scale_width: true
            }
        ));
        c.snapshot()
            .unwrap()
            .save(&dir.join(format!("windows-{paged}.stonenote")))
            .unwrap();
    }
}

#[test]
#[ignore = "requires edited copies from Android CanvasTest"]
fn read_android_edits_on_windows() {
    for paged in [false, true] {
        let dir = root();
        let original = dir.join(format!("windows-{paged}.stonenote"));
        let mut from_tablet =
            Canvas::load(&dir.join(format!("android-{paged}.stonenote"))).unwrap();
        assert_eq!(from_tablet.layout().is_paged(), paged);
        assert_eq!(from_tablet.stroke_count(), 3);
        let strokes = from_tablet.strokes_on(0);
        assert_eq!(strokes[0].ticks_per_second(), 10_000_000);
        assert_eq!(strokes[2].ticks_per_second(), 1_000_000_000);
        assert_eq!(strokes[2].samples().len(), 2);
        assert_eq!(strokes[2].samples()[1].pressure, Some(1.));
        // Remove exactly the new stroke. Byte equality checks old clips, hidden
        // samples, style, QPC timestamps, view, and the empty landscape page.
        from_tablet.set_tool(Tool::StrokeEraser { diameter_dip: 10 });
        let pos = strokes_end(&from_tablet);
        from_tablet.contact(3, 110, pos, None, false);
        from_tablet.end(3);
        assert_eq!(
            from_tablet.snapshot().unwrap().encode().unwrap(),
            std::fs::read(original).unwrap()
        );
        let mut editor = Session::new(10_000_000.try_into().unwrap());
        editor.install(&mut from_tablet).unwrap();
        editor
            .snapshot(paged)
            .unwrap()
            .save(&dir.join(format!("return-{paged}.stonenote")))
            .unwrap();
    }
}

fn strokes_end(c: &Canvas) -> [f64; 2] {
    c.strokes_on(0)[2].samples()[1].pos
}
