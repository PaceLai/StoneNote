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
