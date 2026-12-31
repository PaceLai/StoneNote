//! Opaque fixture bytes exercise the document contract independently of codecs.
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
use stonenote_core::{
    Canvas, PageSize, Tool,
    media::{Import, Kind, PdfSheet, Placement, Resource},
    storage::recovery::{Journal, cleanup_orphans, load, retire},
};

fn pdf() -> Arc<Resource> {
    Resource::new(
        Kind::Pdf { pages: 300 },
        b"%PDF-test-resource-opaque".to_vec(),
    )
    .unwrap()
}
fn image() -> Arc<Resource> {
    Resource::new(Kind::Image, b"original-image-bytes".to_vec()).unwrap()
}
fn pos() -> Placement {
    Placement {
        x_axis: [0., 2.],
        y_axis: [-1., 0.],
        origin: [100.125, 12.25],
        crop: Some([[1., 2.], [22., 33.]]),
    }
}
fn sheet(page: u32) -> PdfSheet {
    PdfSheet {
        page,
        size: PageSize::A4,
        placement: pos(),
    }
}
fn bytes(c: &mut Canvas) -> Vec<u8> {
    c.snapshot().unwrap().encode().unwrap()
}
fn line(c: &mut Canvas) {
    c.set_tool(Tool::Pen);
    for i in [0, 100] {
        c.contact(1, 100 + i, [i as f64, 25.], Some(1.2), false);
    }
    c.end(1);
}

#[test]
fn history_shares_one_original_across_a_hundred_insertions_and_deletions() {
    let mut c = Canvas::default();
    let blank = bytes(&mut c);
    let mut copies = Vec::new();
    for _ in 0..100 {
        let r = image();
        copies.push(Arc::downgrade(&r));
        let id = c.insert_object(0, r.source(0).unwrap(), pos()).unwrap();
        assert!(c.remove_object(0, id));
    }
    assert_eq!(bytes(&mut c), blank);
    assert_eq!(copies.iter().filter(|r| r.strong_count() > 0).count(), 1);
    for _ in 0..100 {
        assert!(c.undo());
        assert!(Arc::ptr_eq(
            c.media(0).unwrap().objects()[0].source().resource(),
            &copies[0].upgrade().unwrap()
        ));
        assert!(c.undo());
    }
    assert!(c.redo() && c.undo());
    line(&mut c); // Discard the redo branch. The document index must not retain bytes.
    assert!(!c.can_redo() && copies[0].upgrade().is_none());
}

