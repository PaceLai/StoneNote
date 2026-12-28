use stonenote_core::{Canvas, Point, Stroke, StrokeId, StrokeStyle, Tool};
use stonenote_ink::{Brush, Geometry, Pressure};

const ERASER: Tool = Tool::StrokeEraser { diameter_dip: 10 };

fn dot(c: &mut Canvas, pos: Point) -> StrokeId {
    let id = c.contact(1, 1, pos, None, false).unwrap();
    c.end(1);
    id
}

fn ids(c: &Canvas) -> Vec<StrokeId> {
    c.strokes().iter().map(Stroke::id).collect()
}

#[test]
fn scattered_hits_in_one_drag_restore_order_across_repeated_undo_redo() {
    let mut c = Canvas::default();
    for x in [20., 150., 40., 50., 180., 90., 70., 210.] {
        dot(&mut c, [x, 0.]);
    }
    let original = ids(&c);
    let remaining = [original[1], original[4], original[7]];
    c.set_tool(ERASER);
    for x in [0., 55., 100., 0.] {
        assert_eq!(c.contact(2, 2, [x, 0.], Some(1.), false), None);
    }
    assert_eq!(ids(&c), remaining);
    c.end(2);
    for _ in 0..3 {
        assert!(c.undo());
        assert_eq!(ids(&c), original);
        assert!(c.redo());
        assert_eq!(ids(&c), remaining);
    }
    assert!(c.undo());
    c.contact(2, 4, [0., 100.], None, false);
    c.end(2);
    c.set_tool(Tool::Pen);
    assert!(c.redo());
    assert_eq!(ids(&c), remaining);
}

#[test]
fn zoom_uses_sample_view_and_does_not_sweep_across_camera_jumps() {
    let mut c = Canvas::default();
    let a = dot(&mut c, [10., 0.]);
    let b = dot(&mut c, [30., 0.]);
    let d = dot(&mut c, [50., 0.]);
    c.set_tool(ERASER);
    c.zoom(4, [0.; 2], 2.);
    c.contact(2, 3, [10., 5.], None, false);
    assert_eq!(ids(&c), [b, d]);
    c.contact(2, 4, [100., 8.], None, false);
    assert_eq!(ids(&c), [b, d]);
    c.contact(2, 5, [100., 6.], None, false);
    assert_eq!(ids(&c), [b]);
    c.end(2);
    assert!(c.undo());
    assert_eq!(ids(&c), [a, b, d]);
}

#[test]
fn tool_change_cancel_and_pan_break_the_sweep() {
    let mut c = Canvas::default();
    let a = dot(&mut c, [0., 0.]);
    let b = dot(&mut c, [50., 0.]);
    let d = dot(&mut c, [100., 0.]);
    c.set_tool(ERASER);
    c.contact(2, 2, [0., 0.], None, false);
    c.cancel();
    c.contact(2, 3, [100., 0.], None, false);
    c.contact(2, 4, [50., 0.], None, true);
    c.contact(2, 5, [0., 0.], None, false);
    c.set_tool(Tool::Pen);
    c.contact(2, 6, [90., 0.], None, false);
    c.end(2);
    assert_eq!(ids(&c), [b]);
    assert!(c.undo());
    assert_eq!(ids(&c), [b, d]);
    assert!(c.undo());
    assert_eq!(ids(&c), [a, b, d]);
}

#[test]
fn undo_mid_sweep_suppresses_tail_and_empty_erase_preserves_redo() {
    let mut c = Canvas::default();
    let a = dot(&mut c, [0., 0.]);
    c.set_tool(ERASER);
    c.contact(1, 2, [0.; 2], None, false);
    assert!(c.undo());
    c.contact(1, 3, [0.; 2], None, false);
    c.end(1);
    assert_eq!(ids(&c), [a]);
    assert!(c.redo());
    c.contact(1, 4, [0.; 2], None, false);
    c.end(1);
    assert!(c.undo());
    assert_eq!(ids(&c), [a]);
    c.contact(1, 5, [0.; 2], None, false);
    assert!(!c.can_redo());
}

#[test]
fn changing_the_pen_does_not_change_old_hits_or_recorded_results() {
    let mut c = Canvas::default();
    c.contact(1, 1, [-100., 0.], Some(0.), false);
    c.contact(1, 2, [100., 0.], Some(0.), false);
    c.end(1);
    let original = c.strokes()[0].samples().to_vec();
    c.set_tool(ERASER);
    c.contact(1, 3, [0., 9.], None, false);
    c.end(1);
    assert_eq!(c.strokes().len(), 1);
    c.set_pen_style(StrokeStyle {
        brush: Brush::Fixed { width: 10. },
        ..Default::default()
    });
    c.set_algorithms(Pressure::Linear, Geometry::Projected);
    c.contact(1, 4, [0., 9.], None, false);
    c.end(1);
    assert_eq!(c.strokes().len(), 1);
    c.contact(1, 5, [0., 5.], None, false);
    c.end(1);
    assert!(c.strokes().is_empty());
    assert!(c.undo());
    c.set_algorithms(Pressure::Linear, Geometry::Tangent);
    assert_eq!(c.strokes()[0].samples(), original);
    assert!(c.redo());
    assert!(c.strokes().is_empty());
}
