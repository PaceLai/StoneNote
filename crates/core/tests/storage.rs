use stonenote_core::{BlendMode, Canvas, PageSize, StrokeStyle, Tool};
use stonenote_ink::{Brush, Geometry, Pressure, Segment};

#[test]
fn document_format_matches_published_v4_header_and_picker_metadata() {
    use stonenote_core::storage::DOCUMENT_FORMAT as format;
    assert_eq!(format.name, "StoneNote");
    assert_eq!(format.extension, "stonenote");
    assert_eq!(format.mime_type, "application/vnd.stonenote");
    // Pin the public V4 contract independently of the encoder and decoder.
    for mut c in [Canvas::default(), Canvas::paged(&[PageSize::A4]).unwrap()] {
        let bytes = c.snapshot().unwrap().encode().unwrap();
        assert_eq!(&bytes[..12], b"SNINK\x1a\r\n\x04\0\0\0");
        assert_eq!(&bytes[..8], format.magic);
        assert_eq!(format.version, 4);
    }
}

fn round_trip(c: &mut Canvas) -> Canvas {
    let bytes = c.snapshot().unwrap().encode().unwrap();
    let mut opened = Canvas::decode(&bytes).unwrap();
    assert!(!opened.can_undo() && !opened.can_redo() && !opened.is_modified());
    assert_eq!(opened.snapshot().unwrap().encode().unwrap(), bytes);
    opened
}

#[test]
fn pages_ink_clocks_and_view_survive_across_devices() {
    let small = PageSize::new([100., 50.]).unwrap();
    let mut c = Canvas::paged(&[PageSize::A4, small, PageSize::A4]).unwrap();
    c.set_input_clock(10_000_000.try_into().unwrap());
    c.set_algorithms(Pressure::Gamma(1.75), Geometry::Projected);
    let style = StrokeStyle {
        brush: Brush::PressurePen {
            min: 1.25,
            max: 9.25,
        },
        rgb: [255, 240, 32],
        opacity: 125,
        blend: BlendMode::Multiply,
    };
    c.set_pen_style(style);
    for (i, p) in [None, Some(-0.5), Some(1.3)].into_iter().enumerate() {
        c.contact(
            2,
            u64::MAX - 2 + i as u64,
            [1.12345678901234 + i as f64 * 500., 25.],
            p,
            false,
        );
    }
    c.end(2);
    assert!(c.move_page(0, 2));
    c.zoom(1, [17., 22.], 2.5);
    let mut o = round_trip(&mut c);
    assert_eq!(o.view, c.view);
    assert_eq!(o.at(0), c.view);
    assert_eq!(
        (o.geometry(), o.pressure()),
        (Geometry::Projected, Pressure::Gamma(1.75))
    );
    assert_eq!(o.layout().page_count(), 3);
    assert_eq!(o.layout().page(0).unwrap().size, small.dimensions());
    assert!(o.strokes_on(0).is_empty() && o.strokes_on(1).is_empty());
    let s = &o.strokes_on(2)[0];
    assert_eq!(s.samples(), c.strokes_on(2)[0].samples());
    assert_eq!(s.style(), style);
    assert_eq!(s.ticks_per_second(), 10_000_000);
    assert!(s.samples()[2].pos[0] > o.layout().page(2).unwrap().size[0]);
    assert_ne!(s.id(), c.strokes_on(2)[0].id());
    o.set_input_clock(1000.try_into().unwrap());
    o.contact(1, 2, o.view.screen([10., 12.]), None, false);
    o.end(1);
    let again = round_trip(&mut o);
    assert_eq!(again.strokes_on(0)[0].ticks_per_second(), 1000);
    assert_eq!(again.strokes_on(2)[0].ticks_per_second(), 10_000_000);
}

fn segments(c: &Canvas) -> Vec<Segment> {
    let mut out = vec![];
    for s in c.strokes() {
        s.for_each_segment(s.pipeline(c.pressure()), 0, |seg| out.push(seg));
    }
    out
}
#[test]
fn cut_between_samples_can_be_erased_again() {
    let mut c = Canvas::default();
    c.set_pen_style(StrokeStyle {
        brush: Brush::Fixed { width: 2. },
        ..Default::default()
    });
    for x in [0., 100.] {
        c.contact(1, 5, [x, 0.], None, false);
    }
    c.end(1);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    for x in [40., 46.001] {
        c.contact(2, 6, [x, 0.], None, false);
        c.end(2);
    }
    let expected = segments(&c);
    let mut o = round_trip(&mut c);
    assert_eq!(o.stroke_count(), 3);
    assert!(o.strokes()[1].samples().is_empty());
    assert_eq!(segments(&o), expected);
    o.set_tool(c.tool());
    o.contact(2, 9, [43., 0.], None, false);
    o.end(2);
    assert_eq!(o.stroke_count(), 2);
    assert!(o.undo());
    assert_eq!(segments(&o), expected);
    assert!(!o.is_modified() && !o.undo());
}