#[test]
fn reopened_and_recovered_backgrounds_share_originals_after_page_deletion() {
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    assert!(c.insert_pdf(0, &pdf(), &[sheet(1)]));
    let dir = Temp::new();
    let path = dir.0.join("book.snr");
    Journal::default()
        .capture(&mut c)
        .unwrap()
        .write(&path)
        .unwrap();
    for mut doc in [
        Canvas::decode(&bytes(&mut c)).unwrap(),
        load(&path).unwrap().canvas,
    ] {
        let original = Arc::downgrade(
            doc.media(0)
                .unwrap()
                .background()
                .unwrap()
                .source()
                .resource(),
        );
        assert!(doc.remove_page(0));
        let imported = Import::new(pdf(), vec![[320., 480.]; 300]);
        assert!(doc.insert_pdf(0, &imported.original, &[sheet(2)]));
        assert_eq!(
            doc.media(0)
                .unwrap()
                .background()
                .unwrap()
                .source()
                .known_extent(),
            Some([320., 480.])
        );
        assert!(Arc::ptr_eq(
            doc.media(0)
                .unwrap()
                .background()
                .unwrap()
                .source()
                .resource(),
            &original.upgrade().unwrap()
        ));
        drop(doc);
        assert!(original.upgrade().is_none());
    }
}
#[test]
fn batch_and_object_edits_preserve_the_background_and_ink_order() {
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let original = bytes(&mut c);
    let layout = c.layout().id();
    let pdf = pdf();
    assert!(!c.insert_pdf(0, &pdf, &[sheet(0), sheet(300)]));
    assert_eq!(layout, c.layout().id());
    assert!(!c.can_undo());
    assert!(c.insert_pdf(0, &pdf, &[sheet(299), sheet(2)]));
    assert_eq!(c.layout().page_count(), 3);
    assert!(c.undo());
    assert_eq!(bytes(&mut c), original);
    assert!(!c.insert_pdf(0, &image(), &[sheet(0)]));
    assert!(c.redo());
    let a = c.insert_object(0, pdf.source(77).unwrap(), pos()).unwrap();
    let b = c
        .insert_object(0, image().source(0).unwrap(), pos())
        .unwrap();
    assert!(c.reorder_object(0, b, 0));
    assert_eq!(c.media(0).unwrap().objects()[1].id(), a);
    assert!(c.undo() && c.redo());
    line(&mut c);
    let before = bytes(&mut c);
    assert!(c.place_object(0, a, Placement::default()));
    assert_eq!(c.strokes_on(0)[0].samples()[0].pos, [0., 25.]);
    assert!(c.undo());
    assert!(!c.place_object(0, a, pos()) && c.can_redo());
    assert_eq!(bytes(&mut c), before);
    assert!(c.clear());
    assert!(!c.can_redo() && c.media(0).unwrap().objects().is_empty());
    assert_eq!(
        c.media(0).unwrap().background().unwrap().source().page(),
        299
    );
    assert_eq!(c.stroke_count(), 0);
    assert!(!c.clear());
    assert!(c.undo());
    assert_eq!(bytes(&mut c), before);
    assert!(c.remove_page(0) && c.undo());
    assert_eq!(bytes(&mut c), before);
    assert!(c.resize_page(0, PageSize::new([12., 13.]).unwrap()));
    assert_eq!(c.media(0).unwrap().background().unwrap().placement(), pos());
    assert!(c.undo());
    assert_eq!(bytes(&mut c), before);
    assert_eq!(pos().unmap(pos().map([4.5, 3.25])), Some([4.5, 3.25]));
}
#[test]
fn v4_shares_bytes_and_round_trips_cuts_originals_and_page_order() {
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let pdf = pdf();
    assert!(c.insert_pdf(0, &pdf, &[sheet(2), sheet(0)]));
    for i in 0..2 {
        c.insert_object(i, image().source(0).unwrap(), pos())
            .unwrap();
    }
    line(&mut c);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    c.contact(2, 301, [45., 25.], None, false);
    c.end(2);
    assert_eq!(c.stroke_count(), 2);
    assert!(c.move_page(0, 2));
    c.zoom(302, [125., 99.], 3.25);
    let snap = c.snapshot().unwrap();
    let data = snap.encode().unwrap();
    assert_eq!(data[8], 4);
    for r in [pdf, image()] {
        assert_eq!(
            data.windows(r.bytes().len())
                .filter(|w| *w == r.bytes())
                .count(),
            1
        );
    }
    let mut opened = Canvas::decode(&data).unwrap();
    assert!(!opened.can_undo() && !opened.is_modified());
    assert_eq!(opened.view, c.view);
    assert_eq!(opened.strokes_on(2).len(), 2);
    let bg = |page| opened.media(page).unwrap().background().unwrap().source();
    assert_eq!(bg(2).page(), 2);
    assert!(Arc::ptr_eq(bg(0).resource(), bg(2).resource()));
    assert_eq!(bytes(&mut opened), data);
    assert!(c.remove_page(2));
    c.mark_saved(snap.point());
    assert!(c.is_modified() && c.undo() && !c.is_modified());
    assert_eq!(bytes(&mut c), data);
}
#[test]
fn invalid_references_geometry_and_lengths_fail_before_install() {
    let mut c = Canvas::default();
    let source = image().source(0).unwrap();
    let bad = Placement {
        x_axis: [0.; 2],
        ..pos()
    };
    assert!(c.insert_object(0, source.clone(), bad).is_none());
    assert!(c.insert_object(1, source.clone(), pos()).is_none());
    let id = c.insert_object(0, source, pos()).unwrap();
    let data = bytes(&mut c);
    for n in 0..data.len() {
        assert!(Canvas::decode(&data[..n]).is_err());
    }
    let mut bad = data.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(Canvas::decode(&bad).is_err());
    let end = 24 + u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let first = 24 + 4 + 44 + 5;
    for (at, patch) in [
        (24 + 4 + 36, u64::MAX.to_le_bytes().to_vec()),
        (first, 1u32.to_le_bytes().to_vec()),
        (first + 4, 1u32.to_le_bytes().to_vec()),
        (first + 8, f64::NAN.to_le_bytes().to_vec()),
        (first + 8, vec![0; 16]),
        (first + 8 + 48 + 1, 1000f64.to_le_bytes().to_vec()),
    ] {
        let mut bad = data.clone();
        bad[at..at + patch.len()].copy_from_slice(&patch);
        let crc = crc32fast::hash(&bad[24..end]);
        bad[20..24].copy_from_slice(&crc.to_le_bytes());
        assert!(Canvas::decode(&bad).is_err(), "{at}");
    }
    assert!(c.remove_object(0, id));
    assert_eq!(bytes(&mut c)[8], 4);
    assert!(c.undo());
    assert_eq!(bytes(&mut c), data);
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "stonenote-media-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn failed_first_publish_leaves_no_originals() {
    let dir = Temp::new();
    let log = dir.0.join("failed.snr");
    fs::create_dir(&log).unwrap();
    let mut c = Canvas::default();
    c.insert_object(0, pdf().source(1).unwrap(), pos()).unwrap();
    assert!(
        Journal::default()
            .capture(&mut c)
            .unwrap()
            .write(&log)
            .is_err()
    );
    assert!(!dir.0.join("failed.snr.assets").exists());
    assert!(log.is_dir());
}

