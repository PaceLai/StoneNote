use stonenote_core::{
    Canvas, PageSize,
    media::{Kind, PdfSheet, Placement, Resource},
};
use stonenote_session::{Command, Session};

#[test]
fn install_returns_the_displaced_canvas_and_keeps_the_other_history() {
    for switch in [false, true] {
        let mut s = Session::new(1000.try_into().unwrap());
        let image = Resource::new(Kind::Image, vec![1, 2, 3]).unwrap();
        let weak = std::sync::Arc::downgrade(&image);
        s.insert_object(
            s.media_target(0).unwrap(),
            image.source(0).unwrap(),
            Placement::default(),
        )
        .unwrap();
        drop(image);
        if switch {
            assert!(s.command(Command::SwitchCanvas, 1, [800., 600.]));
            assert!(s.command(Command::InsertPage(1, PageSize::A4), 2, [800., 600.]));
        }
        let mut incoming = Canvas::default();
        let cursor = s.install(&mut incoming).unwrap();
        assert!(weak.upgrade().is_some() && incoming.can_undo());
        assert!(!s.canvas().can_undo());
        std::thread::spawn(move || drop((incoming, cursor)))
            .join()
            .unwrap();
        assert!(weak.upgrade().is_none());
        if switch {
            assert!(s.command(Command::SwitchCanvas, 3, [800., 600.]));
            assert_eq!(s.canvas().layout().page_count(), 2);
            assert!(s.command(Command::Undo, 4, [800., 600.]));
            assert_eq!(s.canvas().layout().page_count(), 1);
        }
    }
}

#[test]
fn preview_is_transient_and_stale_import_cannot_replace_a_document() {
    let mut s = Session::new(1000.try_into().unwrap());
    let image = Resource::new(Kind::Image, vec![4, 5, 6]).unwrap();
    let target = s.media_target(0).unwrap();
    let p = Placement::default();
    let id = s
        .insert_object(target, image.source(0).unwrap(), p)
        .unwrap();
    let saved = s.snapshot(false).unwrap();
    s.mark_saved(false, saved.point());
    assert!(s.remove_object(target, id));
    assert!(s.command(Command::Undo, 1, [800., 600.]));
    assert!(s.canvas().can_redo());
    assert!(s.begin_preview(target, id));
    assert!(s.snapshot(false).is_err());
    assert!(!s.commit_preview());
    assert!(s.begin_preview(target, id));
    let moved = Placement {
        origin: [85., 42.5],
        ..p
    };
    assert!(s.update_preview(moved));
    assert_eq!(s.preview().unwrap().placement, moved);
    assert_eq!(s.canvas().media(0).unwrap().objects()[0].placement(), p);
    s.cancel();
    assert!(s.preview().is_none() && s.canvas().can_redo() && !s.canvas().is_modified());
    assert!(s.begin_preview(target, id));
    for i in 0..50 {
        assert!(s.update_preview(Placement {
            origin: [1. + i as f64, 2.],
            ..p
        }));
    }
    assert!(s.commit_preview() && !s.canvas().can_redo());
    assert!(s.command(Command::Undo, 2, [800., 600.]));
    assert!(!s.canvas().is_modified());
    assert_eq!(
        s.snapshot(false).unwrap().encode().unwrap(),
        saved.encode().unwrap()
    );

    assert!(s.command(Command::SwitchCanvas, 3, [800., 600.]));
    assert!(
        s.insert_object(target, image.source(0).unwrap(), p)
            .is_none()
    );
    let page = s.media_target(0).unwrap();
    let pdf = Resource::new(Kind::Pdf { pages: 3 }, vec![1, 2, 3]).unwrap();
    let sheets = [PdfSheet {
        page: 1,
        size: PageSize::A4,
        placement: p,
    }];
    assert!(s.insert_pdf(page, true, &pdf, &sheets, 4, [800., 600.]));
    assert!(!s.insert_pdf(page, true, &pdf, &sheets, 5, [800., 600.]));
    assert!(s.canvas().is_modified() && !s.document(false).unwrap().is_modified());
    assert!(s.command(Command::SwitchCanvas, 6, [800., 600.]));
    assert!(s.canvas().can_redo());
    s.install(&mut Canvas::default()).unwrap();
    assert!(
        s.insert_object(target, image.source(0).unwrap(), p)
            .is_none()
    );
    assert!(!s.canvas().can_undo());
    assert_eq!(s.document(true).unwrap().layout().page_count(), 2);
}
