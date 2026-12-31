use stonenote_core::Tool;
use stonenote_session::{Command, Phase::*, Pointer, PointerSample, PointerTool, Session};

const PEN: Pointer = Pointer {
    device: 3,
    id: 7,
    tool: PointerTool::Pen,
};
const MOUSE: Pointer = Pointer {
    device: 0,
    id: 0,
    tool: PointerTool::Mouse,
};

fn editor() -> Session {
    Session::new(1_000_000_000.try_into().unwrap())
}

const FINGER: Pointer = Pointer {
    device: 10,
    id: 7,
    tool: PointerTool::Finger,
};

fn touch(s: &mut Session, phase: stonenote_session::Phase, id: u64, x: f64, xs: &[f64]) {
    let points: Vec<_> = xs.iter().map(|&x| [x, 0.]).collect();
    s.touch(stonenote_session::TouchFrame {
        sample: sample(Pointer { id, ..FINGER }, phase, x),
        history: &[],
        contacts: &points,
        slop: 4.,
        pixel: 0.5,
    });
}

#[test]
fn pinch_suppresses_pending_tap_and_rebases_on_lift_of_first_finger() {
    let mut s = editor();
    s.set_input_mode(stonenote_session::InputMode::PenAndFinger);
    touch(&mut s, Down, 7, 10., &[10.]);
    touch(&mut s, Move, 7, 11., &[11.]);
    touch(&mut s, Down, 9, 31., &[11., 31.]);
    touch(&mut s, Move, 7, 6., &[6., 46.]);
    assert_eq!(s.canvas().view.zoom, 2.);
    assert_eq!(s.canvas().view.world([26., 0.]), [21., 0.]);
    touch(&mut s, Up, 7, 6., &[46.]);
    touch(&mut s, Move, 9, 56., &[56.]);
    touch(&mut s, Up, 9, 56., &[]);
    assert_eq!(s.canvas().view.world([36., 0.]), [21., 0.]);
    assert!(!s.canvas().can_undo());
    touch(&mut s, Down, 7, 36., &[36.]);
    assert!(!s.canvas().has_contact());
    touch(&mut s, Up, 7, 37., &[]);
    assert_eq!(s.canvas().strokes()[0].point_count(), 1);
    assert!(!s.canvas().has_contact());
}

#[test]
fn pinch_preserves_finger_ink_and_remaining_finger_only_pans() {
    let mut s = editor();
    s.set_input_mode(stonenote_session::InputMode::PenAndFinger);
    touch(&mut s, Down, 7, 10., &[10.]);
    touch(&mut s, Move, 7, 14., &[14.]);
    assert!(s.canvas().has_contact());
    touch(&mut s, Down, 9, 24., &[14., 24.]);
    assert!(!s.canvas().has_contact());
    touch(&mut s, Up, 9, 24., &[14.]);
    touch(&mut s, Move, 7, 26., &[26.]);
    touch(&mut s, Up, 7, 26., &[]);
    assert_eq!(s.canvas().view.origin, [-12., 0.]);
    assert_eq!(s.canvas().stroke_count(), 1);
    assert_eq!(s.canvas().strokes()[0].point_count(), 2);
    assert!(s.command(Command::Undo, 125, [100.; 2]));
    assert_eq!(s.canvas().stroke_count(), 0);
}

#[test]
fn pen_only_allows_selection_but_pinch_abandons_the_drag() {
    let mut s = editor();
    s.set_input_mode(stonenote_session::InputMode::PenOnly);
    s.pointer(sample(PEN, Down, 10.));
    s.pointer(sample(PEN, Move, 150.));
    s.pointer(sample(PEN, Up, 150.));
    let original = s.canvas().content_state();
    s.selection_command(35);
    touch(&mut s, Down, 7, 80., &[80.]);
    touch(&mut s, Up, 7, 80., &[]);
    assert_eq!(s.selected_elements().len(), 1);
    touch(&mut s, Down, 7, 80., &[80.]);
    touch(&mut s, Move, 7, 100., &[100.]);
    assert!(s.element_preview().is_some());
    touch(&mut s, Down, 9, 140., &[100., 140.]);
    assert!(s.element_preview().is_none());
    touch(&mut s, Up, 9, 140., &[100.]);
    touch(&mut s, Up, 7, 100., &[]);
    assert_eq!(s.canvas().content_state(), original);
    assert_eq!(s.selected_elements().len(), 1);
}