#[cfg(windows)]
#[test]
fn failed_journal_append_rolls_back_pdf_and_keeps_the_ink_log() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Temp::new();
    let path = dir.0.join("upgrade.snr");
    let assets = dir.0.join("upgrade.snr.assets");
    let mut c = Canvas::default();
    line(&mut c);
    let original = bytes(&mut c);
    let mut j = Journal::default()
        .capture(&mut c)
        .unwrap()
        .write(&path)
        .unwrap();
    // Allow reads but block appending the journal frame.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    c.insert_object(0, pdf().source(1).unwrap(), pos()).unwrap();
    assert!(j.capture(&mut c).unwrap().write(&path).is_err());
    assert_eq!(fs::read_dir(&assets).unwrap().count(), 0);
    assert_eq!(bytes(&mut load(&path).unwrap().canvas), original);
    drop(held);
    j.capture(&mut c).unwrap().write(&path).unwrap();
    assert_eq!(bytes(&mut load(&path).unwrap().canvas), bytes(&mut c));
}

#[test]
fn failed_batch_rolls_back_only_new_blobs_and_keeps_old_frames() {
    let dir = Temp::new();
    let path = dir.0.join("note.snr");
    let assets = dir.0.join("note.snr.assets");
    let mut c = Canvas::default();
    let id = c.insert_object(0, pdf().source(1).unwrap(), pos()).unwrap();
    let mut j = Journal::default()
        .capture(&mut c)
        .unwrap()
        .write(&path)
        .unwrap();
    let base = fs::read(&path).unwrap();
    assert!(c.remove_object(0, id));
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    // Refuse the append after writing a new attachment.
    fs::write(&path, base).unwrap();
    c.insert_object(0, image().source(0).unwrap(), pos())
        .unwrap();
    assert!(j.capture(&mut c).unwrap().write(&path).is_err());
    assert_eq!(fs::read_dir(&assets).unwrap().count(), 1);
    assert_eq!(
        load(&path).unwrap().canvas.media(0).unwrap().objects()[0]
            .source()
            .resource()
            .id(),
        pdf().id()
    );
    retire(&path).unwrap();
    assert!(!assets.exists() && !path.exists());
}

