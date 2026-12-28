use stonenote_core::{Canvas, Stroke, StrokeId, Tool};

fn draw(c: &mut Canvas, x: f64) -> StrokeId {
    let id = c.contact(1, 1, [x, 2.], Some(0.), false).unwrap();
    for p in [0.4, 1.2] {
        assert_eq!(c.contact(1, 2, [x, 2.], Some(p), false), Some(id));
    }
    c.end(1);
    id
}

fn ids(c: &Canvas) -> Vec<StrokeId> {
    c.strokes().iter().map(Stroke::id).collect()
}

#[test]
fn only_changes_to_existing_ink_invalidate_the_render_prefix() {
    let mut c = Canvas::default();
    let initial = c.edit_revision();
    let first = draw(&mut c, 10.);
    let second = draw(&mut c, 50.);
    assert!(!c.recolor(&[first], c.strokes()[0].style().rgb));
    c.set_tool(Tool::StrokeEraser { diameter_dip: 8 });
    // Leave room for both the brush radius at full pressure and the eraser.
    c.contact(2, 3, [-20., 2.], None, false);
    assert_eq!(c.edit_revision(), initial);

    c.contact(2, 4, [10., 2.], None, false);
    let first_hit = c.edit_revision();
    assert_ne!(first_hit, initial);
    c.contact(2, 5, [50., 2.], None, false);
    let second_hit = c.edit_revision();
    assert_ne!(second_hit, first_hit);
    c.end(2);
    assert_eq!(c.edit_revision(), second_hit);
    assert!(c.undo());
    assert_eq!(ids(&c), [first, second]);
    assert_ne!(c.edit_revision(), second_hit);
    let restored = c.edit_revision();
    assert!(c.redo());
    assert!(c.strokes().is_empty());
    assert_ne!(c.edit_revision(), restored);
}

#[test]
fn round_trip_restores_samples_ids_and_order_without_copying_ink() {
    let mut c = Canvas::default();
    assert!(!c.undo() && !c.redo());
    let first = draw(&mut c, 10.);
    let second = draw(&mut c, 20.);
    assert_ne!(first, second);
    let original = c.strokes()[1].samples().to_vec();
    let ptr = c.strokes()[1].samples().as_ptr();
    c.zoom(3, [5., 6.], 3.);
    let view = c.view;
    assert!(c.clear() && !c.clear());
    assert!(c.strokes().is_empty());
    assert_eq!(c.view, view);
    for _ in 0..3 {
        assert!(c.undo());
        assert_eq!(ids(&c), [first, second]);
        assert!(c.undo());
        assert_eq!(ids(&c), [first]);
        assert!(c.undo() && !c.can_undo());
        assert!(c.strokes().is_empty());
        assert!(c.redo() && c.redo());
        assert_eq!(ids(&c), [first, second]);
        assert_eq!(c.strokes()[1].samples(), original);
        assert_eq!(c.strokes()[1].samples().as_ptr(), ptr);
        assert!(c.redo() && !c.can_redo());
        assert!(c.strokes().is_empty());
        assert_eq!(c.view, view);
    }
}

#[test]
fn only_real_edits_discard_redo() {
    let mut c = Canvas::default();
    let old = draw(&mut c, 3.);
    assert!(c.undo());
    assert!(!c.clear());
    c.zoom(3, [2.; 2], 4.);
    c.contact(1, 4, [0.; 2], None, true);
    c.contact(1, 5, [10.; 2], None, true);
    c.cancel();
    let view = c.view;
    assert!(c.redo());
    assert_eq!(ids(&c), [old]);
    assert_eq!(c.view, view);
    assert!(c.undo());
    assert_ne!(draw(&mut c, 3.), old);
    assert!(!c.redo());
    draw(&mut c, 4.);
    assert!(c.undo() && c.clear() && !c.redo());
    assert!(c.undo());
    assert_eq!(c.strokes().len(), 1);
}

#[test]
fn edits_during_contact_ignore_the_tail_until_release() {
    for clear in [false, true] {
        let mut c = Canvas::default();
        let id = c.contact(7, 1, [0.; 2], None, false).unwrap();
        assert!(!c.redo());
        assert_eq!(c.contact(7, 2, [1.; 2], None, false), Some(id));
        assert!(if clear { c.clear() } else { c.undo() });
        assert_eq!(c.contact(7, 3, [2.; 2], None, false), None);
        assert!(c.strokes().is_empty());
        assert!(if clear { c.undo() } else { c.redo() });
        assert_eq!(ids(&c), [id]);
        assert_eq!(c.contact(7, 4, [3.; 2], None, false), None);
        c.end(7);
        assert_ne!(c.contact(7, 5, [4.; 2], None, false).unwrap(), id);
        c.cancel();
        assert!(c.undo());
        assert_eq!(ids(&c), [id]);
        assert_eq!(c.strokes()[0].samples().len(), 2);
    }
}
