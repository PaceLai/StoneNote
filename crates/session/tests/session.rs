use stonenote_core::{Canvas, PageSize, Point, StrokeStyle, Tool, storage::recovery};
use stonenote_ink::{Geometry, Pressure};
use stonenote_session::{Command::*, Phase, Pointer, PointerSample, PointerTool, Session};

fn pen(id: u64, phase: Phase, time: u64, pos: Point) -> PointerSample {
    PointerSample {
        pointer: Pointer {
            device: 0,
            id,
            tool: PointerTool::Pen,
        },
        phase,
        time,
        pos,
        pressure: None,
        tilt: None,
        in_contact: matches!(phase, Phase::Down | Phase::Move),
        cancelled: false,
        buttons: Default::default(),
        pan: false,
    }
}

const EXTENT: Point = [640., 480.];
const CENTER: Point = [320., 240.];

fn session() -> Session {
    Session::new(10_000_000.try_into().unwrap())
}

#[test]
fn switching_preserves_independent_views_histories_and_common_tools() {
    let mut s = session();
    assert!(s.document(true).is_none());
    let id = s.pointer(pen(1, Phase::Down, 1, [0.; 2])).unwrap();
    assert!(!s.command(SwitchCanvas, 1, EXTENT));
    s.pointer(pen(1, Phase::Up, 1, [0.; 2]));
    s.zoom(1, [1.; 2], 2.);
    let view = s.canvas().view;
    assert!(s.command(SwitchCanvas, 2, EXTENT));
    let fit = s.canvas().view;
    assert!(s.canvas().layout().is_paged());
    assert_eq!(s.canvas().at(2), fit);
    assert!(fit.zoom < 1.);
    assert!(!s.canvas().can_undo());
    let p = s.pointer(pen(2, Phase::Down, 3, [320., 100.])).unwrap();
    s.pointer(pen(2, Phase::Up, 3, [320., 100.]));
    let style = StrokeStyle {
        rgb: [1, 2, 3],
        ..Default::default()
    };
    s.set_pen_style(style);
    s.set_tool(Tool::AreaEraser { diameter_dip: 20 });
    assert!(s.command(SwitchCanvas, 4, EXTENT));
    assert_eq!(s.canvas().view, view);
    assert_eq!(s.canvas().strokes()[0].id(), id);
    assert_eq!(s.canvas().tool(), Tool::AreaEraser { diameter_dip: 20 });
    assert_eq!(s.canvas().pen_style(), style);
    assert!(s.command(Undo, 5, EXTENT));
    assert!(s.command(SwitchCanvas, 6, EXTENT));
    assert_eq!(s.canvas().view, fit);
    assert_eq!(s.canvas().strokes_on(0)[0].id(), p);
    assert_eq!(s.canvas().strokes_on(0)[0].ticks_per_second(), 10_000_000);
    assert!(!s.canvas().can_redo());
}

#[test]
fn opening_replaces_only_matching_type_and_keeps_shared_tools() {
    let mut s = session();
    s.install(&mut Canvas::paged(&[PageSize::A4; 3]).unwrap())
        .unwrap();
    s.command(SwitchCanvas, 1, EXTENT);
    s.pointer(pen(1, Phase::Down, 1, [5.; 2]));
    let mut next = Canvas::paged(&[PageSize::A4; 2]).unwrap();
    next.set_algorithms(Pressure::Gamma(2.), Geometry::Projected);
    assert!(s.install(&mut next).is_err());
    assert_eq!(s.document(true).unwrap().layout().page_count(), 3);
    s.pointer(pen(1, Phase::Up, 1, [5.; 2]));
    s.set_tool(Tool::AreaEraser { diameter_dip: 10 });
    s.install(&mut next).unwrap();
    assert_eq!(s.canvas().layout().page_count(), 2);
    assert_eq!(s.canvas().tool(), Tool::AreaEraser { diameter_dip: 10 });
    assert_eq!(s.cursor(), None);
    assert!(s.command(SwitchCanvas, 2, EXTENT));
    assert_eq!(s.canvas().stroke_count(), 1);
    assert!(s.canvas().is_modified() && s.canvas().can_undo());
    assert_eq!(s.canvas().pressure(), Pressure::Linear);
    assert!(s.command(SwitchCanvas, 3, EXTENT));
    assert_eq!(
        (s.canvas().pressure(), s.canvas().geometry()),
        (Pressure::Gamma(2.), Geometry::Projected)
    );
    s.install(&mut Canvas::paged(&[PageSize::A4]).unwrap())
        .unwrap();
    assert_eq!(s.canvas().layout().page_count(), 1);
    assert!(s.document(false).unwrap().can_undo());
}