#[test]
fn orphan_cleanup_requires_absence_and_preserves_unrelated_entries() {
    let dir = Temp::new();
    let path = dir.0.join("note.snr");
    let assets = dir.0.join("note.snr.assets");
    fs::create_dir(&assets).unwrap();
    let blob = assets.join("a".repeat(64));
    let temp = assets.join(".stonenote-123-4.tmp");
    let nested = assets.join("b".repeat(64));
    let unknown = assets.join(".stonenote-123-extra.tmp");
    fs::create_dir(&nested).unwrap();
    for p in [&blob, &temp, &unknown, &path] {
        fs::write(p, b"opaque").unwrap();
    }
    cleanup_orphans(&path).unwrap();
    assert!(blob.exists() && temp.exists());
    fs::remove_file(&path).unwrap();
    cleanup_orphans(&path).unwrap();
    assert!(!blob.exists() && !temp.exists());
    assert!(nested.is_dir() && unknown.exists());
    cleanup_orphans(&path).unwrap();
}
#[test]
fn journal_survives_removed_original_torn_tail_compaction_and_undo() {
    let dir = Temp::new();
    let path = dir.0.join("book.snr");
    let assets = dir.0.join("book.snr.assets");
    let mut j = Journal::default();
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    line(&mut c);
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap()[5], 4);
    let r = Resource::new(Kind::Pdf { pages: 300 }, vec![7; 512 * 1024]).unwrap();
    assert!(c.insert_pdf(0, &r, &[sheet(1), sheet(2)]));
    let original = dir.0.join("book.stonenote");
    c.snapshot().unwrap().save(&original).unwrap();
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    fs::remove_file(original).unwrap();
    assert_eq!(fs::read(&path).unwrap()[5], 4);
    let base = bytes(&mut c);
    let asset = fs::read_dir(&assets)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let written = asset.metadata().unwrap().modified().unwrap();
    assert_eq!(asset.metadata().unwrap().len(), 512 * 1024);
    assert!(c.move_page(0, 1));
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    let all = fs::read(&path).unwrap();
    assert!(all.len() < 4096);
    fs::write(&path, &all[..all.len() - 1]).unwrap();
    let mut copy = load(&path).unwrap();
    assert!(copy.incomplete_tail);
    assert_eq!(bytes(&mut copy.canvas), base);
    fs::write(&path, all).unwrap();
    let id = c
        .insert_object(0, image().source(0).unwrap(), pos())
        .unwrap();
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    let second = fs::read_dir(&assets)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| *p != asset)
        .unwrap();
    fs::write(&second, vec![0; image().bytes().len()]).unwrap();
    assert!(load(&path).unwrap().incomplete_tail);
    fs::write(&second, image().bytes()).unwrap();
    assert!(c.remove_object(0, id));
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    assert!(second.exists());
    for i in 0..254 {
        c.contact(4, 1000 + i, [30., 20.], Some(0.25), false);
        j = j.capture(&mut c).unwrap().write(&path).unwrap();
    }
    c.end(4);
    assert!(!second.exists());
    assert_eq!(asset.metadata().unwrap().modified().unwrap(), written);
    assert_eq!(bytes(&mut load(&path).unwrap().canvas), bytes(&mut c));
    assert!(c.undo() && c.undo());
    j = j.capture(&mut c).unwrap().write(&path).unwrap();
    assert!(j.capture(&mut c).is_none());
    assert!(second.exists());
    assert_eq!(bytes(&mut load(&path).unwrap().canvas), bytes(&mut c));
    fs::remove_file(&asset).unwrap();
    assert!(load(&path).is_err());
}

