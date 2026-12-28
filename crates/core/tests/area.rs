use stonenote_core::{Canvas, Point, Stroke, StrokeId, StrokeStyle, Tool};
use stonenote_ink::{Brush, Geometry, Pressure, Segment};

const AREA: Tool = Tool::AreaEraser { diameter_dip: 4 };

fn fixed(width: f64) -> Canvas {
    let mut c = Canvas::default();
    c.set_pen_style(StrokeStyle {
        brush: Brush::Fixed { width },
        ..Default::default()
    });
    c
}
fn draw(c: &mut Canvas, points: &[Point]) {
    c.set_tool(Tool::Pen);
    for (i, p) in points.iter().enumerate() {
        c.contact(1, i as u64, *p, Some(i as f64), false);
    }
    c.end(1);
}
fn cut(c: &mut Canvas, points: &[Point]) {
    c.set_tool(AREA);
    for p in points {
        c.contact(2, 100, *p, None, false);
    }
    c.end(2);
}
fn ids(c: &Canvas) -> Vec<StrokeId> {
    c.strokes().iter().map(Stroke::id).collect()
}
fn segments(c: &Canvas, index: usize) -> Vec<Segment> {
    let s = &c.strokes()[index];
    let mut result = vec![];
    s.for_each_segment(s.pipeline(c.pressure()), 0, |seg| result.push(seg));
    assert_eq!(result.len(), s.point_count());
    assert_eq!(result[0].start, result[0].end);
    assert_eq!(result[0].start.pos, s.origin());
    assert!(result.windows(2).all(|w| w[0].end == w[1].start));
    result
}
fn ends(c: &Canvas, i: usize) -> [f64; 2] {
    let rows = segments(c, i);
    [rows[0].start.pos[0], rows.last().unwrap().end.pos[0]]
}
fn close(actual: [f64; 2], expected: [f64; 2]) {
    for (x, y) in actual.into_iter().zip(expected) {
        assert!((x - y).abs() < 1e-9, "{x} != {y}");
    }
}

#[test]
fn sparse_samples_keep_a_subpixel_fragment_and_its_independent_identity() {
    let mut c = fixed(2.);
    draw(&mut c, &[[0., 0.], [100., 0.]]);
    let raw = c.strokes()[0].samples().to_vec();
    let ptr = c.strokes()[0].samples().as_ptr();
    let original = ids(&c);
    cut(&mut c, &[[40., 0.]]);
    cut(&mut c, &[[46.001, 0.]]);
    let pieces = ids(&c);
    assert_eq!(pieces.len(), 3);
    assert!(pieces.iter().all(|id| !original.contains(id)));
    close(ends(&c, 0), [0., 37.]);
    close(ends(&c, 1), [43., 43.001]);
    close(ends(&c, 2), [49.001, 100.]);
    assert_eq!(c.strokes()[0].samples().as_ptr(), ptr);
    assert_eq!(c.strokes()[0].samples(), &raw[..1]);
    assert!(c.strokes()[1].samples().is_empty());
    assert_eq!(c.strokes()[2].samples(), &raw[1..]);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 4 });
    c.contact(3, 101, [43., 0.], None, false);
    c.end(3);
    assert_eq!(ids(&c), [pieces[0], pieces[2]]);
    assert!(c.undo());
    assert_eq!(ids(&c), pieces);
    assert!(c.undo() && c.undo());
    assert_eq!(ids(&c), original);
    assert_eq!(c.strokes()[0].samples(), raw);
    assert_eq!(c.strokes()[0].samples().as_ptr(), ptr);
    assert!(c.redo() && c.redo());
    assert_eq!(ids(&c), pieces);
}

#[test]
fn grazing_edge_does_not_expand_cut_or_repeat_it() {
    let mut c = fixed(10.);
    draw(&mut c, &[[-20., 0.], [20., 0.]]);
    let original = ids(&c);
    cut(&mut c, &[[0., 7.]]);
    assert_eq!(ids(&c), original);
    cut(&mut c, &[[0., 6.]]);
    let pieces = ids(&c);
    let offset = 13f64.sqrt();
    close(ends(&c, 0), [-20., -offset]);
    close(ends(&c, 1), [offset, 20.]);
    cut(&mut c, &[[0., 6.], [0., 6.]]);
    assert_eq!(ids(&c), pieces);
    assert!(c.undo());
    assert_eq!(ids(&c), original);
    cut(&mut c, &[[0., 8.]]);
    assert!(c.redo());
}