#[test]
fn opening_on_another_clock_preserves_old_ticks_and_unclamped_pressure() {
    let mut s = session();
    s.pointer(pen(1, Phase::Down, 100, [4.25, 8.5]));
    s.pointer(PointerSample {
        pressure: Some(1.125),
        ..pen(1, Phase::Move, 101, [4.25, 8.5])
    });
    s.pointer(pen(1, Phase::Up, 102, [4.25, 8.5]));
    let bytes = s.snapshot(false).unwrap().encode().unwrap();
    let mut other = Session::new(1_000_000_000.try_into().unwrap());
    other.install(&mut Canvas::decode(&bytes).unwrap()).unwrap();
    other.pointer(PointerSample {
        pressure: Some(0.25),
        ..pen(1, Phase::Down, 50, CENTER)
    });
    other.pointer(pen(1, Phase::Up, 51, CENTER));
    let ink = other.canvas().strokes();
    assert_eq!(ink[0].ticks_per_second(), 10_000_000);
    assert_eq!(ink[0].samples()[0].pressure, None);
    assert_eq!(ink[0].samples()[1].pressure, Some(1.125));
    assert_eq!(ink[0].samples()[1].pos, [4.25, 8.5]);
    assert_eq!(ink[0].samples()[1].time, 101);
    assert_eq!(ink[1].ticks_per_second(), 1_000_000_000);
    assert_eq!(ink[1].samples()[0].time, 50);
}

#[test]
fn detached_writes_follow_document_and_install_resets_only_its_journal() {
    let mut s = session();
    s.pointer(pen(1, Phase::Down, 1, CENTER));
    s.pointer(pen(1, Phase::Up, 1, CENTER));
    let save = s.snapshot(false).unwrap();
    let batch = s.capture_recovery(false).unwrap();
    s.command(SwitchCanvas, 2, EXTENT);
    s.pointer(pen(1, Phase::Down, 3, CENTER));
    s.pointer(pen(1, Phase::Up, 3, CENTER));
    let path = std::env::temp_dir().join(format!("stonenote-session-{}.snr", std::process::id()));
    let cursor = batch.write(&path).unwrap();
    s.finish_recovery(false, Some(cursor));
    s.mark_saved(false, save.point());
    assert!(s.canvas().is_modified());
    assert!(!s.document(false).unwrap().is_modified());
    assert!(s.capture_recovery(false).is_none());
    s.install(&mut Canvas::paged(&[PageSize::A4]).unwrap())
        .unwrap();
    assert!(s.capture_recovery(false).is_none());
    s.command(SwitchCanvas, 4, EXTENT);
    s.pointer(pen(2, Phase::Down, 5, CENTER));
    s.pointer(pen(2, Phase::Up, 5, CENTER));
    let cursor = s.capture_recovery(false).unwrap().write(&path).unwrap();
    s.finish_recovery(false, Some(cursor));
    let recovered = recovery::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(recovered.canvas.stroke_count(), 2);
    assert!(s.capture_recovery(false).is_none());
    let bytes = s.snapshot(false).unwrap().encode().unwrap();
    s.install(&mut Canvas::decode(&bytes).unwrap()).unwrap();
    assert!(s.capture_recovery(false).is_some());
}

#[test]
fn cancelled_input_cannot_join_next_stroke_and_overlay_redraws_on_demand() {
    let mut s = session();
    assert!(s.needs_redraw());
    s.presented();
    s.hover(Some(CENTER));
    assert!(!s.needs_redraw());
    s.pointer(pen(1, Phase::Down, 1, CENTER));
    s.cancel();
    s.pointer(pen(1, Phase::Down, 2, [1.; 2]));
    s.pointer(pen(1, Phase::Up, 2, [1.; 2]));
    assert_eq!(s.canvas().stroke_count(), 2);
    s.set_tool(Tool::StrokeEraser { diameter_dip: 10 });
    assert_eq!(s.cursor(), None);
    s.presented();
    s.hover(Some(CENTER));
    assert!(s.needs_redraw());
    s.presented();
    s.hover(Some(CENTER));
    assert!(!s.needs_redraw());
    s.cancel();
    assert_eq!(s.cursor(), None);
    assert!(s.needs_redraw());
    assert_eq!(s.canvas().stroke_count(), 2);
}

#[test]
fn page_history_refocuses_and_resets_previous_zoom_anchor() {
    let mut s = session();
    s.command(SwitchCanvas, 1, EXTENT);
    s.pointer(pen(1, Phase::Hover, 1, [20.; 2]));
    assert!(s.command(InsertPage(1, PageSize::A4), 2, EXTENT));
    let focused = |s: &Session| {
        s.canvas()
            .layout()
            .nearest(s.canvas().view.world(CENTER)[1])
    };
    assert_eq!(focused(&s), 1);
    let world = s.canvas().view.world(CENTER);
    s.zoom_at_pointer(3, CENTER, 1.);
    assert_eq!(s.canvas().view.world(CENTER), world);
    assert!(s.command(Undo, 4, EXTENT));
    assert_eq!(focused(&s), 0);
    assert!(s.command(Redo, 5, EXTENT));
    assert_eq!(focused(&s), 1);
    assert_eq!(s.canvas().at(5), s.canvas().view);
}
