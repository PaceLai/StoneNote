use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use stonenote_core::{
    Canvas, PageSize, Tool,
    storage::recovery::{Journal, load},
};
use stonenote_ink::{Geometry, Pressure};

struct Log(PathBuf, Journal);
impl Log {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "stonenote-recovery-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("测试.snr"), Journal::default())
    }
    fn flush(&mut self, c: &mut Canvas) {
        self.1 = self.1.capture(c).unwrap().write(&self.0).unwrap();
        assert!(self.1.capture(c).is_none());
    }
    fn verify(&mut self, c: &mut Canvas) {
        self.flush(c);
        let mut r = load(&self.0).unwrap();
        assert!(!r.incomplete_tail && r.canvas.is_modified());
        assert!(!r.canvas.can_undo() && !r.canvas.can_redo());
        assert_eq!(bytes(&mut r.canvas), bytes(c));
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}
fn bytes(c: &mut Canvas) -> Vec<u8> {
    c.snapshot().unwrap().encode().unwrap()
}
fn line(c: &mut Canvas, y: f64) {
    c.set_tool(Tool::Pen);
    for i in 0..=100 {
        c.contact(1, i, [i as f64, y], Some(i as f64 / 100.), false);
    }
    c.end(1);
}

#[test]
fn pressure_gaps_survive_checkpoints_same_length_resume_and_v4_round_trip() {
    let mut log = Log::new();
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let filter = stonenote_ink::PressureFilter::new(150, true).unwrap();
    let point = |c: &mut Canvas, x: u64, p| {
        c.contact_with_filter(1, x, [x as f64, 20.], Some(p), false, filter);
    };
    point(&mut c, 5, 0.);
    log.flush(&mut c);
    point(&mut c, 10, 0.575);
    log.flush(&mut c);
    point(&mut c, 20, 0.01);
    point(&mut c, 30, 0.575);
    log.flush(&mut c);
    assert_eq!(load(&log.0).unwrap().canvas.stroke_count(), 2);
    point(&mut c, 40, 1.);
    point(&mut c, 50, 0.);
    log.flush(&mut c);
    point(&mut c, 60, 1.);
    c.end(1);
    log.verify(&mut c);
    let snapshot = bytes(&mut c);
    let opened = Canvas::decode(&snapshot).unwrap();
    assert_eq!(opened.stroke_count(), 3);
    assert_eq!(opened.strokes()[1].samples(), c.strokes()[1].samples());
    assert!(c.undo());
    assert_eq!(c.stroke_count(), 0);
    log.verify(&mut c);
    assert!(c.redo());
    log.verify(&mut c);
    assert_eq!(bytes(&mut c), snapshot);
}

#[test]
fn standalone_base_live_stroke_and_sparse_appends() {
    let mut log = Log::new();
    let mut c = Canvas::default();
    line(&mut c, 42.);
    let path = log.0.with_extension("stonenote");
    c.snapshot().unwrap().save(&path).unwrap();
    let mut c = Canvas::load(&path).unwrap();
    c.contact(1, 1, [20., 12.], None, false);
    log.flush(&mut c);
    fs::remove_file(path).unwrap();
    c.contact(1, 2, [30., 15.], None, false);
    log.flush(&mut c);
    let mut r = load(&log.0).unwrap().canvas;
    assert_eq!(r.strokes()[1].samples(), c.strokes()[1].samples());
    assert!(!r.has_contact() && !r.can_undo() && r.is_modified());
    c.contact(1, 3, [40., 25.], None, false);
    c.end(1);
    log.verify(&mut c);
    let before = fs::metadata(&log.0).unwrap().len();
    c.contact(1, 4, [50., 55.], None, false);
    c.end(1);
    log.verify(&mut c);
    assert!(fs::metadata(&log.0).unwrap().len() - before < 256);
    let point = r.snapshot().unwrap().point();
    r.mark_saved(point);
    assert!(!r.is_modified());
}

#[test]
fn mixed_page_edits_cuts_undo_redo_and_appearance() {
    let mut log = Log::new();
    let a = PageSize::new([120., 90.]).unwrap();
    let mut c = Canvas::paged(&[a, a, a]).unwrap();
    line(&mut c, 30.);
    line(&mut c, 144.);
    log.verify(&mut c);
    line(&mut c, 55.);
    line(&mut c, 245.);
    log.verify(&mut c);
    c.set_tool(Tool::AreaEraser { diameter_dip: 8 });
    c.contact(2, 100, [35., 10.], None, false);
    c.contact(2, 101, [35., 220.], None, false);
    log.flush(&mut c);
    c.contact(2, 102, [35., 260.], None, false);
    c.end(2);
    log.verify(&mut c);
    assert!(c.move_page(0, 2));
    assert!(c.resize_page(1, PageSize::A4));
    assert!(c.insert_page(2, a));
    log.verify(&mut c);
    assert!(c.remove_page(0));
    log.verify(&mut c);
    for _ in 0..5 {
        assert!(c.undo());
        log.verify(&mut c);
    }
    for _ in 0..5 {
        assert!(c.redo());
        log.verify(&mut c);
    }
    c.set_algorithms(Pressure::Gamma(2.25), Geometry::Projected);
    c.zoom(300, [70., 80.], 2.);
    log.verify(&mut c);
    assert!(c.undo());
    line(&mut c, 32.);
    log.verify(&mut c);
}