#[test]
fn pen_takeover_discards_pending_finger_and_ignores_touch_until_fresh_down() {
    let mut s = editor();
    s.set_input_mode(stonenote_session::InputMode::PenAndFinger);
    touch(&mut s, Down, 7, 1., &[1.]);
    s.pointer(sample(PEN, Down, 30.));
    s.touch(stonenote_session::TouchFrame {
        sample: sample(
            Pointer {
                tool: PointerTool::Finger,
                ..PEN
            },
            Cancel,
            30.,
        ),
        contacts: &[],
        history: &[],
        slop: 0.,
        pixel: 1.,
    });
    assert!(s.canvas().has_contact());
    touch(&mut s, Down, 9, 20., &[20.]);
    touch(&mut s, Move, 9, 50., &[50.]);
    s.pointer(sample(PEN, Up, 30.));
    touch(&mut s, Move, 7, 60., &[60.]);
    touch(&mut s, Up, 7, 60., &[]);
    touch(&mut s, Up, 9, 50., &[]);
    assert_eq!(s.canvas().stroke_count(), 1);
    assert_eq!(s.canvas().strokes()[0].samples()[0].pos, [30., 0.]);
    assert_eq!(s.canvas().view.origin, [0.; 2]);
}

#[test]
fn pending_touch_ends_on_cancel_mode_change_or_document_replacement() {
    use stonenote_session::InputMode::*;
    let mut s = editor();
    s.set_input_mode(PenAndFinger);
    for case in 0..5 {
        touch(&mut s, Down, 7, 1., &[1.]);
        match case {
            0 => s.cancel_device(FINGER.device),
            1 => s.cancel(),
            2 => touch(&mut s, Cancel, 7, 1., &[]),
            3 => {
                s.set_input_mode(PenOnly);
                s.set_input_mode(PenAndFinger);
            }
            _ => {
                s.install(&mut Default::default()).unwrap();
            }
        }
        touch(&mut s, Up, 7, 1., &[]);
        assert!(!s.canvas().can_undo());
    }
    touch(&mut s, Down, 7, 1., &[1.]);
    s.cancel_device(PEN.device);
    touch(&mut s, Up, 7, 1., &[]);
    assert_eq!(s.canvas().stroke_count(), 1);
}

#[test]
fn navigation_rebases_after_third_contact_and_ignores_tiny_spans() {
    let mut s = editor();
    s.set_input_mode(stonenote_session::InputMode::PenOnly);
    touch(&mut s, Down, 7, 1., &[1.]);
    touch(&mut s, Move, 7, 6., &[6.]);
    touch(&mut s, Down, 8, 6.25, &[6., 6.25]);
    touch(&mut s, Move, 7, 5., &[5., 7.25]);
    touch(&mut s, Down, 9, 100., &[5., 7.25, 100.]);
    touch(&mut s, Up, 7, 5., &[7.25, 100.]);
    touch(&mut s, Move, 8, 10.25, &[10.25, 103.]);
    assert_eq!(s.canvas().view.origin, [-8., 0.]);
    assert_eq!(s.canvas().view.zoom, 1.);
    assert!(!s.canvas().can_undo());
}

