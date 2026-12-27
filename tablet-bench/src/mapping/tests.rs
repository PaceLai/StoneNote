use super::*;
use std::{fs, path::Path};

fn feed(r: &mut Run, points: Vec<PenSample>, rects: Option<Result<Rects, i32>>) {
    let recv = r.marks.last().unwrap().recv_qpc;
    r.accept(Packet {
        recv,
        read: recv,
        publish: recv,
        thread: 1,
        data: Ok(points),
        rects,
    });
}
fn samples(n: i32, dx: i32, contact: bool) -> Vec<PenSample> {
    (0..n)
        .map(|i| PenSample {
            device: 22,
            contact,
            pixel_x: Some(i + dx),
            pixel_y: Some(i),
            x: Some(2 * i),
            y: Some(2 * i),
            x_min: Some(0),
            y_min: Some(0),
            x_max: Some(2000),
            y_max: Some(2000),
            himetric_x: Some(i),
            himetric_y: Some(i),
            ..Default::default()
        })
        .collect()
}
fn rect(dx: i32) -> Rects {
    Rects {
        device: [0, 0, 1000, 1000],
        display: [dx, 0, 1000 + dx, 1000],
    }
}
#[test]
fn labelled_transition_keeps_history_and_never_trains_on_validation() {
    let mut r = Run::new([0; 4], 1., String::new(), 0);
    feed(&mut r, samples(128, 0, true), Some(Ok(rect(0))));
    r.mark(3);
    feed(&mut r, samples(4, 200, false), Some(Ok(rect(200))));
    r.mark(1);
    feed(&mut r, samples(160, 200, true), Some(Ok(rect(200))));
    let a = r.analyze();
    assert_eq!(a.changes, 1);
    assert_eq!(a.rows.iter().filter(|s| s.train).count(), 64);
    assert!(a.rows[..64].iter().all(|s| s.frozen_hid.is_none()));
    assert!(a.rows[64..128].iter().all(|s| s.frozen_hid == Some(0.)));
    assert_eq!(a.rows[128].mode, 'D');
    assert!(a.rows[128].changed);
    assert_eq!(a.rows[128].rolling_hid, Some(200.));
    assert_eq!(a.rows.last().unwrap().rolling_hid, Some(0.));
    let g = &a.groups[&(3, 22, true)];
    assert_eq!(g.selected, [160, 0, 0]);
    assert_eq!(p99(&g.errors[2]), Some(200.));
    assert_eq!(p99(&g.errors[1]), Some(0.));
}
#[test]
fn same_pixel_motion_is_counted_without_crossing_phases() {
    let mut r = Run::new([0; 4], 1., String::new(), 0);
    let mut p = samples(3, 0, true);
    p[1].pixel_x = Some(0);
    p[1].pixel_y = Some(0);
    p[1].himetric_x = Some(0);
    p[1].himetric_y = Some(0);
    p[2].contact = false;
    feed(&mut r, p, Some(Ok(rect(0))));
    let a = r.analyze();
    let g = &a.groups[&(1, 22, true)];
    assert_eq!((g.same_pixel, g.subpixel), (1, [1, 0]));
    assert_eq!(a.groups[&(1, 22, false)].same_pixel, 0);
}