#[test]
#[ignore = "64 MiB local I/O measurement"]
fn large_resource() {
    let dir = Temp::new();
    let path = dir.0.join("book.stonenote");
    let log = dir.0.join("book.snr");
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let r = Resource::new(Kind::Pdf { pages: 300 }, vec![99; 64 << 20]).unwrap();
    let sheets = (0..300).map(sheet).collect::<Vec<_>>();
    assert!(c.insert_pdf(0, &r, &sheets));
    let t = Instant::now();
    let snap = c.snapshot().unwrap();
    eprintln!("snapshot {:?}", t.elapsed());
    let t = Instant::now();
    let save = std::thread::spawn(move || snap.save(&path).map(|point| (point, path)));
    line(&mut c);
    let (point, path) = save.join().unwrap().unwrap();
    c.mark_saved(point);
    assert!(c.is_modified());
    eprintln!(
        "save {:?} file {}",
        t.elapsed(),
        path.metadata().unwrap().len()
    );
    let t = Instant::now();
    let copy = Canvas::load(&path).unwrap();
    eprintln!("open {:?}", t.elapsed());
    assert_eq!(copy.stroke_count(), 0);
    drop(copy);
    let mut j = Journal::default()
        .capture(&mut c)
        .unwrap()
        .write(&log)
        .unwrap();
    let base = log.metadata().unwrap().len();
    line(&mut c);
    j = j.capture(&mut c).unwrap().write(&log).unwrap();
    let append = log.metadata().unwrap().len();
    assert!(c.move_page(0, 299));
    j.capture(&mut c).unwrap().write(&log).unwrap();
    eprintln!(
        "base {base} append {} move {}",
        append - base,
        log.metadata().unwrap().len() - append
    );
    assert!(log.metadata().unwrap().len() < 100000);
    assert_eq!(load(&log).unwrap().canvas.stroke_count(), 2);
}

#[test]
fn failed_import_and_failed_attachment_write_preserve_previous_state() {
    let mut c = Canvas::default();
    let img = image();
    let first = c.insert_object(0, img.source(0).unwrap(), pos()).unwrap();
    c.insert_object(0, image().source(0).unwrap(), pos())
        .unwrap();
    assert!(Arc::ptr_eq(
        c.media(0).unwrap().objects()[1].source().resource(),
        &img
    ));
    let dir = Temp::new();
    let log = dir.0.join("log.snr");
    let mut j = Journal::default()
        .capture(&mut c)
        .unwrap()
        .write(&log)
        .unwrap();
    let previous = bytes(&mut c);
    assert!(c.remove_object(0, first) && c.undo());
    let conflicting = Resource::new(Kind::Pdf { pages: 1 }, img.bytes().to_owned()).unwrap();
    assert!(
        c.insert_object(0, conflicting.source(0).unwrap(), pos())
            .is_none()
    );
    assert!(c.can_redo());
    assert_eq!(bytes(&mut c), previous);
    let pdf = pdf();
    c.insert_object(0, pdf.source(1).unwrap(), pos()).unwrap();
    let blocked = dir.0.join("log.snr.assets").join(
        pdf.id()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    );
    fs::create_dir(&blocked).unwrap();
    assert!(j.capture(&mut c).unwrap().write(&log).is_err());
    assert_eq!(bytes(&mut load(&log).unwrap().canvas), previous);
    fs::remove_dir(blocked).unwrap();
    j.capture(&mut c).unwrap().write(&log).unwrap();
    assert_eq!(bytes(&mut load(&log).unwrap().canvas), bytes(&mut c));
}

#[test]
fn sparse_journal_resolves_groups_after_unchanged_runs_and_page_moves() {
    use stonenote_core::{Element, ElementEdit as Edit, Transform};
    let dir = Temp::new();
    let path = dir.0.join("groups.snr");
    let mut j = Journal::default();
    let mut c = Canvas::paged(&[PageSize::A4, PageSize::A4]).unwrap();
    let mut verify = |c: &mut Canvas| {
        j = j.capture(c).unwrap().write(&path).unwrap();
        let mut r = load(&path).unwrap();
        assert!(!r.incomplete_tail);
        assert_eq!(bytes(&mut r.canvas), bytes(c));
    };
    line(&mut c);
    line(&mut c);
    let a = Element::Ink(c.strokes_on(0)[1].id());
    let b = Element::Object(
        c.insert_object(0, image().source(0).unwrap(), pos())
            .unwrap(),
    );
    verify(&mut c);
    assert!(c.edit_elements(0, &[a, b], Edit::Group));
    verify(&mut c);
    assert!(c.edit_elements(
        0,
        &[a],
        Edit::Transform {
            delta: Transform::around([50., 25.], 1., 0.28, [0., 0.]).unwrap(),
            scale_width: false
        }
    ));
    verify(&mut c);
    assert!(c.edit_elements(0, &[b], Edit::ScaleWidth(1.2)));
    verify(&mut c);
    line(&mut c);
    verify(&mut c);
    c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
    c.contact(2, 300, [50., 25.], None, false);
    c.end(2);
    assert_eq!(c.groups(0).unwrap()[0].members().len(), 3);
    verify(&mut c);
    assert!(c.move_page(0, 1));
    verify(&mut c);
    assert!(c.undo() && c.undo());
    verify(&mut c);
    assert!(c.edit_elements(0, &[a], Edit::Ungroup));
    verify(&mut c);
}