#[test]
fn moving_pinch_centroid_preserves_world_point_and_view_history() {
    let mut s = editor();
    s.navigate(10, [10., 20.], [30., 18.], 1.);
    s.navigate(20, [30., 18.], [45., 40.], 2.);
    assert_eq!(s.canvas().view.world([45., 40.]), [10., 20.]);
    assert_eq!(s.canvas().view.zoom, 2.);
    assert_eq!(s.canvas().at(15).world([30., 18.]), [10., 20.]);
    s.navigate(30, [45., 40.], [0., 0.], 100.);
    assert_eq!(s.canvas().view.world([0., 0.]), [10., 20.]);
    assert_eq!(s.canvas().view.zoom, 64.);
    assert!(!s.canvas().can_undo());
}

#[test]
fn pen_wins_over_touch_and_navigation_cannot_restart_finger_ink() {
    use stonenote_session::InputMode;
    let mut s = editor();
    s.set_input_mode(InputMode::PenAndFinger);
    s.pointer(sample(FINGER, Down, 1.));
    s.pointer(sample(PEN, Down, 2.));
    s.pointer(sample(FINGER, Down, 7.));
    s.navigate(123, [0.; 2], [100.; 2], 3.);
    s.pointer(sample(FINGER, Up, 10.));
    s.pointer(sample(PEN, Move, 3.));
    s.pointer(sample(PEN, Up, 4.));
    assert_eq!(s.canvas().stroke_count(), 2);
    assert_eq!(s.canvas().strokes()[1].point_count(), 2);
    assert_eq!(s.canvas().view.zoom, 1.);
    s.pointer(sample(FINGER, Down, 8.));
    s.navigate(124, [1.; 2], [1.; 2], 1.);
    s.pointer(sample(FINGER, Move, 10.));
    assert!(!s.canvas().has_contact());
    assert_eq!(s.canvas().strokes()[2].point_count(), 1);
    s.set_input_mode(InputMode::PenOnly);
    s.pointer(sample(FINGER, Down, 10.));
    assert_eq!(s.canvas().stroke_count(), 3);
}

fn sample(pointer: Pointer, phase: stonenote_session::Phase, x: f64) -> PointerSample {
    PointerSample {
        pointer,
        phase,
        time: 123,
        pos: [x, 0.],
        pressure: Some(0.),
        tilt: None,
        in_contact: matches!(phase, Down | Move | Update),
        cancelled: false,
        buttons: Default::default(),
        pan: false,
    }
}

