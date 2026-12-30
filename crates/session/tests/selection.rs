use stonenote_core::{
    Canvas, Element, ElementEdit, PageSize, Tool, Transform,
    media::{Import, Kind, Placement, Resource},
};
use stonenote_session::{
    Command, Phase, Pointer, PointerSample, PointerTool, Session, media::ObjectAction,
};

fn input(s: &mut Session, phase: Phase, pos: [f64; 2], tool: PointerTool) {
    assert!(
        s.pointer(PointerSample {
            pointer: Pointer {
                device: 7,
                id: 3,
                tool
            },
            phase,
            pos,
            time: 12,
            pressure: None,
            tilt: None,
            in_contact: matches!(phase, Phase::Down | Phase::Move),
            cancelled: false,
            buttons: Default::default(),
            pan: false,
        })
        .is_none()
    );
}

fn line(c: &mut Canvas, a: [f64; 2], b: [f64; 2]) -> Element {
    let id = c.contact(1, 1, a, Some(1.), false).unwrap();
    if a != b {
        c.contact(1, 2, b, Some(1.), false);
    }
    c.end(1);
    Element::Ink(id)
}
fn editor(mut c: Canvas) -> Session {
    let mut s = Session::new(1000.try_into().unwrap());
    s.install(&mut c).unwrap();
    s.set_selecting(true);
    s
}
fn trace(s: &mut Session, path: &[[f64; 2]]) {
    input(s, Phase::Down, path[0], PointerTool::Pen);
    for &p in &path[1..] {
        input(s, Phase::Move, p, PointerTool::Pen);
    }
    input(s, Phase::Up, *path.last().unwrap(), PointerTool::Pen);
}

#[test]
fn rectangle_is_closed_uses_centreline_and_never_edits_on_selection() {
    let mut c = Canvas::default();
    let a = line(&mut c, [10., 10.], [100., 10.]);
    let dot = line(&mut c, [40., 25.], [40., 25.]);
    let mut s = editor(c);
    let state = s.canvas().content_state();
    s.selection_command(36);
    trace(&mut s, &[[99., 25.], [10., 10.]]);
    assert_eq!(s.selected_elements(), [dot]);
    trace(&mut s, &[[100., 25.], [10., 10.]]);
    assert_eq!(s.selected_elements(), [a, dot]);
    assert_eq!(s.canvas().content_state(), state);
    assert!(s.object_action(ObjectAction::Delete));
    assert_eq!(s.canvas().stroke_count(), 0);
    assert!(s.command(Command::Undo, 3, [300., 300.]));
    assert_eq!(s.canvas().stroke_count(), 2);
    trace(&mut s, &[[0., 0.], [101., 30.]]);
    assert!(s.canvas().can_redo());
    s.selection_command(44);
    assert!(s.selection_frame().is_none());
}

#[test]
fn concavity_rejects_crossings_even_between_inside_endpoints_and_allows_boundary() {
    let mut c = Canvas::default();
    line(&mut c, [10., 70.], [90., 70.]);
    let edge = line(&mut c, [10., 40.], [90., 40.]);
    let mut s = editor(c);
    s.selection_command(37);
    trace(
        &mut s,
        &[
            [0., 0.],
            [100., 0.],
            [100., 100.],
            [60., 100.],
            [60., 40.],
            [40., 40.],
            [40., 100.],
            [0., 100.],
        ],
    );
    assert_eq!(s.selected_elements(), [edge]);
    input(&mut s, Phase::Down, [30., 40.], PointerTool::Finger);
    input(&mut s, Phase::Move, [50., 80.], PointerTool::Finger);
    assert!(s.element_preview().is_some());
    s.navigate(4, [0.; 2], [0.; 2], 1.);
    assert!(s.element_preview().is_none());
    input(&mut s, Phase::Up, [80., 40.], PointerTool::Finger);
    assert_eq!(s.selected_elements(), [edge]);
}