#[test]
fn save_points_survive_undo_branching_and_edits_during_io() {
    let mut c = Canvas::default();
    c.zoom(1, [0.; 2], 2.);
    assert!(!c.is_modified());
    c.contact(1, 2, [5.; 2], None, false);
    assert!(c.is_modified() && c.snapshot().is_err());
    c.contact(1, 3, [6.; 2], None, false);
    c.end(1);
    let ptr = c.strokes()[0].samples().as_ptr();
    let snap = c.snapshot().unwrap();
    assert_eq!(ptr, c.strokes()[0].samples().as_ptr());
    assert_eq!(c.edit_revision(), 0);
    c.contact(1, 4, [7.; 2], None, false);
    c.end(1);
    let file = snap.encode().unwrap();
    c.mark_saved(snap.point());
    assert_eq!(Canvas::decode(&file).unwrap().stroke_count(), 1);
    assert!(c.is_modified() && c.undo() && !c.is_modified());
    assert!(c.redo() && c.is_modified() && c.undo() && c.undo() && c.is_modified());
    c.contact(1, 5, [9.; 2], None, false);
    c.end(1);
    assert!(c.is_modified() && !c.can_redo());
    let mut o = round_trip(&mut c);
    o.set_algorithms(Pressure::Linear, Geometry::Projected);
    assert!(o.is_modified() && !o.can_undo());
    o.set_algorithms(Pressure::Linear, Geometry::Tangent);
    assert!(!o.is_modified());
}

#[test]
fn damaged_version_length_and_semantics_are_rejected() {
    let mut c = Canvas::default();
    c.contact(1, 1, [4.; 2], None, false);
    c.end(1);
    let bytes = c.snapshot().unwrap().encode().unwrap();
    for len in 0..bytes.len() {
        assert!(Canvas::decode(&bytes[..len]).is_err());
    }
    let mut bad = bytes.clone();
    for version in [1, 2, 3] {
        bad[8] = version;
        assert!(Canvas::decode(&bad).is_err());
    }
    bad[8] = 5;
    assert!(
        Canvas::decode(&bad)
            .err()
            .unwrap()
            .to_string()
            .contains("版本")
    );
    let mut bad = bytes.clone();
    bad[38] ^= 1;
    assert!(Canvas::decode(&bad).is_err());
    let page = bytes.windows(4).position(|b| b == b"PAGE").unwrap() + 8;
    for (at, value) in [
        (page, 0u64),
        (page + 8, u64::MAX),
        (page + 16, f64::NAN.to_bits()),
        (page + 49, 1f64.to_bits()),
        (page + 87, 0u64),
        (page + 103, f64::NAN.to_bits()),
    ] {
        let mut bad = bytes.clone();
        bad[at..at + 8].copy_from_slice(&value.to_le_bytes());
        let end = bad.len() - 4;
        let ink = 24 + u32::from_le_bytes(bad[12..16].try_into().unwrap()) as usize;
        let crc = crc32fast::hash(&bad[ink..end]);
        bad[end..].copy_from_slice(&crc.to_le_bytes());
        assert!(Canvas::decode(&bad).is_err());
    }
}

#[test]
fn cut_drops_erased_interior_but_keeps_pressure_support_and_order() {
    let mut c = Canvas::default();
    c.set_algorithms(Pressure::Gamma(1.3), Geometry::Tangent);
    for i in 0..=100 {
        c.contact(
            1,
            if i == 50 { 0x123456789abcdef0 } else { i },
            [i as f64, 12.],
            Some(i as f64 / 100.),
            false,
        );
    }
    c.end(1);
    c.set_tool(Tool::AreaEraser { diameter_dip: 14 });
    c.contact(1, 200, [50., 12.], None, false);
    c.end(1);
    assert_eq!(c.stroke_count(), 2);
    assert!(c.recolor(&[c.strokes()[1].id()], [200, 88, 17]));
    let bytes = c.snapshot().unwrap().encode().unwrap();
    assert!(
        !bytes
            .windows(8)
            .any(|b| b == 0x123456789abcdef0u64.to_le_bytes())
    );
    let mut o = round_trip(&mut c);
    assert_eq!(o.strokes()[1].style().rgb, [200, 88, 17]);
    assert_eq!(segments(&c), segments(&o));
    for doc in [&mut c, &mut o] {
        doc.set_algorithms(Pressure::Gamma(2.2), Geometry::Tangent);
        doc.set_tool(Tool::AreaEraser { diameter_dip: 6 });
        doc.contact(1, 250, [82., 12.], None, false);
        doc.end(1);
    }
    assert_eq!(segments(&c), segments(&o));
    assert_eq!(o.stroke_count(), 3);
}
