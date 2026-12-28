use stonenote_core::{Canvas, Layout, PageFit, PageSize, Tool};

fn size(w: f64, h: f64) -> PageSize {
    PageSize::new([w, h]).unwrap()
}

#[test]
fn mixed_edits_restore_original_samples_slots_and_styles() {
    let mut c = Canvas::paged(&[size(120., 100.), size(100., 80.)]).unwrap();
    let a = c.contact(1, 1, [95.125, 85.875], Some(1.1), false).unwrap();
    c.end(1);
    let raw = c.strokes()[0].samples().as_ptr();
    let b = c.contact(1, 2, [15., 144.], None, false).unwrap();
    c.end(1);
    assert!(c.recolor(&[b], [10, 20, 30]));
    assert!(c.insert_page(0, size(250., 200.)));
    assert!(c.move_page(1, 2));
    assert!(c.resize_page(2, size(50., 30.)));
    assert_eq!(c.strokes_on(2)[0].samples().as_ptr(), raw);
    assert!(c.remove_page(2));
    for _ in 0..3 {
        assert_eq!(c.layout().page_count(), 2);
        assert_eq!(c.strokes_on(1)[0].id(), b);
        assert!(c.undo());
        assert_eq!(c.layout().page(2).unwrap().size, [50., 30.]);
        assert_eq!(c.strokes_on(2)[0].id(), a);
        assert!(c.undo() && c.undo() && c.undo());
        let stroke = &c.strokes_on(0)[0];
        assert_eq!(stroke.samples().as_ptr(), raw);
        assert_eq!(stroke.samples()[0].pos, [95.125, 85.875]);
        assert_eq!(stroke.samples()[0].pressure, Some(1.1));
        assert_eq!(c.layout().page(0).unwrap().size, [120., 100.]);
        assert_eq!(c.strokes_on(1)[0].style().rgb, [10, 20, 30]);
        assert!(c.undo());
        assert_ne!(c.strokes_on(1)[0].style().rgb, [10, 20, 30]);
        assert!(c.undo() && c.undo());
        assert_eq!(c.stroke_count(), 0);
        assert!(!c.can_undo());
        for _ in 0..7 {
            assert!(c.redo());
        }
        assert!(!c.can_redo());
    }
}

#[test]
fn no_op_pages_and_navigation_keep_redo_and_cannot_move_active_ink() {
    let mut infinite = Canvas::default();
    assert!(!infinite.insert_page(0, PageSize::A4));
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let initial = c.layout().id();
    c.contact(1, 1, [10., 10.], None, false);
    assert!(!c.insert_page(1, PageSize::A4));
    assert!(!c.show_page(2, [500.; 2], 0, PageFit::Width));
    c.end(1);
    assert!(c.undo());
    assert!(!c.remove_page(0));
    assert!(!c.move_page(0, 0));
    assert!(!c.insert_page(2, PageSize::A4));
    assert!(!c.resize_page(0, PageSize::A4));
    assert!(c.show_page(3, [500.; 2], 0, PageFit::Whole));
    assert_eq!(c.at(3), c.view);
    assert_eq!(c.layout().id(), initial);
    assert!(c.can_redo());
    assert!(c.insert_page(1, PageSize::A4));
    assert!(!c.can_redo());
    assert_ne!(c.layout().id(), initial);
}

#[test]
fn sparse_sweep_crosses_unsampled_pages_and_returns_in_one_step() {
    for tool in [
        Tool::StrokeEraser { diameter_dip: 6 },
        Tool::AreaEraser { diameter_dip: 6 },
    ] {
        let mut c = Canvas::paged(&[size(100., 100.), size(80., 100.), size(100., 100.)]).unwrap();
        let gap = Layout::GAP;
        let pitch = 100. + gap;
        let mut ids = Vec::new();
        for i in 0..3 {
            let y = 50. + i as f64 * pitch;
            ids.push(c.contact(1, 1, [15., y], None, false).unwrap());
            c.contact(1, 2, [85., y], None, false);
            c.end(1);
        }
        c.set_tool(tool);
        c.contact(1, 3, [30., 5.], None, false);
        c.contact(1, 4, [30., 2. * pitch + 90.], None, false);
        c.contact(1, 5, [70., 2. * pitch + 90.], None, false);
        c.contact(1, 6, [70., 5.], None, false);
        c.end(1);
        let n = if matches!(tool, Tool::StrokeEraser { .. }) {
            0
        } else {
            3
        };
        let pieces = |c: &Canvas| {
            (0..3)
                .flat_map(|i| c.strokes_on(i).iter().map(|s| s.id()))
                .collect::<Vec<_>>()
        };
        let after = pieces(&c);
        for i in 0..3 {
            assert_eq!(c.strokes_on(i).len(), n);
        }
        assert!(c.move_page(0, 2));
        assert!(c.undo());
        assert!(c.undo());
        assert_eq!(pieces(&c), ids);
        assert!(c.redo());
        assert_eq!(pieces(&c), after);
    }
}

#[test]
fn passing_beside_a_narrow_sheet_does_not_hit_its_clipped_tail() {
    let mut c = Canvas::paged(&[size(200., 100.), size(40., 100.), size(200., 100.)]).unwrap();
    c.contact(1, 1, [100., 150.], None, false);
    c.contact(1, 2, [10., 150.], None, false);
    c.end(1);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 10 });
    c.contact(2, 3, [20., 10.], None, false);
    c.contact(2, 4, [20., 300.], None, false);
    c.end(2);
    assert_eq!(c.stroke_count(), 1);
    assert!(c.undo());
    assert_eq!(c.stroke_count(), 0);
}