#[test]
fn cuts_through_many_samples_land_on_exact_vertices_without_duplicate_caps() {
    let mut c = fixed(2.);
    let points: Vec<_> = (0..=100).map(|x| [f64::from(x), 0.]).collect();
    draw(&mut c, &points);
    cut(&mut c, &[[25., 0.], [75., 0.]]);
    assert_eq!(c.strokes().len(), 2);
    close(ends(&c, 0), [0., 22.]);
    close(ends(&c, 1), [78., 100.]);
    for i in 0..2 {
        let s = &c.strokes()[i];
        assert_eq!(s.samples().len(), 23);
        assert_eq!(s.point_count(), 23);
    }
    let pieces = ids(&c);
    cut(&mut c, &[[75., 0.], [25., 0.]]);
    assert_eq!(ids(&c), pieces);
    cut(&mut c, &[[100., 0.], [0., 0.]]);
    assert!(c.strokes().is_empty());
    assert!(c.undo());
    assert_eq!(ids(&c), pieces);
    assert!(c.undo());
    assert_eq!(c.strokes()[0].samples().len(), 101);
}

#[test]
fn multi_hit_sweep_recuts_pieces_and_restores_order_in_one_step() {
    let mut c = fixed(2.);
    draw(&mut c, &[[0., 0.], [100., 0.], [100., 10.], [0., 10.]]);
    draw(&mut c, &[[40., 2.]]);
    draw(&mut c, &[[200., 0.]]);
    draw(&mut c, &[[0., 5.], [100., 5.]]);
    let before = ids(&c);
    cut(&mut c, &[[40., -20.], [40., 20.], [60., 20.], [60., -20.]]);
    let after = ids(&c);
    assert_eq!(after.len(), 9);
    assert_eq!(after[5], before[2]);
    close(ends(&c, 1), [43., 57.]);
    close(ends(&c, 3), [57., 43.]);
    close(ends(&c, 7), [43., 57.]);
    for _ in 0..3 {
        assert!(c.undo());
        assert_eq!(ids(&c), before);
        assert!(c.redo());
        assert_eq!(ids(&c), after);
    }
}

#[test]
fn pressure_is_mapped_before_interpolation_and_redo_keeps_cut_parameters() {
    let mut c = Canvas::default();
    c.set_pen_style(StrokeStyle {
        brush: Brush::PressurePen { min: 2., max: 12. },
        ..Default::default()
    });
    c.set_algorithms(Pressure::Gamma(2.), Geometry::Tangent);
    draw(&mut c, &[[0., 0.], [100., 0.]]);
    cut(&mut c, &[[50., 0.]]);
    let left = 47. / 1.05;
    let right = 53. / 0.95;
    close(ends(&c, 0), [0., left]);
    close(ends(&c, 1), [right, 100.]);
    assert!((f64::from(segments(&c, 0)[1].end.width) - (2. + 0.1 * left)).abs() < 1e-5);
    assert!(c.undo());
    c.set_pen_style(fixed(4.).pen_style());
    c.set_algorithms(Pressure::Linear, Geometry::Projected);
    assert!(c.redo());
    close(ends(&c, 0), [0., left]);
    close(ends(&c, 1), [right, 100.]);
    assert!((f64::from(segments(&c, 0)[1].end.width) - (2. + 0.1 * left)).abs() < 1e-5);
}

#[test]
fn event_zoom_no_camera_bridge_and_mode_switch_suppresses_contact_tail() {
    let mut c = fixed(2.);
    draw(&mut c, &[[0., 0.], [100., 0.]]);
    c.set_tool(AREA);
    c.zoom(4, [0.; 2], 2.);
    c.contact(2, 3, [20., 0.], None, false);
    c.contact(2, 4, [160., 0.], None, false);
    close(ends(&c, 1), [23., 78.]);
    c.set_tool(Tool::StrokeEraser { diameter_dip: 4 });
    c.contact(2, 5, [100., 0.], None, false);
    c.end(2);
    assert_eq!(c.strokes().len(), 3);
    assert!(c.undo());
    close(ends(&c, 0), [0., 100.]);
}

#[test]
fn projected_join_requires_visible_contact_and_stationary_pressure_can_be_trimmed() {
    let mut c = Canvas::default();
    let style = StrokeStyle {
        brush: Brush::PressurePen { min: 2., max: 14. },
        ..Default::default()
    };
    c.set_pen_style(style);
    c.set_algorithms(Pressure::Linear, Geometry::Projected);
    draw(&mut c, &[[0., 0.], [10., 0.]]);
    let original = ids(&c);
    c.zoom(2, [0.; 2], 20.);
    cut(&mut c, &[[60., 66.]]);
    assert_eq!(ids(&c), original);
    c.set_algorithms(Pressure::Linear, Geometry::Tangent);
    cut(&mut c, &[[60., 66.]]);
    assert_eq!(c.strokes().len(), 2);
    let mut c = Canvas::default();
    c.set_pen_style(style);
    draw(&mut c, &[[0., 0.], [0., 0.]]);
    cut(&mut c, &[[6., 0.]]);
    assert_eq!(c.strokes().len(), 1);
    assert_eq!(segments(&c, 0)[1].end.width, 8.);
    cut(&mut c, &[[0., 0.]]);
    assert!(c.strokes().is_empty());
}
