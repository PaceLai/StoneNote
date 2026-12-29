//! Optional two-way test with Android's real JNI and Vulkan editor. The
//! Android half edits a copy, never the user's own documents.
use std::path::PathBuf;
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