#[test]
fn page_lock_shift_alt_and_cancellation() {
    let mut c = Canvas::paged(&[PageSize::new([100., 100.]).unwrap(); 2]).unwrap();
    let a = line(&mut c, [20., 20.], [30., 20.]);
    let b = line(&mut c, [20., 60.], [30., 60.]);
    line(&mut c, [20., 150.], [30., 150.]);
    let mut s = editor(c);
    s.selection_command(36);
    trace(&mut s, &[[5., 10.], [80., 180.]]);
    assert_eq!(s.selected_elements(), [a, b]);
    s.selection_modifiers(false, true);
    input(&mut s, Phase::Down, [5., 10.], PointerTool::Mouse);
    s.selection_modifiers(false, false);
    input(&mut s, Phase::Up, [40., 40.], PointerTool::Mouse);
    assert_eq!(s.selected_elements(), [b]);
    s.selection_modifiers(true, false);
    trace(&mut s, &[[5., 130.], [80., 180.]]);
    assert_eq!(s.selected_elements(), [b]);
    input(&mut s, Phase::Down, [0., 0.], PointerTool::Mouse);
    input(&mut s, Phase::Cancel, [70., 50.], PointerTool::Mouse);
    assert_eq!(s.selected_elements(), [b]);
    trace(&mut s, &[[0., 0.], [60., 35.]]);
    assert_eq!(s.selected_elements(), [a, b]);
    assert_eq!(s.selection_frame().unwrap().0, 0);
}

#[test]
fn flat_group_requires_complete_coverage_but_not_empty_space() {
    let mut c = Canvas::default();
    let a = line(&mut c, [10., 60.], [20., 60.]);
    let b = line(&mut c, [70., 60.], [80., 60.]);
    assert!(c.edit_elements(0, &[a, b], ElementEdit::Group));
    let mut s = editor(c);
    trace(&mut s, &[[10., 60.]]);
    assert_eq!(s.selected_elements(), [a, b]);
    s.selection_command(36);
    s.selection_command(44); // Start a fresh lasso, away from active handles.
    trace(&mut s, &[[5., 50.], [40., 80.]]);
    assert!(s.selected_elements().is_empty());
    s.selection_command(37);
    trace(
        &mut s,
        &[
            [0., 10.],
            [100., 10.],
            [100., 80.],
            [60., 80.],
            [60., 30.],
            [40., 30.],
            [40., 80.],
            [0., 80.],
        ],
    );
    assert_eq!(s.selected_elements(), [a, b]);
}

#[test]
fn media_crop_and_mixed_group_filters_do_not_select_partial_groups() {
    let mut c = Canvas::default();
    let a = line(&mut c, [20., 30.], [45., 30.]);
    let img = Import::new(
        Resource::new(Kind::Image, vec![55]).unwrap(),
        vec![[100., 100.]],
    );
    let o = c
        .insert_object(
            0,
            img.original.source(0).unwrap(),
            Placement {
                origin: [80., 10.],
                x_axis: [1., 1.],
                y_axis: [-1., 1.],
                crop: Some([[0., 0.], [20., 20.]]),
            },
        )
        .unwrap();
    let pdf = Import::new(
        Resource::new(Kind::Pdf { pages: 1 }, vec![39]).unwrap(),
        vec![[10., 10.]],
    );
    let pdf_id = c
        .insert_object(0, pdf.original.source(0).unwrap(), Placement::default())
        .unwrap();
    assert!(c.edit_elements(0, &[a, Element::Object(o)], ElementEdit::Group));
    let mut s = editor(c);
    s.displayed_objects(
        [(o, [100., 100.]), (pdf_id, [10., 10.])]
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>()
            .into(),
    );
    trace(&mut s, &[[80., 30.]]);
    assert_eq!(s.selected_elements().len(), 2);
    assert!(s.preview().is_none() && s.selected_object().is_none());
    s.selection_command(36);
    s.selection_command(44);
    trace(&mut s, &[[11., 9.], [99., 51.]]);
    assert!(s.selected_elements().is_empty());
    trace(&mut s, &[[11., 9.], [100., 51.]]);
    assert_eq!(s.selected_elements(), [a, Element::Object(o)]);
    s.selection_command(41);
    trace(&mut s, &[[-1., -1.], [101., 60.]]);
    assert_eq!(s.selected_object(), Some(pdf_id));
    s.selection_command(43);
    trace(&mut s, &[[-1., -1.], [101., 60.]]);
    assert!(s.selected_elements().is_empty());
    s.selection_command(42);
    assert_eq!(s.selection_flags() >> 4, 2);
}

