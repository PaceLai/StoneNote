use stonenote_core::{
    Canvas, PageSize, Tool,
    media::{Import, Kind, Placement, Resource},
};
use stonenote_session::{
    Command, InputMode, Phase, Pointer, PointerSample, PointerTool, Session,
    media::{Insertion, ObjectAction},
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

fn pdf() -> Import {
    Import {
        original: Resource::new(Kind::Pdf { pages: 2 }, vec![1, 2, 3]).unwrap(),
        extents: [[80., 160.], [160., 80.]].into(),
    }
}

#[test]
fn ordered_import_validates_before_mutation_and_rejects_stale_layout() {
    let mut s = Session::new(1000.try_into().unwrap());
    let extent = [640., 480.];
    let file = pdf();
    assert!(s.command(Command::SwitchCanvas, 1, extent));
    let layout = s.canvas().layout().id();
    let request = |pages, after| Insertion {
        layout,
        page: 0,
        pages,
        after,
    };
    for range in ["0", "3", "1-3", "1,", "2-1", "1,0", "", "1-4294967295"] {
        assert!(
            s.import_media(&file, request(range, Some(false)), 2, extent)
                .is_err()
        );
    }
    assert!(
        s.import_media(&file, request("1-2", None), 2, extent)
            .is_err()
    );
    assert!(!s.canvas().can_undo());
    s.import_media(&file, request("2， 1-2", Some(false)), 3, extent)
        .unwrap();
    let c = s.canvas();
    assert_eq!(c.layout().page_count(), 4);
    for (i, src) in [1, 0, 1].into_iter().enumerate() {
        assert_eq!(
            c.media(i).unwrap().background().unwrap().source().page(),
            src
        );
        assert_eq!(c.layout().page(i).unwrap().size, file.extents[src as usize]);
    }
    assert_eq!(c.target_page(), 0);
    assert!(s.command(Command::Undo, 4, extent));
    assert_eq!(s.canvas().layout().page_count(), 1);
    assert!(
        s.import_media(&file, request("1", None), 5, extent)
            .is_err()
    );
    assert!(s.canvas().can_redo());
}

#[test]
fn finger_drag_pinching_cancel_scale_and_history() {
    let mut s = Session::with_input(1000.try_into().unwrap(), InputMode::PenOnly);
    let extent = [640., 480.];
    let req = Insertion {
        layout: s.canvas().layout().id(),
        page: 0,
        pages: "2",
        after: None,
    };
    s.import_media(&pdf(), req, 1, extent).unwrap();
    let id = s.selected_object().unwrap();
    s.displayed_objects(
        [(id, [160., 80.])]
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>()
            .into(),
    );
    let original = s.canvas().media(0).unwrap().objects()[0].placement();
    assert_eq!(original.origin, [240., 200.]);
    let finger = PointerTool::Finger;
    input(&mut s, Phase::Down, [320., 240.], finger);
    input(&mut s, Phase::Move, [420., 340.], finger);
    assert_eq!(s.preview().unwrap().placement.origin, [340., 300.]);
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement(),
        original
    );
    s.navigate(3, [0.; 2], [0.; 2], 1.);
    assert!(s.preview().is_none());
    input(&mut s, Phase::Up, [420., 340.], finger);
    input(&mut s, Phase::Down, [400., 280.], finger);
    input(&mut s, Phase::Move, [440., 300.], finger);
    input(&mut s, Phase::Up, [480., 320.], finger);
    let changed = s.canvas().media(0).unwrap().objects()[0].placement();
    assert_eq!(changed.origin, original.origin);
    assert_eq!(changed.x_axis, [1.5, 0.]);
    assert!(s.command(Command::Undo, 4, extent));
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement(),
        original
    );
    input(&mut s, Phase::Down, [320., 240.], finger);
    input(&mut s, Phase::Move, [420., 340.], finger);
    input(&mut s, Phase::Cancel, [420., 340.], finger);
    assert!(s.canvas().can_redo());
    assert!(s.canvas().strokes().is_empty());
    assert!(s.command(Command::Undo, 5, extent));
    assert!(s.canvas().media(0).unwrap().objects().is_empty());
}

#[test]
fn rotated_crop_paper_clip_and_topmost_object_only() {
    let mut s = Session::new(1000.try_into().unwrap());
    s.install(&mut Canvas::paged(&[PageSize::new([200., 200.]).unwrap()]).unwrap())
        .unwrap();
    let page = s.media_target(0).unwrap();
    let file = pdf();
    let back = s
        .insert_object(page, file.original.source(0).unwrap(), Placement::default())
        .unwrap();
    let p = Placement {
        origin: [120., 0.],
        x_axis: [0., 2.],
        y_axis: [-1., 0.],
        crop: Some([[20., 20.], [120., 80.]]),
    };
    let front = s
        .insert_object(page, file.original.source(1).unwrap(), p)
        .unwrap();
    s.displayed_objects(std::sync::Arc::new(
        [(back, file.extents[0]), (front, file.extents[1])].into(),
    ));
    s.set_selecting(true);
    let click = |s: &mut Session, pos| {
        for phase in [Phase::Down, Phase::Up] {
            input(s, phase, pos, PointerTool::Mouse);
        }
        s.selected_object()
    };
    assert_eq!(click(&mut s, [60., 220.]), None);
    assert_eq!(click(&mut s, [60., 20.]), Some(back));
    assert_eq!(click(&mut s, [60., 80.]), Some(front));
    assert!(s.object_action(ObjectAction::Lower));
    assert_eq!(click(&mut s, [60., 80.]), Some(back));
    assert!(s.object_action(ObjectAction::Rotate));
    assert!(s.object_action(ObjectAction::Delete));
    assert_eq!(click(&mut s, [60., 80.]), Some(front));
    input(&mut s, Phase::Down, [60., 80.], PointerTool::Pen);
    input(&mut s, Phase::Up, [72., 102.], PointerTool::Pen);
    assert_eq!(
        s.canvas().media(0).unwrap().objects()[0].placement().origin,
        [132., 22.]
    );
    s.set_tool(Tool::Pen);
    assert!(!s.selecting() && s.selection_frame().is_none());
}