#[test]
fn repeated_paste_shares_originals_but_has_distinct_ids_and_recoverable_groups() {
    use stonenote_core::{Element, ElementEdit, Transform};
    let dir = Temp::new();
    let path = dir.0.join("clipboard.snr");
    let mut c = Canvas::default();
    line(&mut c);
    let a = Element::Ink(c.strokes()[0].id());
    let r = pdf();
    let b = Element::Object(c.insert_object(0, r.source(7).unwrap(), pos()).unwrap());
    let d = Element::Object(c.insert_object(0, r.source(8).unwrap(), pos()).unwrap());
    assert!(c.edit_elements(0, &[a, b, d], ElementEdit::GroupAt(1.2)));
    let mut j = Journal::default()
        .capture(&mut c)
        .unwrap()
        .write(&path)
        .unwrap();
    let first = bytes(&mut c);
    let clip = c.copy_elements(0, &[b]).unwrap();
    assert_eq!(bytes(&mut c), first);
    for i in 1..=2 {
        let ids = c.paste_elements(0, &clip, Transform::default()).unwrap();
        let groups = c.groups(0).unwrap();
        assert_eq!(groups.len(), i + 1);
        assert_ne!(groups[0].id(), groups[i].id());
        assert_eq!(groups[i].members(), ids);
        assert_eq!(groups[i].angle(), 1.2);
        assert_ne!(ids[0], a);
        assert_eq!(
            c.strokes()[0].samples().as_ptr(),
            c.strokes()[i].samples().as_ptr()
        );
        for k in 0..2 {
            let o = &c.media(0).unwrap().objects()[2 * i + k];
            assert_eq!(o.source().page(), 7 + k as u32);
            assert_eq!(o.placement(), pos());
            assert!(Arc::ptr_eq(o.source().resource(), &r));
        }
        let saved = bytes(&mut c);
        assert_eq!(bytes(&mut Canvas::decode(&saved).unwrap()), saved);
        j = j.capture(&mut c).unwrap().write(&path).unwrap();
        assert_eq!(bytes(&mut load(&path).unwrap().canvas), saved);
        assert!(c.undo());
        assert_eq!(c.stroke_count(), i);
        assert!(c.redo());
        assert_eq!(bytes(&mut c), saved);
    }
    assert!(c.undo() && c.undo());
    assert_eq!(bytes(&mut c), first);
}

#[test]
fn paste_earlier_eraser_piece_after_later_piece_restarts_sample_group() {
    use stonenote_core::{Element, Transform};
    let mut c = Canvas::default();
    for i in 0..=100 {
        c.contact(1, i, [i as f64, 20.], Some(0.5), false);
    }
    c.end(1);
    c.set_tool(Tool::AreaEraser { diameter_dip: 8 });
    c.contact(2, 120, [50., 20.], None, false);
    c.end(2);
    assert_eq!(c.stroke_count(), 2);
    let clip = c
        .copy_elements(0, &[Element::Ink(c.strokes()[0].id())])
        .unwrap();
    c.paste_elements(0, &clip, Transform::default()).unwrap();
    c.paste_elements(0, &clip, Transform::default()).unwrap();
    let new = Canvas::decode(&bytes(&mut c)).unwrap();
    assert_eq!(new.stroke_count(), 4);
    assert_eq!(new.strokes()[0].samples(), new.strokes()[3].samples());
}