#[test]
fn cut_without_samples_uses_transformed_endpoints_for_tap_and_lasso() {
    let mut c = Canvas::default();
    line(&mut c, [0., 0.], [100., 0.]);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    for x in [25., 55.] {
        c.contact(2, 3, [x, 0.], None, false);
        c.end(2);
    }
    assert!(c.strokes()[1].samples().is_empty());
    let id = Element::Ink(c.strokes()[1].id());
    let delta = Transform::new([0., 1.], [100., 100.]).unwrap();
    assert!(c.edit_elements(
        0,
        &[id],
        ElementEdit::Transform {
            delta,
            scale_width: false
        }
    ));
    let mut s = editor(c);
    trace(&mut s, &[[100., 140.]]);
    assert_eq!(s.selected_elements(), [id]);
    s.selection_command(36);
    trace(&mut s, &[[98., 130.], [102., 150.]]);
    assert_eq!(s.selected_elements(), [id]);
    trace(&mut s, &[[98., 134.], [102., 150.]]);
    assert!(s.selected_elements().is_empty());
}

#[test]
fn point_priority_type_switch_and_zoom_stay_in_page_space() {
    let mut c = Canvas::default();
    let ink = line(&mut c, [30., 30.], [75., 30.]);
    let source = Resource::new(Kind::Image, vec![9]).unwrap();
    let object = c
        .insert_object(0, source.source(0).unwrap(), Placement::default())
        .unwrap();
    let mut s = editor(c);
    s.displayed_objects(std::sync::Arc::new([(object, [120., 120.])].into()));
    trace(&mut s, &[[50., 30.]]);
    assert_eq!(s.selected_elements(), [ink]);
    let old = s.selection_frame().unwrap().1;
    s.zoom(9, [0.; 2], 2.);
    let new = s.selection_frame().unwrap().1;
    assert_eq!(new, old.map(|p| p.map(|x| x * 2.)));
    s.selection_command(41);
    assert!(s.selected_elements().is_empty());
    trace(&mut s, &[[100., 60.]]);
    assert_eq!(s.selected_object(), Some(object));
    assert!(s.edit_command(51, 0.));
    assert!(s.edit_command(52, 0.));
    assert_ne!(s.edit_info()[4], 0.); // Media-only bar with both preferences off.
    s.selection_command(36);
    input(&mut s, Phase::Down, [40., 40.], PointerTool::Mouse);
    input(&mut s, Phase::Move, [150., 150.], PointerTool::Mouse);
    assert!(s.preview().is_some()); // Inside the selected image, even in rectangle mode.
    s.cancel();
    assert_eq!(s.selected_object(), Some(object));
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement(),
        Placement::default()
    );
}

#[test]
fn large_rectangle_keeps_every_member_when_highlights_are_bounded() {
    let mut c = Canvas::default();
    for i in 0..70000 {
        let p = [(i % 350) as f64, (i / 350) as f64];
        line(&mut c, p, p);
    }
    let mut s = editor(c);
    s.selection_command(36);
    trace(&mut s, &[[-1., -1.], [400., 300.]]);
    assert_eq!(s.selected_elements().len(), 70000);
    assert_eq!(s.selection_flags() >> 7, 32767);
    assert_eq!(s.selection_lines().unwrap().1.len(), 4);
}

fn pair() -> Session {
    let mut c = Canvas::default();
    line(&mut c, [100., 100.], [200., 100.]);
    line(&mut c, [100., 200.], [200., 200.]);
    let mut s = editor(c);
    s.selection_command(36);
    trace(&mut s, &[[60., 60.], [240., 240.]]);
    s
}