#[test]
fn in_flight_capture_is_immutable_and_recolor_clear_are_reversible() {
    let mut log = Log::new();
    let mut c = Canvas::default();
    line(&mut c, 20.);
    let id = c.strokes()[0].id();
    let batch = log.1.capture(&mut c).unwrap();
    c.recolor(&[id], [1, 2, 3]);
    log.1 = batch.write(&log.0).unwrap();
    assert_ne!(
        load(&log.0).unwrap().canvas.strokes()[0].style().rgb,
        [1, 2, 3]
    );
    log.verify(&mut c);
    assert!(c.clear());
    log.verify(&mut c);
    assert!(c.undo());
    log.verify(&mut c);
    assert!(c.undo());
    log.verify(&mut c);
}

#[test]
fn every_truncation_of_last_record_and_bad_crc_keep_valid_prefix() {
    let mut log = Log::new();
    let mut c = Canvas::default();
    line(&mut c, 30.);
    log.flush(&mut c);
    line(&mut c, 60.);
    log.flush(&mut c);
    let prefix = fs::read(&log.0).unwrap();
    c.contact(1, 1, [5.; 2], None, false);
    c.end(1);
    log.flush(&mut c);
    let mut all = fs::read(&log.0).unwrap();
    assert!(all.starts_with(&prefix));
    for n in prefix.len()..all.len() {
        fs::write(&log.0, &all[..n]).unwrap();
        let r = load(&log.0).unwrap();
        assert_eq!(r.records, 1);
        assert_eq!(r.canvas.stroke_count(), 2);
        assert_eq!(r.incomplete_tail, n != prefix.len());
    }
    *all.last_mut().unwrap() ^= 1;
    fs::write(&log.0, &all).unwrap();
    assert_eq!(load(&log.0).unwrap().records, 1);
    all[24] ^= 8;
    fs::write(&log.0, &all).unwrap();
    assert!(load(&log.0).is_err());
}

#[test]
fn failed_append_rebases_and_compaction_keeps_latest_state() {
    let mut log = Log::new();
    let mut c = Canvas::default();
    line(&mut c, 20.);
    log.flush(&mut c);
    fs::OpenOptions::new()
        .write(true)
        .open(&log.0)
        .unwrap()
        .set_len(42)
        .unwrap();
    line(&mut c, 30.);
    assert!(log.1.capture(&mut c).unwrap().write(&log.0).is_err());
    log.verify(&mut c);
    for i in 0..257 {
        c.contact(1, i, [1.; 2], None, false);
        c.end(1);
        log.flush(&mut c);
    }
    let mut r = load(&log.0).unwrap();
    assert_eq!(r.records, 0);
    assert_eq!(bytes(&mut r.canvas), bytes(&mut c));
}

#[test]
fn v4_paper_only_edits_survive_sparse_appends_and_replay() {
    use stonenote_core::paper::{PaperPreset, PaperScope::*};
    let mut log = Log::new();
    let mut c = Canvas::paged(&[PageSize::A4; 2]).unwrap();
    line(&mut c, 30.);
    log.verify(&mut c);
    c.preview_paper(Some((Page(0), PaperPreset::Cornell.style())));
    assert!(log.1.capture(&mut c).is_none());
    c.preview_paper(None);
    assert!(c.set_paper_style(AllAndNew, PaperPreset::Grid.style()));
    log.verify(&mut c);
    assert!(c.set_paper_style(NewPages, PaperPreset::ChineseLetter.style()));
    log.verify(&mut c);
    assert!(c.set_paper_style(AllOrdinary, PaperPreset::Dotted.style()));
    log.verify(&mut c);
    assert!(c.undo());
    log.verify(&mut c);
    assert!(c.redo());
    log.verify(&mut c);
    line(&mut c, 60.);
    log.verify(&mut c);
    let mut data = fs::read(&log.0).unwrap();
    assert_eq!(&data[..8], b"SNREC\x04\r\n");
    assert!(data.windows(8).any(|b| b == b"SNREF\x04\r\n"));
    data[5] = 3;
    fs::write(&log.0, data).unwrap();
    assert!(load(&log.0).is_err());
}

#[test]
fn long_contact_only_writes_the_new_samples() {
    let mut log = Log::new();
    let mut c = Canvas::default();
    let mut offset = 0;
    for batch in 0..8 {
        for t in batch * 960..(batch + 1) * 960 {
            c.contact(1, t, [t as f64 / 100., 12.], Some(0.35), false);
        }
        log.flush(&mut c);
        let end = fs::metadata(&log.0).unwrap().len();
        assert!(end - offset < 32_000);
        offset = end;
    }
    c.contact(1, 8000, [99., 12.], None, false);
    c.end(1);
    line(&mut c, 75.);
    log.verify(&mut c);
    assert_eq!(
        load(&log.0).unwrap().canvas.strokes()[0].samples().len(),
        7681
    );
}