#[test]
fn stale_rectangles_and_api_failures_are_observable() {
    let mut r = Run::new([0; 4], 1., String::new(), 1);
    let mut points = samples(2, 100, true);
    points[0].himetric_x = Some(100);
    feed(&mut r, points, Some(Ok(rect(0))));
    feed(&mut r, samples(1, 100, true), Some(Err(-1)));
    let a = r.analyze();
    let g = &a.groups[&(1, 22, true)];
    assert_eq!(g.selected, [0, 1, 2]);
    assert_eq!(g.missing_rects, 1);
    assert_eq!(g.errors[0].len(), 2);
    assert_eq!(p99(&g.errors[0]), Some(100.));
    assert_eq!(p99(&g.errors[2]), None);
    assert!(a.rows[2].rect_hid.is_none());
}
#[test]
fn late_packet_uses_receipt_time_and_csv_joins_are_stable() {
    let mut r = Run::new([50, 80, 900, 700], 1.5, "测试".into(), 0);
    let recv = r.start;
    r.mark(3);
    r.marks[1].recv_qpc = recv + 10;
    r.accept(Packet {
        recv,
        read: recv,
        publish: recv,
        thread: 1,
        data: Ok(samples(2, 0, true)),
        rects: Some(Ok(rect(0))),
    });
    feed(&mut r, samples(1, 300, false), Some(Err(-42)));
    r.accept(Packet {
        recv: recv + 11,
        read: recv + 11,
        publish: recv + 11,
        thread: 1,
        data: Err("read failed".into()),
        rects: None,
    });
    let a = r.analyze();
    assert_eq!(a.rows[0].mode, 'A');
    assert_eq!(a.rows[2].mode, 'D');
    let dir = r.save(&a, &std::env::temp_dir()).unwrap();
    for (name, n) in [
        ("samples", 3),
        ("errors", 3),
        ("markers", 2),
        ("batches", 3),
        ("summary", 12),
    ] {
        let mut file = csv::Reader::from_path(dir.join(format!("{name}.csv"))).unwrap();
        let rows = file.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(rows.len(), n);
        if name == "batches" {
            assert!(rows[1].iter().any(|v| v == "-42"));
            assert!(rows[2].iter().any(|v| v == "read failed"));
        }
    }
    for f in [
        "samples.csv",
        "errors.csv",
        "markers.csv",
        "batches.csv",
        "summary.csv",
        "report.txt",
    ] {
        fs::remove_file(dir.join(f)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
#[ignore = "requires local baseline and six earlier Tablet Bench logs"]
fn historical_holdout() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let load = |p: &Path| {
        csv::Reader::from_path(p)
            .unwrap()
            .deserialize::<PenSample>()
            .map(Result::unwrap)
            .filter(|s| s.contact)
            .collect::<Vec<_>>()
    };
    let train = load(&base.join("tablet-PointerRaw-1798336495518.csv"));
    let mut fits = [model::Fit::default(), model::Fit::default()];
    for p in &train {
        for (f, x) in fits.iter_mut().zip(model::coords(p)) {
            f.add(x.unwrap(), model::pixel(p))
        }
    }
    let mut residuals = [vec![], vec![]];
    let mut rolling = [vec![], vec![]];
    let mut n = 0;
    for entry in fs::read_dir(base.join("experiments")).unwrap() {
        let path = entry.unwrap().path();
        if !path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("1798337")
        {
            continue;
        }
        let mut recent = [model::Rolling::default(), model::Rolling::default()];
        let points = load(&path.join("samples.csv"));
        n += points.len();
        for p in points {
            for (i, x) in model::coords(&p).into_iter().enumerate() {
                let expected = model::pixel(&p);
                let pos = fits[i].transform().unwrap().apply(x.unwrap());
                residuals[i].push(model::error(pos, expected));
                if let Some(pos) = recent[i].observe(x, expected) {
                    rolling[i].push(model::error(pos, expected))
                }
            }
        }
    }
    assert_eq!((train.len(), n), (1734, 41404));
    for (name, rows) in [("fixed", &mut residuals), ("rolling", &mut rolling)] {
        for (i, v) in rows.iter_mut().enumerate() {
            v.sort_by(f64::total_cmp);
            eprintln!(
                "{name} {} {}/{} P99 {:.4} max {:.4} over1 {}",
                ["HID", "HM"][i],
                v.len(),
                n,
                p99(v).unwrap(),
                v.last().unwrap(),
                v.iter().filter(|x| **x > 1.).count()
            );
            if name == "fixed" {
                assert!(v.last().unwrap() < &0.65);
            }
        }
    }
}