#[test]
fn dragging_blank_space_is_transient_and_single_step_even_after_lasso() {
    let mut s = pair();
    let original = s.canvas().content_state();
    let points = s.canvas().strokes()[0].samples().to_vec();
    input(&mut s, Phase::Down, [150., 150.], PointerTool::Mouse);
    for i in 0..20 {
        input(
            &mut s,
            Phase::Move,
            [150. + i as f64, 170.],
            PointerTool::Mouse,
        );
    }
    assert_eq!(s.element_preview().unwrap().delta.offset(), [19., 20.]);
    assert!(s.snapshot(false).is_err());
    assert!(s.install(&mut Canvas::default()).is_err());
    assert_eq!(s.canvas().content_state(), original);
    input(&mut s, Phase::Up, [190., 180.], PointerTool::Mouse);
    assert_eq!(s.canvas().strokes()[0].origin(), [140., 130.]);
    assert_eq!(s.canvas().strokes()[1].origin(), [140., 230.]);
    assert_eq!(s.canvas().strokes()[0].samples(), points);
    assert_eq!(s.selected_elements().len(), 2);
    assert!(s.command(Command::Undo, 100, [400.; 2]));
    assert_eq!(s.canvas().content_state(), original);
    trace(&mut s, &[[40.; 2], [260.; 2]]);
    input(&mut s, Phase::Down, [150.; 2], PointerTool::Pen);
    input(&mut s, Phase::Move, [200.; 2], PointerTool::Pen);
    s.cancel();
    assert!(s.canvas().can_redo() && s.element_preview().is_none());
    assert_eq!(s.canvas().content_state(), original);
}

#[test]
fn rotation_snaps_absolute_angle_with_hysteresis_and_group_remembers_direction() {
    let mut s = pair();
    let knob = stonenote_core::rotation_handle(s.selection_frame().unwrap().1)[1];
    let rotate = |degrees: f64| {
        Transform::around([150.; 2], 1., degrees.to_radians(), [0.; 2])
            .unwrap()
            .map(knob)
    };
    input(&mut s, Phase::Down, knob, PointerTool::Pen);
    for (requested, expected) in [(86., 86.), (88., 90.), (94., 90.), (96., 96.), (45., 45.)] {
        input(&mut s, Phase::Move, rotate(requested), PointerTool::Pen);
        assert!((s.edit_info()[5] - expected).abs() < 1e-7);
    }
    input(&mut s, Phase::Up, rotate(45.), PointerTool::Pen);
    assert!((s.edit_info()[5] - 45.).abs() < 1e-7);
    assert!(s.edit_command(45, 0.));
    assert_eq!(s.canvas().groups(0).unwrap().len(), 1);
    s.selection_command(44);
    trace(&mut s, &[[20.; 2], [280.; 2]]);
    assert!((s.edit_info()[5] - 45.).abs() < 1e-7);
    assert!(s.edit_command(52, 0.));
    trace(&mut s, &[rotate(45.), rotate(89.)]);
    assert!((s.edit_info()[5] - 89.).abs() < 1e-7);
    assert!(s.edit_command(46, 0.));
    assert!(s.canvas().groups(0).unwrap().is_empty());
    assert!(s.command(Command::Undo, 100, [400.; 2]));
    assert!((s.canvas().groups(0).unwrap()[0].angle().to_degrees() - 89.).abs() < 1e-7);
}

#[test]
fn opposite_corner_scales_width_by_default_and_can_keep_it_fixed() {
    for corner in 0..4 {
        let mut s = pair();
        let frame = s.selection_frame().unwrap().1;
        let a = frame[(corner + 2) % 4];
        let b = frame[corner];
        let dst = std::array::from_fn(|i| 2. * b[i] - a[i]);
        let old = s.canvas().strokes()[0].style().brush.max_radius();
        if corner % 2 == 1 {
            assert!(s.edit_command(51, 0.));
        }
        trace(&mut s, &[b, dst]);
        let ink = &s.canvas().strokes()[0];
        assert!((ink.transform().scale() - 2.).abs() < 1e-8);
        assert_eq!(ink.transform().map(a), a);
        assert_eq!(
            ink.style().brush.max_radius(),
            if corner % 2 == 0 { old * 2. } else { old }
        );
    }
}

