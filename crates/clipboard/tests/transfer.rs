use std::{fs, path::Path, process::Command, time::Instant};
use stonenote_clipboard::{FALLBACK, Job, NEED_IMAGE};
use stonenote_core::{Canvas, Element, ElementEdit, StrokeStyle};
use stonenote_media::{Limits, decode, read_import};
use stonenote_session::{Phase, Pointer, PointerSample, PointerTool, Session};

fn selection(n: usize) -> Session {
    let mut c = Canvas::default();
    c.set_pen_style(StrokeStyle {
        opacity: 128,
        ..Default::default()
    });
    let mut members = vec![];
    for i in 0..n {
        let y = (i % 500) as f64 + 10.;
        let id = c.contact(1, 1, [10., y], Some(1.), false).unwrap();
        c.contact(1, 2, [100., y], Some(1.), false);
        c.end(1);
        members.push(Element::Ink(id));
    }
    if n > 1 {
        assert!(c.edit_elements(0, &members, ElementEdit::GroupAt(0.4)))
    }
    let mut s = Session::new(1000.try_into().unwrap());
    s.install(&mut c).unwrap();
    s.set_selecting(true);
    for phase in [Phase::Down, Phase::Up] {
        s.pointer(PointerSample {
            pointer: Pointer {
                device: 1,
                id: 3,
                tool: PointerTool::Pen,
            },
            phase,
            pos: [10., 10.],
            time: 3,
            pressure: None,
            tilt: None,
            in_contact: matches!(phase, Phase::Down),
            cancelled: false,
            buttons: Default::default(),
            pan: false,
        });
    }
    assert_eq!(s.selected_elements().len(), n);
    s
}
fn stage(s: &mut Session, mode: i32, p: &Path, flags: i32) -> Job {
    let mut j = Job::begin(s, mode, [400.; 2], None).unwrap();
    assert_eq!(j.prepare(p).unwrap(), flags);
    j
}
fn target() -> Session {
    Session::new(1000.try_into().unwrap())
}

#[test]
fn cross_process() {
    if let Some(base) = std::env::var_os("STONENOTE_TEST_COPY") {
        let mut s = selection(2);
        stage(&mut s, 0, Path::new(&base), 0)
            .commit(&mut s)
            .unwrap();
        return;
    }
    let dir = std::env::temp_dir().join(format!("sn-copy-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let p = dir.join("12345678123456781234567812345678");
    assert!(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cross_process"])
            .env("STONENOTE_TEST_COPY", &p)
            .status()
            .unwrap()
            .success()
    );
    let mut s = target();
    stage(&mut s, 2, &p, 0).commit(&mut s).unwrap();
    assert_eq!(s.canvas().stroke_count(), 2);
    assert_eq!(s.canvas().groups(0).unwrap()[0].angle(), 0.4);
    stage(&mut s, 2, &p, 0).commit(&mut s).unwrap();
    assert_eq!(
        s.canvas().strokes()[2].origin()[0] - s.canvas().strokes()[0].origin()[0],
        16.
    );
    stage(&mut s, 3, &p, 0).commit(&mut s).unwrap();
    assert!(s.selected_object().is_some());
    assert_eq!(s.canvas().stroke_count(), 4);
    let png = dir.join("png/12345678123456781234567812345678.png");
    let file = read_import(&png).unwrap();
    let pixels = decode(&file.original.source(0).unwrap(), 1., Limits::default()).unwrap();
    assert_eq!(pixels.pixels()[3], 0);
    assert!(
        pixels
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] == 192)
    );
    let other = dir.join("99999999999999999999999999999999");
    fs::copy(&png, dir.join("png/99999999999999999999999999999999.png")).unwrap();
    fs::write(other.with_extension("clip"), b"invalid").unwrap();
    stage(&mut s, 2, &other, FALLBACK).commit(&mut s).unwrap();
    assert!(s.selected_object().is_some());
    let mut j = stage(
        &mut s,
        2,
        &dir.join("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        NEED_IMAGE,
    );
    let input = p.with_extension("input");
    fs::copy(&png, &input).unwrap();
    assert_eq!(j.prepare(&input).unwrap(), 0);
    j.commit(&mut s).unwrap();
    assert_eq!(s.canvas().media(0).unwrap().objects().len(), 3);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_export_and_abandoned_cut_do_not_modify_source() {
    let mut s = selection(1);
    let mut j = Job::begin(&mut s, 1, [400.; 2], None).unwrap();
    assert!(j.prepare(Path::new("invalid-key")).is_err());
    assert!(j.commit(&mut s).is_err());
    assert_eq!(s.canvas().stroke_count(), 1);
}

#[test]
#[ignore = "timing"]
fn dense() {
    let mut s = selection(10000);
    let dir = std::env::temp_dir().join(format!("sn-time-{}", std::process::id()));
    let path = dir.join("12345678123456781234567812345678");
    let start = Instant::now();
    let mut j = Job::begin(&mut s, 0, [400.; 2], None).unwrap();
    let capture = start.elapsed();
    j.prepare(&path).unwrap();
    let worker = start.elapsed() - capture;
    let mut dest = target();
    let mut p = stage(&mut dest, 2, &path, 0);
    let begin = Instant::now();
    p.commit(&mut dest).unwrap();
    println!(
        "10000 ink capture {capture:?}, worker {worker:?}, paste and reselect {:?}",
        begin.elapsed()
    );
    assert_eq!(dest.selected_elements().len(), 10000);
    fs::remove_dir_all(dir).unwrap();
}
