use stonenote_core::{BlendMode, Canvas, Stroke, StrokeId, StrokeStyle, Tool};
use stonenote_ink::{Brush, Geometry, Pressure};

const THICK: StrokeStyle = StrokeStyle {
    brush: Brush::Fixed { width: 12. },
    rgb: [250, 190, 20],
    opacity: 92,
    blend: BlendMode::Multiply,
};
const THIN: StrokeStyle = StrokeStyle {
    brush: Brush::PressurePen { min: 0.5, max: 2.5 },
    rgb: [5, 130, 180],
    opacity: 154,
    blend: BlendMode::Normal,
};
const RED: [u8; 3] = [220, 10, 48];

fn line(c: &mut Canvas, style: StrokeStyle, y: f64) -> StrokeId {
    c.set_tool(Tool::Pen);
    c.set_pen_style(style);
    let id = c.contact(1, 1, [0., y], Some(0.5), false).unwrap();
    c.contact(1, 2, [100., y], None, false);
    c.end(1);
    id
}
fn styles(c: &Canvas) -> Vec<StrokeStyle> {
    c.strokes().iter().map(Stroke::style).collect()
}
fn widths(c: &Canvas, index: usize) -> Vec<f32> {
    let stroke = &c.strokes()[index];
    let mut out = vec![];
    stroke.for_each_segment(stroke.pipeline(c.pressure()), 0, |s| out.push(s.end.width));
    out
}

#[test]
fn style_is_latched_once_and_missing_pressure_uses_a_fraction_after_mapping() {
    let mut c = Canvas::default();
    c.set_pen_style(THICK);
    let id = c.contact(1, 1, [0.; 2], Some(0.5), false);
    c.set_pen_style(THIN);
    assert!(!c.recolor(&[], RED));
    assert_eq!(c.contact(1, 2, [1.; 2], None, false), id);
    c.end(1);
    line(&mut c, THIN, 3.);
    c.contact(2, 3, [4.; 2], None, false);
    c.end(2);
    let raw = c.strokes()[1].samples().to_vec();
    c.set_pen_style(StrokeStyle::default());
    assert_eq!(widths(&c, 1), [1.5, 0.715]);
    c.set_algorithms(Pressure::Gamma(2.), Geometry::Projected);
    assert_eq!(widths(&c, 0), [12., 12.]);
    assert_eq!(widths(&c, 1), [1., 0.715]);
    assert_eq!(widths(&c, 2), [0.715]);
    c.set_algorithms(Pressure::Linear, Geometry::Tangent);
    assert_eq!(widths(&c, 1), [1.5, 0.715]);
    assert_eq!(styles(&c), [THICK, THIN, THIN]);
    assert_eq!(c.strokes()[1].samples(), raw);
}

#[test]
fn batch_swaps_only_rgb_in_place_and_no_ops_preserve_redo() {
    let mut c = Canvas::default();
    let a = line(&mut c, THICK, 0.);
    let b = line(&mut c, THIN, 20.);
    let d = line(&mut c, THIN, 40.);
    let identities = |c: &Canvas| {
        c.strokes()
            .iter()
            .map(|s| (s.id(), s.samples().as_ptr()))
            .collect::<Vec<_>>()
    };
    let before = identities(&c);
    assert!(c.recolor(&[d, a, d], RED));
    let after = [
        StrokeStyle { rgb: RED, ..THICK },
        THIN,
        StrokeStyle { rgb: RED, ..THIN },
    ];
    assert_eq!(styles(&c), after);
    assert_eq!(c.pen_style(), THIN);
    assert!(c.clear() && c.undo());
    assert!(c.undo());
    assert_eq!(styles(&c), [THICK, THIN, THIN]);
    assert!(!c.recolor(&[], RED));
    assert!(!c.recolor(&[b], THIN.rgb));
    assert!(c.redo());
    assert_eq!(styles(&c), after);
    assert_eq!(identities(&c), before);
    assert!(c.recolor(&[b], RED));
    assert!(!c.can_redo());
}

#[test]
fn both_erasers_and_viewport_use_the_stored_width() {
    let mut c = Canvas::default();
    let thick = line(&mut c, THICK, -5.);
    let thin = line(&mut c, THIN, -5.);
    assert!(c.strokes()[0].visible(c.view, [100.; 2]));
    assert!(!c.strokes()[1].visible(c.view, [100.; 2]));
    c.set_tool(Tool::StrokeEraser { diameter_dip: 4 });
    c.contact(2, 3, [50., 0.], None, false);
    c.end(2);
    assert_eq!(c.strokes().len(), 1);
    assert_eq!(c.strokes()[0].id(), thin);
    assert!(c.undo());
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    c.contact(2, 4, [50., 0.], None, false);
    c.end(2);
    assert_eq!(styles(&c), [THICK, THICK, THIN]);
    assert_eq!(c.strokes()[2].id(), thin);
    assert!(c.undo());
    assert_eq!(c.strokes()[0].id(), thick);
}

#[test]
fn recoloring_during_a_cut_closes_the_eraser_step_and_ignores_the_tail() {
    let mut c = Canvas::default();
    let original = line(&mut c, THICK, 0.);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    c.contact(2, 3, [40., 0.], None, false);
    let piece = c.strokes()[0].id();
    assert!(!c.recolor(&[piece], THICK.rgb));
    assert!(c.is_erasing(2));
    assert!(c.recolor(&[piece], RED));
    c.contact(2, 4, [80., 0.], None, false);
    c.end(2);
    assert_eq!(styles(&c), [StrokeStyle { rgb: RED, ..THICK }, THICK]);
    assert!(c.undo());
    assert_eq!(styles(&c), [THICK; 2]);
    assert!(c.undo());
    assert_eq!(c.strokes()[0].id(), original);
    assert!(c.redo() && c.redo());
    assert_eq!(c.strokes()[0].id(), piece);
    assert_eq!(c.strokes()[0].style().rgb, RED);
}

#[test]
fn a_piece_without_samples_can_change_color_independently_and_survive_replay() {
    let mut c = Canvas::default();
    let original = line(&mut c, THICK, 0.);
    let ptr = c.strokes()[0].samples().as_ptr();
    c.set_pen_style(THIN);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    for x in [30., 70.] {
        c.contact(2, 3, [x, 0.], None, false);
        c.end(2);
    }
    let ids = |c: &Canvas| c.strokes().iter().map(Stroke::id).collect::<Vec<_>>();
    let pieces = ids(&c);
    assert!(c.strokes()[1].samples().is_empty());
    assert!(!c.recolor(&[original], RED));
    assert!(c.recolor(&[pieces[1]], RED));
    let after = [THICK, StrokeStyle { rgb: RED, ..THICK }, THICK];
    assert_eq!(styles(&c), after);
    assert_eq!(c.strokes()[1].origin(), [38., 0.]);
    assert!(c.undo());
    assert_eq!(styles(&c), [THICK; 3]);
    assert!(c.undo() && c.undo());
    assert_eq!(ids(&c), [original]);
    assert_eq!(c.strokes()[0].samples().as_ptr(), ptr);
    assert!(c.redo() && c.redo() && c.redo());
    assert_eq!(styles(&c), after);
    assert_eq!(ids(&c), pieces);
    assert_eq!(c.strokes()[0].samples().as_ptr(), ptr);
    assert_eq!(c.strokes()[2].samples().as_ptr(), ptr.wrapping_add(1));
}