#[test]
fn mixed_style_edits_preserve_pressure_blend_media_and_pen_preset() {
    use stonenote_core::{BlendMode, StrokeStyle};
    use stonenote_ink::Brush;
    let mut c = Canvas::default();
    c.set_pen_style(StrokeStyle {
        brush: Brush::PressurePen { min: 1., max: 5. },
        ..Default::default()
    });
    line(&mut c, [30.; 2], [100.; 2]);
    let preset = StrokeStyle {
        brush: Brush::Fixed { width: 10. },
        opacity: 95,
        blend: BlendMode::Multiply,
        ..Default::default()
    };
    c.set_pen_style(preset);
    line(&mut c, [35.; 2], [100.; 2]);
    let img = Import::new(
        Resource::new(Kind::Image, vec![42]).unwrap(),
        vec![[100.; 2]],
    );
    let oid = c
        .insert_object(0, img.original.source(0).unwrap(), Placement::default())
        .unwrap();
    let mut s = editor(c);
    s.selection_command(36);
    s.set_pen_style(preset);
    trace(&mut s, &[[-1.; 2], [120.; 2]]);
    assert_eq!(s.selected_elements().len(), 3);
    assert!(s.edit_command(47, 0x003399 as f64));
    assert_eq!(s.canvas().strokes()[1].style().opacity, 95);
    assert!(s.edit_command(48, 0.5));
    assert!(s.edit_command(49, 2.));
    assert_eq!(
        s.canvas().strokes()[0].style().brush,
        Brush::PressurePen { min: 2., max: 10. }
    );
    assert!(s.edit_command(50, 4.));
    let [a, b] = s.canvas().strokes() else {
        panic!()
    };
    assert_eq!(a.style().brush, Brush::PressurePen { min: 0.8, max: 4. });
    assert_eq!(
        b.style(),
        StrokeStyle {
            rgb: [0, 51, 153],
            brush: Brush::Fixed { width: 4. },
            opacity: 128,
            ..preset
        }
    );
    assert_eq!(s.canvas().pen_style(), preset);
    assert_eq!(s.canvas().media(0).unwrap().objects()[0].id(), oid);
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement(),
        Placement::default()
    );
    assert!(s.command(Command::Undo, 40, [400.; 2]));
    assert_eq!(
        s.canvas().strokes()[1].style().brush,
        Brush::Fixed { width: 20. }
    );
}

#[test]
fn last_visible_preview_wins_and_outside_finger_pans_even_with_pen_only() {
    let mut c = Canvas::paged(&[PageSize::new([300.; 2]).unwrap()]).unwrap();
    line(&mut c, [80., 100.], [170., 100.]);
    let mut s = editor(c);
    s.set_input_mode(stonenote_session::InputMode::PenOnly);
    trace(&mut s, &[[120., 100.]]);
    trace(&mut s, &[[120., 100.], [320., 100.], [500., 100.]]);
    assert_eq!(s.canvas().strokes_on(0)[0].origin(), [280., 100.]);
    let state = s.canvas().content_state();
    for (phase, x) in [(Phase::Down, 100.), (Phase::Move, 75.), (Phase::Up, 75.)] {
        input(&mut s, phase, [x, 210.], PointerTool::Finger);
    }
    assert_eq!(s.canvas().view.origin, [25., 0.]);
    assert_eq!(s.selected_elements().len(), 1);
    assert_eq!(s.canvas().content_state(), state);
}

#[test]
fn pen_only_allows_finger_taps_but_not_finger_ink_or_accidental_lassos() {
    let mut s = pair();
    s.set_input_mode(stonenote_session::InputMode::PenOnly);
    s.selection_command(35);
    let tap = |s: &mut Session, p| {
        input(s, Phase::Down, p, PointerTool::Finger);
        input(s, Phase::Up, p, PointerTool::Finger);
    };
    tap(&mut s, [300.; 2]);
    assert!(s.selected_elements().is_empty());
    tap(&mut s, [130., 100.]);
    assert_eq!(s.selected_elements().len(), 1);
    assert_eq!(s.canvas().stroke_count(), 2);
}

