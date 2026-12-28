//! Run alone in release mode, e.g. cargo test --release -p stonenote-core
//! --test stress -- --ignored --nocapture. No window, driver or user files.
use std::{fs, time::Instant};
use stonenote_core::{
    Canvas, PageSize,
    storage::recovery::{Journal, load},
};

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}
fn report(label: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let q = |percent: usize| times[(times.len() * percent).div_ceil(100) - 1];
    eprintln!(
        "{label} ms P50 {:.4} P95 {:.4} max {:.4}",
        q(50),
        q(95),
        q(100)
    );
}

#[test]
#[ignore = "large local I/O workload"]
fn thousand_sheets_and_continuous_writing() {
    let dir = std::env::temp_dir().join(format!("stonenote-stress-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("large.stonenote");
    let log = dir.join("large.snr");
    let mut c = Canvas::paged(&[PageSize::new([800., 1100.]).unwrap(); 1000]).unwrap();
    let mut time = 0;
    let mut ink_times = vec![];
    let mut draw = |c: &mut Canvas, page: usize, n: usize| {
        for i in 0..n {
            let y = page as f64 * 1124. + (i % 100) as f64 * 10. + 20.;
            for x in 0..32 {
                c.contact(
                    1,
                    time,
                    [10. + x as f64 * 2., y],
                    Some(x as f64 / 32.),
                    false,
                );
                time += 1;
            }
            c.end(1);
        }
    };
    for page in 0..1000 {
        let start = Instant::now();
        draw(&mut c, page, 100);
        ink_times.push(ms(start));
    }
    report("3200 input samples", ink_times);
    assert_eq!(c.stroke_count(), 100000);
    let start = Instant::now();
    let snap = c.snapshot().unwrap();
    let capture = ms(start);
    let start = Instant::now();
    snap.save(&file).unwrap();
    eprintln!(
        "native {} bytes snapshot {:.3} ms save {:.3} ms",
        fs::metadata(&file).unwrap().len(),
        capture,
        ms(start)
    );
    drop(snap);
    drop(c);
    let start = Instant::now();
    let mut c = Canvas::load(&file).unwrap();
    eprintln!("open {:.3} ms", ms(start));
    fs::remove_file(file).unwrap();
    assert_eq!(c.stroke_count(), 100000);
    let mut journal = Journal::default();
    let start = Instant::now();
    let batch = journal.capture(&mut c).unwrap();
    let capture = ms(start);
    let start = Instant::now();
    let path = log.clone();
    let worker = std::thread::spawn(move || batch.write(&path).unwrap());
    draw(&mut c, 0, 30);
    journal = worker.join().unwrap();
    let base = fs::metadata(&log).unwrap().len();
    eprintln!("base capture {:.3} ms worker {:.3} ms", capture, ms(start));
    let mut captures = vec![];
    let mut writes = vec![];
    let mut inputs = vec![];
    // Accelerate 180 three-second intervals, 960 samples per interval.
    for i in 0..180 {
        let start = Instant::now();
        let batch = journal.capture(&mut c).unwrap();
        captures.push(ms(start));
        let path = log.clone();
        let worker = std::thread::spawn(move || {
            let start = Instant::now();
            let cursor = batch.write(&path).unwrap();
            (cursor, ms(start))
        });
        if i < 179 {
            let start = Instant::now();
            draw(&mut c, i + 1, 30);
            inputs.push(ms(start));
        }
        let (cursor, elapsed) = worker.join().unwrap();
        journal = cursor;
        writes.push(elapsed);
    }
    report("append capture", captures);
    report("append worker", writes);
    report("960 input samples during worker", inputs);
    assert_eq!(c.stroke_count(), 105400);
    let added = fs::metadata(&log).unwrap().len() - base;
    assert!(added < 7_000_000);
    eprintln!("180 appends {added} bytes");
    assert!(c.move_page(0, 999));
    let start = Instant::now();
    let batch = journal.capture(&mut c).unwrap();
    let capture = ms(start);
    let start = Instant::now();
    batch.write(&log).unwrap();
    let edit = fs::metadata(&log).unwrap().len() - base - added;
    eprintln!(
        "move {edit} bytes capture {:.3} ms worker {:.3} ms",
        capture,
        ms(start)
    );
    assert!(edit < 100_000);
    drop(c);
    let start = Instant::now();
    let recovered = load(&log).unwrap();
    eprintln!("replay {:.3} ms", ms(start));
    assert_eq!(recovered.records, 181);
    assert!(!recovered.incomplete_tail);
    assert_eq!(recovered.canvas.stroke_count(), 105400);
    assert_eq!(recovered.canvas.strokes_on(999)[0].samples()[0].time, 0);
    assert_eq!(recovered.canvas.strokes_on(0)[0].samples()[0].time, 3200);
    fs::remove_file(log).unwrap();
    fs::remove_dir(dir).unwrap();
}