#[test]
fn pressure_filter_latches_across_gaps_and_undo_groups_the_contact() {
    let mut s = editor();
    assert!(s.set_pressure_filter(150, true));
    assert!(!s.set_pressure_filter(501, false));
    let at = |phase, x, p| PointerSample {
        pressure: Some(p),
        ..sample(PEN, phase, x)
    };
    assert!(s.pointer(at(Down, 0., 0.15)).is_none());
    assert!(s.pointer(at(Move, 1., f64::from(0.15_f32))).is_none());
    assert!(s.canvas().has_contact());
    assert_eq!(s.canvas().writing_page(), None);
    assert!(!s.canvas().is_modified());
    let original = s.canvas().pen_style();
    s.set_pen_style(stonenote_core::StrokeStyle {
        rgb: [255; 3],
        ..original
    });
    assert!(s.set_pressure_filter(0, false));
    let first = s.pointer(at(Move, 10., 0.575)).unwrap();
    assert_eq!(s.canvas().writing_page(), Some(0));
    assert_eq!(s.pointer(at(Move, 30., 1.)), Some(first));
    assert!(s.pointer(at(Move, 50., 0.1)).is_none());
    assert_eq!(s.canvas().writing_page(), None);
    assert!(s.canvas().has_contact());
    let second = s.pointer(at(Move, 70., 0.575)).unwrap();
    assert_ne!(first, second);
    s.pointer(at(Move, 90., 0.));
    s.pointer(at(Up, 100., 1.));
    let ink = s.canvas().strokes();
    assert_eq!(ink.len(), 2);
    assert!(ink.iter().all(|stroke| stroke.style() == original));
    assert_eq!(ink[0].samples().len(), 2);
    assert_eq!(ink[0].samples()[0].pos, [10., 0.]);
    assert!((ink[0].samples()[0].pressure.unwrap() - 0.5).abs() < 1e-12);
    assert_eq!(ink[0].samples()[1].pressure, Some(1.));
    assert_eq!(ink[1].point_count(), 1);
    assert!(s.command(Command::Undo, 124, [200.; 2]));
    assert_eq!(s.canvas().stroke_count(), 0);
    assert!(s.set_pressure_filter(500, false));
    s.pointer(at(Down, 1., 0.1));
    s.pointer(at(Move, 2., 0.5));
    s.pointer(at(Up, 3., 0.));
    assert!(!s.canvas().is_modified() && !s.canvas().can_undo());
    assert!(s.command(Command::Redo, 125, [200.; 2]));
    assert_eq!(s.canvas().strokes()[1].id(), second);
    // A zero-pressure eraser still works. The gap contains no hittable line.
    s.set_tool(Tool::StrokeEraser { diameter_dip: 2 });
    for x in [50., 70.] {
        s.pointer(sample(PEN, Down, x));
        s.pointer(sample(PEN, Up, x));
        assert_eq!(s.canvas().stroke_count(), if x == 50. { 2 } else { 1 });
    }
    assert!(s.command(Command::Undo, 126, [200.; 2]));
    assert_eq!(s.canvas().stroke_count(), 2);
    s.set_tool(Tool::AreaEraser { diameter_dip: 2 });
    s.pointer(sample(PEN, Down, 20.));
    s.pointer(sample(PEN, Up, 20.));
    assert_eq!(s.canvas().stroke_count(), 3);
    assert!(s.command(Command::Undo, 127, [200.; 2]));
    assert_eq!(s.canvas().strokes()[0].id(), first);
}

#[test]
fn pressure_filter_bypasses_other_tools_missing_pressure_and_zero_threshold() {
    let mut s = editor();
    assert!(s.set_pressure_filter(150, false));
    s.pointer(PointerSample {
        pressure: Some(0.2),
        ..sample(PEN, Down, 0.)
    });
    s.pointer(sample(PEN, Move, 1.));
    s.pointer(sample(PEN, Cancel, 2.));
    assert_eq!(s.canvas().strokes()[0].samples()[0].pressure, Some(0.2));
    s.pointer(PointerSample {
        pressure: None,
        ..sample(PEN, Down, 2.)
    });
    s.pointer(sample(PEN, Up, 2.));
    assert_eq!(s.canvas().strokes()[1].samples()[0].pressure, None);
    s.pointer(sample(MOUSE, Down, 3.));
    s.pointer(sample(MOUSE, Up, 3.));
    s.set_input_mode(stonenote_session::InputMode::PenAndFinger);
    s.pointer(sample(FINGER, Down, 4.));
    s.pointer(sample(FINGER, Up, 4.));
    let original = s.canvas().pen_style();
    s.set_pen_style(stonenote_core::StrokeStyle {
        brush: stonenote_ink::Brush::Fixed { width: 3. },
        ..original
    });
    s.pointer(sample(PEN, Down, 5.));
    s.pointer(sample(PEN, Up, 5.));
    s.set_pen_style(original);
    assert!(s.set_pressure_filter(0, true));
    s.pointer(sample(PEN, Down, 6.));
    s.pointer(sample(PEN, Up, 6.));
    assert_eq!(s.canvas().stroke_count(), 6);
}