#[test]
fn paper_checks_cropped_media_even_when_empty_group_space_overlaps() {
    let mut c = Canvas::paged(&[PageSize::new([200.; 2]).unwrap()]).unwrap();
    let img = Import::new(
        Resource::new(Kind::Image, vec![41]).unwrap(),
        vec![[500.; 2]],
    );
    let mut ids = vec![];
    for x in [10., 170.] {
        let id = c
            .insert_object(
                0,
                img.original.source(0).unwrap(),
                Placement {
                    origin: [x, 80.],
                    crop: Some([[0.; 2], [20.; 2]]),
                    ..Default::default()
                },
            )
            .unwrap();
        ids.push(Element::Object(id));
    }
    assert!(c.edit_elements(0, &ids, ElementEdit::Group));
    let mut s = editor(c);
    s.selection_command(36);
    trace(&mut s, &[[5., 60.], [195., 120.]]);
    assert_eq!(s.selected_elements(), ids);
    trace(&mut s, &[[100., 90.], [100., 210.]]);
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement().origin,
        [10., 80.]
    );
    trace(&mut s, &[[100., 90.], [100., 201.]]);
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement().origin,
        [10., 191.]
    );
}

#[test]
fn top_paper_edge_uses_visible_knob_and_keeps_absolute_angle() {
    let mut c = Canvas::paged(&[PageSize::new([200.; 2]).unwrap()]).unwrap();
    line(&mut c, [60., 16.], [140., 16.]);
    let mut s = editor(c);
    trace(&mut s, &[[100., 16.]]);
    let knob = stonenote_core::rotation_handle(s.handle_frame().unwrap().1)[1];
    assert!(knob[1] > 16.);
    assert_eq!(s.edit_info()[5], 0.);
    trace(&mut s, &[knob, [40., 16.]]);
    assert!((s.edit_info()[5] - 90.).abs() < 1e-8);
}

#[test]
fn clipboard_destinations_are_page_local_and_guarded_against_replacement() {
    let mut c = Canvas::default();
    let a = line(&mut c, [5., 20.], [205., 20.]);
    let mut s = editor(c);
    trace(&mut s, &[[40., 20.]]);
    let state = s.canvas().content_state();
    let (f, guard) = s.copy_selection().unwrap();
    assert_eq!(s.canvas().content_state(), state);
    let stale = s.paste_target([100.; 2], None).unwrap();
    s.selection_command(44);
    assert!(!s.finish_cut(&guard));
    assert_eq!(s.canvas().stroke_count(), 1);
    trace(&mut s, &[[40., 20.]]);
    assert_eq!(s.selected_elements(), [a]);
    let (_, cut) = s.copy_selection().unwrap();
    assert!(s.finish_cut(&cut));
    assert!(s.command(Command::Undo, 5, [300.; 2]));
    assert!(s.canvas().can_redo());
    s.install(&mut Canvas::paged(&[PageSize::new([100.; 2]).unwrap(); 2]).unwrap())
        .unwrap();
    assert!(!s.paste(stale, "a", &f));
    assert!(s.paste_target([100.; 2], Some([20., 110.])).is_none());
    let dest = s.paste_target([100.; 2], Some([40., 180.])).unwrap();
    assert!(s.paste(dest, "a", &f));
    assert!(s.canvas().strokes_on(0).is_empty());
    let pasted = &s.canvas().strokes_on(1)[0];
    assert_eq!(s.selected_elements(), [Element::Ink(pasted.id())]);
    assert_ne!(a, s.selected_elements()[0]);
    assert!((pasted.transform().scale() * 212.6 - 95.).abs() < 1e-5);
    assert!((pasted.origin()[1] - 56.).abs() < 1e-6);
    let (placed, _) = s.copy_selection().unwrap();
    let [lo, hi] = placed.bounds(s.canvas().pressure()).unwrap();
    assert!(lo[0] >= -1e-5 && hi[0] <= 100.);
    assert!((hi[0] - lo[0] - 95.).abs() < 1e-5);
    assert!(s.command(Command::Undo, 6, [100.; 2]));
    assert_eq!(s.canvas().stroke_count(), 0);
    assert!(s.command(Command::Redo, 7, [100.; 2]));
    assert_eq!(s.canvas().stroke_count(), 1);
}
