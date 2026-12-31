use stonenote_core::{
    PageSize,
    paper::{PaperPreset, PaperScope::*},
};
use stonenote_session::{Command, Session};

#[test]
fn picker_target_is_bound_to_the_original_layout_and_redraws_only_on_change() {
    let mut s = Session::new(1000.try_into().unwrap());
    let extent = [800., 600.];
    let grid = PaperPreset::Grid.style();
    assert!(s.paper_target(AllOrdinary).is_none());
    assert!(s.paper_target(NewPages).is_none());
    assert!(s.paper_target(Page(1)).is_none());
    let infinite = s.paper_target(Page(0)).unwrap();
    assert!(s.command(Command::SwitchCanvas, 1, extent));
    s.presented();
    assert!(!s.set_paper_style(infinite, grid));
    assert!(!s.needs_redraw());
    let target = s.paper_target(Page(0)).unwrap();
    let view = s.canvas().view;
    assert!(s.set_paper_style(target, grid) && s.needs_redraw());
    s.presented();
    assert!(!s.set_paper_style(target, grid) && !s.needs_redraw());
    assert!(s.command(Command::Undo, 2, extent));
    assert_eq!(s.canvas().view, view);
    assert!(s.command(Command::InsertPage(0, PageSize::A4), 3, extent));
    s.presented();
    assert!(!s.set_paper_style(target, grid) && !s.needs_redraw());
    assert!(s.set_paper_style(s.paper_target(AllOrdinary).unwrap(), grid));
    assert_eq!(s.canvas().paper_style(0), Some(grid));
    assert_eq!(s.canvas().paper_style(1), Some(grid));
}

#[test]
fn draft_is_display_only_and_closed_picker_cannot_submit_again() {
    let mut s = Session::new(1000.try_into().unwrap());
    let e = [800., 600.];
    let mut v = [0.; 16];
    let blank = s.snapshot(false).unwrap().encode().unwrap();
    assert!(s.paper_panel(0, 0, &mut v, 1, e));
    assert!(s.paper_panel(15, 0, &mut v, 1, e));
    assert!(s.paper_panel(31, 0, &mut v, 1, e));
    assert!(s.paper_panel(1, 0, &mut v, 1, e));
    assert!(v[14] < 3.);
    assert_ne!(s.canvas().paper_style(0), s.canvas().displayed_paper(0));
    assert_eq!(s.snapshot(false).unwrap().encode().unwrap(), blank);
    assert!(!s.canvas().is_modified() && !s.canvas().can_undo());
    assert!(!s.command(Command::SwitchCanvas, 1, e));
    assert!(s.paper_panel(3, 0, &mut v, 1, e));
    let mut old = v;
    assert_eq!(s.canvas().paper_style(0), s.canvas().displayed_paper(0));
    assert!(s.paper_panel(0, 0, &mut v, 1, e));
    assert!(!s.paper_panel(2, 0, &mut old, 1, e));
    assert!(s.paper_panel(16, 0, &mut v, 1, e));
    assert!(s.paper_panel(2, 0, &mut v, 1, e));
    assert!(s.command(Command::Undo, 2, e));
    assert!(s.paper_panel(0, 0, &mut v, 3, e));
    assert!(s.paper_panel(11, 0, &mut v, 3, e));
    assert!(!s.paper_panel(2, 0, &mut v, 3, e));
    assert!(s.paper_panel(3, 0, &mut v, 3, e));
    assert!(s.canvas().can_redo());
}

#[test]
fn template_orientation_default_and_insert_are_independent_of_existing_sheets() {
    let mut s = Session::new(1000.try_into().unwrap());
    let e = [800., 600.];
    let mut v = [0.; 16];
    assert!(s.paper_panel(15, 0, &mut v, 1, e));
    assert!(s.paper_panel(5, 0, &mut v, 1, e));
    assert!(!s.canvas().is_modified());
    assert_eq!(s.canvas().paper_style(0), Some(PaperPreset::Grid.style()));
    assert!(s.paper_panel(17, 0, &mut v, 1, e));
    v[11..13].copy_from_slice(&[297., 210.]);
    assert!(s.paper_panel(6, 0, &mut v, 1, e));
    assert!(s.command(Command::SwitchCanvas, 2, e));
    assert!(!s.canvas().can_undo() && !s.canvas().is_modified());
    assert_eq!(
        s.canvas().new_page_style(),
        Some(PaperPreset::Cornell.style())
    );
    assert!(s.paper_panel(0, 0, &mut v, 3, e));
    assert!((v[11] - 297.).abs() < 1e-8);
    assert!(s.paper_panel(16, 0, &mut v, 3, e));
    v[11..13].copy_from_slice(&[140., 220.]);
    assert!(s.paper_panel(4, 0, &mut v, 3, e));
    assert_eq!(s.canvas().paper_style(1), Some(PaperPreset::Dotted.style()));
    assert_eq!(
        s.canvas().layout().page(1).unwrap().size,
        PageSize::from_mm([140., 220.]).unwrap().dimensions()
    );
    assert!(s.command(Command::Undo, 4, e));
    assert!(!s.canvas().can_undo());
    assert!(s.paper_panel(0, 0, &mut v, 5, e));
    assert!(s.paper_panel(16, 0, &mut v, 5, e));
    assert!(s.paper_panel(1, 2, &mut v, 5, e));
    assert!(s.paper_panel(2, 2, &mut v, 5, e));
    assert_eq!(
        s.canvas().paper_style(0),
        Some(PaperPreset::Cornell.style())
    );
    assert_eq!(
        s.canvas().new_page_style(),
        Some(PaperPreset::Dotted.style())
    );
}

#[test]
fn preview_pan_freezes_edit_target_and_never_inks() {
    use stonenote_session::{Phase, Pointer, PointerSample, PointerTool};
    let mut s = Session::new(1000.try_into().unwrap());
    let e = [800., 600.];
    assert!(s.command(Command::SwitchCanvas, 1, e));
    assert!(s.command(Command::InsertPage(1, PageSize::A4), 2, e));
    let mut v = [0.; 16];
    assert!(s.paper_panel(0, 0, &mut v, 3, e));
    assert_eq!(v[13], 2.);
    assert!(s.paper_panel(15, 0, &mut v, 3, e));
    assert!(s.paper_panel(1, 0, &mut v, 3, e));
    let state = s.canvas().content_state();
    let point = |phase, y, time| PointerSample {
        pointer: Pointer {
            device: 1,
            id: 12,
            tool: PointerTool::Pen,
        },
        phase,
        time,
        pos: [120., y],
        pressure: Some(1.),
        tilt: None,
        in_contact: phase != Phase::Up,
        cancelled: false,
        buttons: Default::default(),
        pan: false,
    };
    s.pointer(point(Phase::Down, 100., 4));
    s.pointer(point(Phase::Move, 1200., 5));
    assert!(!s.paper_panel(2, 0, &mut v, 5, e));
    s.pointer(point(Phase::Up, 1200., 6));
    assert_eq!(s.canvas().current_page([400., 300.]).unwrap().0, 0);
    assert_eq!(s.canvas().content_state(), state);
    assert_eq!(s.canvas().stroke_count(), 0);
    assert!(s.paper_panel(2, 0, &mut v, 7, e));
    assert_eq!(s.canvas().paper_style(0), Some(PaperPreset::Blank.style()));
    assert_eq!(s.canvas().paper_style(1), Some(PaperPreset::Grid.style()));
}