#[test]
fn zero_pressure_is_contact_but_lift_only_updates_position() {
    let mut s = editor();
    s.pointer(sample(PEN, Down, 0.25));
    s.pointer(sample(PEN, Move, 1.75));
    s.pointer(PointerSample {
        pressure: Some(1.2),
        ..sample(PEN, Up, 8.)
    });
    assert_eq!(s.cursor(), Some([8., 0.]));
    assert!(!s.canvas().has_contact());
    let samples = s.canvas().strokes()[0].samples();
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[1].pressure, Some(0.));
    assert_eq!(samples[1].pos, [1.75, 0.]);
    s.pointer(sample(PEN, Move, 9.));
    assert_eq!(s.canvas().stroke_count(), 1);
}

#[test]
fn cancelled_contact_preserves_ink_and_reused_ids_start_fresh() {
    let mut s = editor();
    s.pointer(sample(PEN, Down, 1.));
    s.pointer(PointerSample {
        cancelled: true,
        ..sample(PEN, Move, 2.)
    });
    assert_eq!(s.cursor(), None);
    assert!(!s.canvas().has_contact());
    s.pointer(sample(PEN, Move, 3.));
    s.pointer(sample(PEN, Down, 4.));
    s.pointer(sample(PEN, Down, 5.));
    s.pointer(sample(PEN, Cancel, 6.));
    let ink = s.canvas().strokes();
    assert_eq!(ink.len(), 3);
    for (stroke, x) in ink.iter().zip([1., 4., 5.]) {
        assert_eq!(stroke.samples().len(), 1);
        assert_eq!(stroke.samples()[0].pos, [x, 0.]);
    }
}

#[test]
fn unrelated_palm_and_device_cannot_finish_a_pen() {
    let mut s = editor();
    let finger = Pointer {
        tool: PointerTool::Finger,
        ..PEN
    };
    let other = Pointer { device: 4, ..PEN };
    let id = s.pointer(sample(PEN, Down, 1.)).unwrap();
    s.pointer(sample(finger, Down, 10.));
    s.pointer(PointerSample {
        cancelled: true,
        ..sample(finger, Up, 15.)
    });
    s.pointer(sample(other, Up, 20.));
    s.cancel_device(other.device);
    assert_eq!(s.pointer(sample(PEN, Move, 2.)), Some(id));
    s.cancel_device(PEN.device);
    assert!(!s.canvas().has_contact());
    assert_eq!(s.canvas().strokes()[0].samples().len(), 2);
}

#[test]
fn pen_only_mode_ignores_other_tools_without_interrupting_the_pen() {
    let mut s = Session::with_input(1.try_into().unwrap(), stonenote_session::InputMode::PenOnly);
    let id = s.pointer(sample(PEN, Down, 10.)).unwrap();
    for tool in [
        PointerTool::Mouse,
        PointerTool::Finger,
        PointerTool::Eraser,
        PointerTool::Unknown,
    ] {
        let other = Pointer { tool, ..PEN };
        assert!(s.pointer(sample(other, Down, 100.)).is_none());
        s.pointer(sample(other, Up, 200.));
    }
    assert_eq!(s.pointer(sample(PEN, Move, 20.)), Some(id));
    assert_eq!(s.canvas().stroke_count(), 1);
}

#[test]
fn only_mouse_eraser_sweeps_the_coalesced_release() {
    let mut s = editor();
    s.pointer(sample(MOUSE, Down, 50.));
    s.pointer(sample(MOUSE, Up, 90.));
    assert_eq!(s.canvas().strokes()[0].samples().len(), 1);
    s.set_tool(Tool::StrokeEraser { diameter_dip: 10 });
    for pointer in [PEN, MOUSE] {
        s.pointer(sample(pointer, Down, 0.));
        s.pointer(sample(pointer, Up, 100.));
        assert_eq!(s.canvas().stroke_count(), usize::from(pointer == PEN));
        assert!(!s.canvas().has_contact());
    }
    assert!(s.command(Command::Undo, 5, [640., 480.]));
    assert_eq!(s.canvas().stroke_count(), 1);
}

