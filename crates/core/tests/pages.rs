use stonenote_core::{Canvas, Layout, PageSize, Tool, View};

fn sheets() -> Canvas {
    Canvas::paged(&[
        PageSize::new([200., 100.]).unwrap(),
        PageSize::new([100., 200.]).unwrap(),
    ])
    .unwrap()
}

#[test]
fn mixed_sizes_are_centered_and_only_intersecting_rows_are_visited() {
    assert!(Canvas::paged(&[]).is_none());
    for n in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(PageSize::new([n, 1.]).is_none());
    }
    let c = sheets();
    let layout = c.layout();
    let y = 100. + Layout::GAP;
    assert_eq!(layout.page(1).unwrap().origin, [50., y]);
    assert_eq!(layout.hit([0., 0.]), Some(0));
    assert_eq!(layout.hit([200., 0.]), None);
    assert_eq!(layout.hit([10., 100.]), None);
    assert_eq!(layout.hit([49.99, y]), None);
    assert_eq!(layout.hit([50., y]), Some(1));
    assert_eq!(layout.visible(View::default(), [200., y]), 0..1);
    let gap = View {
        origin: [0., 100.],
        zoom: 2.,
    };
    assert!(layout.visible(gap, [200., Layout::GAP * 2.]).is_empty());
    let count = 10_000;
    let many = Canvas::paged(&vec![PageSize::new([100.; 2]).unwrap(); count]).unwrap();
    let last = View {
        origin: [0., y * (count - 1) as f64],
        zoom: 1.,
    };
    assert_eq!(many.layout().visible(last, [100.; 2]), count - 1..count);
    assert_eq!(many.layout().hit(last.origin), Some(count - 1));
}

#[test]
fn lock_to_down_page_and_use_the_view_at_each_event() {
    let mut c = sheets();
    let y = 100. + Layout::GAP;
    let p = [50.125, y + 0.375];
    let id = c.contact(1, 1, p, Some(1.2), false).unwrap();
    c.zoom(3, p, 2.);
    c.contact(1, 2, [52.125, p[1]], None, false);
    c.contact(1, 4, [54.125, p[1]], None, false);
    assert_eq!(c.contact(1, 5, [100., 0.], None, false), Some(id));
    assert_eq!(c.writing_page(), Some(1));
    assert!(c.strokes_on(0).is_empty());
    let raw = c.strokes_on(1)[0].samples();
    assert_eq!(raw[0].pos, [0.125, 0.375]);
    assert_eq!(raw[0].pressure, Some(1.2));
    assert_eq!(raw[1].pos, [2.125, 0.375]);
    assert_eq!(raw[2].pos, raw[1].pos);
    assert!(raw[3].pos[1] < 0.);
    c.end(1);
    assert!(c.undo());
    assert_eq!(c.stroke_count(), 0);
    assert!(c.redo());
    assert_eq!(c.strokes_on(1)[0].id(), id);
}

#[test]
fn gap_start_ignores_drag_until_release_and_preserves_redo() {
    let mut c = sheets();
    c.contact(1, 1, [20., 10.], None, false);
    c.end(1);
    assert!(c.undo());
    for p in [[60., 110.], [60., 130.], [60., 80.]] {
        assert!(c.contact(2, 2, p, None, false).is_none());
    }
    c.end(2);
    assert!(c.redo());
    assert_eq!(c.stroke_count(), 1);
    assert!(c.contact(2, 3, [60., 130.], None, false).is_some());
}

#[test]
fn one_erase_gesture_replays_across_sheets_and_clear_is_local() {
    for tool in [
        Tool::AreaEraser { diameter_dip: 10 },
        Tool::StrokeEraser { diameter_dip: 10 },
    ] {
        let mut c = sheets();
        let a = c.contact(1, 1, [10., 10.], None, false).unwrap();
        c.end(1);
        let b = c.contact(1, 2, [60., 134.], None, false).unwrap();
        c.end(1);
        c.set_tool(tool);
        c.contact(1, 3, [10., 10.], None, false);
        c.contact(1, 4, [60., 134.], None, false);
        c.end(1);
        assert!(c.strokes_on(0).is_empty());
        assert!(c.strokes_on(1).is_empty());
        assert!(c.undo());
        assert_eq!(c.strokes_on(0)[0].id(), a);
        assert_eq!(c.strokes_on(1)[0].id(), b);
        assert!(c.redo());
        assert_eq!(c.stroke_count(), 0);
        assert!(c.undo());
        assert!(c.clear_at([100., 200.]));
        assert!(c.strokes_on(1).is_empty());
        assert_eq!(c.strokes_on(0)[0].id(), a);
        assert!(c.undo());
        assert_eq!(c.strokes_on(0)[0].id(), a);
        assert_eq!(c.strokes_on(1)[0].id(), b);
        assert!(c.redo());
        assert_eq!(c.stroke_count(), 1);
    }
}