#[test]
fn raw_state_report_can_enter_in_contact_and_end_on_hover() {
    let mut s = editor();
    s.pointer(sample(PEN, Update, 5.));
    s.pointer(PointerSample {
        in_contact: false,
        ..sample(PEN, Update, 7.)
    });
    assert!(!s.canvas().has_contact());
    assert_eq!(s.cursor(), Some([7., 0.]));
    assert_eq!(s.canvas().strokes()[0].samples().len(), 1);
}

#[test]
fn panning_never_writes_and_edit_suppression_lasts_until_lift() {
    let mut s = editor();
    for (phase, x) in [(Down, 2.), (Move, 12.), (Up, 30.)] {
        s.pointer(PointerSample {
            pan: true,
            ..sample(MOUSE, phase, x)
        });
    }
    assert_eq!(s.canvas().view.origin, [-10., 0.]);
    assert_eq!(s.canvas().stroke_count(), 0);
    s.pointer(sample(PEN, Down, 20.));
    assert!(s.command(Command::Undo, 123, [640., 480.]));
    s.pointer(sample(PEN, Move, 30.));
    s.pointer(sample(PEN, Up, 40.));
    assert!(s.canvas().can_redo());
    assert_eq!(s.canvas().stroke_count(), 0);
    assert!(s.pointer(sample(PEN, Down, 50.)).is_some());
}

#[test]
fn motion_and_state_reports_replay_to_the_same_document() {
    let replay = |phase| {
        let mut s = editor();
        for i in 0..100 {
            let x = f64::from(i);
            s.pointer(sample(PEN, Down, x));
            s.pointer(PointerSample {
                time: 124,
                pressure: Some(1.25),
                ..sample(PEN, phase, x + 0.5)
            });
            s.pointer(sample(PEN, Up, x + 5.));
        }
        s.snapshot(false).unwrap().encode().unwrap()
    };
    assert_eq!(replay(Move), replay(Update));
}

#[test]
fn primary_uses_last_eraser_and_restores_selection_on_lift_and_cancel() {
    let mut s = editor();
    let preset = Tool::StrokeEraser { diameter_dip: 14 };
    s.set_tool(preset);
    s.set_tool(Tool::Pen);
    for x in [20., 60.] {
        s.pointer(sample(PEN, Down, x));
        s.pointer(sample(PEN, Up, x));
    }
    let mut down = sample(PEN, Down, 20.);
    down.buttons.primary = true;
    s.pointer(down);
    assert_eq!(s.canvas().tool(), Tool::Pen);
    assert_eq!(s.canvas().effective_tool(), preset);
    assert_eq!(s.canvas().writing_page(), None);
    s.pointer(sample(PEN, Move, 60.));
    s.presented();
    s.pointer(sample(PEN, Up, 60.));
    assert!(s.needs_redraw());
    assert_eq!(s.canvas().effective_tool(), Tool::Pen);
    assert_eq!(s.canvas().stroke_count(), 0);
    assert!(s.command(Command::Undo, 124, [640., 480.]));
    assert_eq!(s.canvas().stroke_count(), 2);
    s.pointer(down);
    s.cancel_device(PEN.device);
    assert_eq!(s.canvas().effective_tool(), Tool::Pen);
    assert!(!s.canvas().has_contact());
    assert!(s.pointer(sample(PEN, Down, 100.)).is_some());
}

#[test]
fn side_buttons_are_latched_and_never_inferred_from_pressure() {
    let mut s = editor();
    let mut down = sample(PEN, Down, 0.);
    down.buttons.secondary = true;
    let id = s.pointer(down).unwrap();
    let mut moved = sample(PEN, Update, 20.);
    moved.buttons.primary = true;
    assert_eq!(s.pointer(moved), Some(id));
    s.pointer(sample(PEN, Up, 22.));
    assert_eq!(s.canvas().stroke_count(), 1);
    assert_eq!(s.canvas().view.origin, [0., 0.]);
}

#[test]
fn eraser_tip_pan_survives_tool_change_and_blocks_fingers_until_lift() {
    use stonenote_session::{InputMode, PenBindings};
    let mut s = editor();
    s.set_pen_bindings(PenBindings {
        eraser_tip_pans: true,
        secondary_pans: true,
    });
    s.set_input_mode(InputMode::PenAndFinger);
    let tip = Pointer {
        tool: PointerTool::Eraser,
        ..PEN
    };
    s.pointer(sample(tip, Down, 10.));
    s.pointer(sample(FINGER, Down, 70.));
    s.navigate(123, [0.; 2], [100.; 2], 2.);
    s.pointer(sample(PEN, Move, 30.));
    s.pointer(sample(PEN, Up, 90.));
    assert_eq!(s.canvas().view.origin, [-20., 0.]);
    assert!(!s.canvas().has_contact());
    assert!(!s.canvas().can_undo());
    assert!(!s.canvas().is_modified());
    s.pointer(sample(tip, Down, 10.));
    s.pointer(sample(PEN, Cancel, 11.));
    assert!(!s.canvas().has_contact());
    assert!(s.pointer(sample(PEN, Down, 35.)).is_some());
}

#[test]
fn pointer_widths_follow_zoom_and_latched_style_until_lift() {
    use stonenote_core::StrokeStyle;
    use stonenote_ink::{Brush, Pressure};
    use stonenote_session::PointerAppearance::Pen;
    let mut s = editor();
    s.set_appearance(Pressure::Linear, s.canvas().geometry(), 1.);
    s.zoom(1, [0., 0.], 2.);
    s.set_pen_style(StrokeStyle {
        brush: Brush::PressurePen { min: 2., max: 10. },
        rgb: [30, 80, 200],
        opacity: 120,
        ..Default::default()
    });
    let pen = |writing_dip| Pen {
        min_dip: 4.,
        max_dip: 20.,
        writing_dip,
        rgb: [30, 80, 200],
        opacity: 120,
    };
    assert_eq!(s.pointer_appearance(), pen(None));
    s.pointer(sample(PEN, Down, 1.));
    assert_eq!(s.pointer_appearance(), pen(Some(4.)));
    s.set_pen_style(StrokeStyle {
        brush: Brush::Fixed { width: 3. },
        rgb: [255, 0, 0],
        ..Default::default()
    });
    s.pointer(PointerSample {
        pressure: Some(0.5),
        ..sample(PEN, Move, 2.)
    });
    assert_eq!(s.pointer_appearance(), pen(Some(12.)));
    s.pointer(sample(PEN, Up, 3.));
    assert_eq!(
        s.pointer_appearance(),
        Pen {
            min_dip: 6.,
            max_dip: 6.,
            writing_dip: None,
            rgb: [255, 0, 0],
            opacity: 255
        }
    );
}

#[test]
fn pointer_appearance_resolves_pan_selection_and_temporary_eraser() {
    use stonenote_session::PointerAppearance as A;
    let mut s = editor();
    s.pointer(PointerSample {
        pan: true,
        ..sample(MOUSE, Down, 0.)
    });
    assert_eq!(s.pointer_appearance(), A::Pan);
    s.cancel();
    s.set_selecting(true);
    assert_eq!(s.pointer_appearance(), A::Default);
    let tool = Tool::AreaEraser { diameter_dip: 20 };
    s.set_eraser_preset(tool);
    let mut down = sample(PEN, Down, 1.);
    down.buttons.primary = true;
    s.pointer(down);
    assert_eq!(
        s.pointer_appearance(),
        A::Eraser {
            tool,
            erasing: true
        }
    );
    s.cancel();
    assert_eq!(s.pointer_appearance(), A::Default);
    s.set_tool(tool);
    assert_eq!(
        s.pointer_appearance(),
        A::Eraser {
            tool,
            erasing: false
        }
    );
}
