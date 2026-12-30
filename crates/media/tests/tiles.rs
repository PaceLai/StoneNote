mod support;
use std::{sync::mpsc, time::Duration};
use stonenote_core::media::{Kind, Resource, Source};
use stonenote_media::{
    Limits, decode,
    tiles::{EDGE, Tile, Worker},
};

fn worker() -> (Worker, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (
        Worker::new(move || {
            let _ = tx.send(());
        })
        .unwrap(),
        rx,
    )
}

fn source(bytes: Vec<u8>, pages: u32) -> Source {
    Resource::new(Kind::Pdf { pages }, bytes)
        .unwrap()
        .source(0)
        .unwrap()
}

#[test]
fn one_outstanding_request_cancel_and_recover_after_error() {
    let (mut w, rx) = worker();
    let s = source(support::pdf(), 2);
    let tile = Tile::visible([640, 1280], [[0.; 2], [1.; 2]])
        .next()
        .unwrap();
    let wait = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(w.submit(&s, Some(tile)));
    assert!(!w.submit(&s, Some(tile)));
    wait();
    w.cancel();
    assert!(w.poll().is_empty());
    assert_eq!(w.cached_bytes(), 0);
    assert!(w.submit(&source(support::pdf(), 3), None));
    wait();
    assert_eq!(w.poll()[0].1, Err(stonenote_media::Error::PageCount));
    assert!(w.submit(&s, None));
    wait();
    assert_eq!(w.poll()[0].1, Ok([80., 160.]));
}

fn compare(s: &Source, scale: f64) -> (u8, usize, usize) {
    let r = decode(s, scale, Limits::default()).unwrap();
    let [w, h] = r.size();
    let (mut worker, rx) = worker();
    let (mut max, mut over, mut seams) = (0, 0, 0);
    let mut count = 0;
    for t in Tile::visible(r.size(), [[0.; 2], [1.; 2]]) {
        assert!(worker.submit(s, Some(t)));
        rx.recv_timeout(Duration::from_secs(30)).unwrap();
        let (key, result) = worker.poll()[0];
        assert_eq!(result.unwrap(), r.extent());
        assert!(worker.cached_bytes() <= 32 << 20);
        let pixels = worker.pixels(key).unwrap();
        assert!(pixels.len() <= 1 << 20);
        assert_eq!(pixels.len(), t.bytes());
        let [[l, top], [right, bottom]] = t.interior();
        let [[x0, y0], [stride, _]] = t.window();
        for y in top..bottom {
            for x in l..right {
                let i = ((y * w + x) * 4) as usize;
                let j = (((y - y0) * stride + x - x0) * 4) as usize;
                let d = (0..4)
                    .map(|k| pixels[j + k].abs_diff(r.pixels()[i + k]))
                    .max()
                    .unwrap();
                max = max.max(d);
                count += 1;
                if d > 1 {
                    over += 1;
                    let near = |n: u32, len: u32| {
                        (n >= EDGE && n % EDGE < 2)
                            || (n % EDGE >= EDGE - 2 && (n / EDGE + 1) * EDGE < len)
                    };
                    seams += usize::from(near(x, w) || near(y, h));
                }
            }
        }
    }
    assert_eq!(count, w * h);
    eprintln!("{w}x{h}: max={max}, over_one={over}, seam_over_one={seams}");
    (max, over, seams)
}

#[test]
fn tiled_rotated_pdf_matches_reference_and_culls() {
    let s = source(support::pdf(), 2);
    assert_eq!(compare(&s, 8.), (0, 0, 0));
    assert_eq!(compare(&s, 32.).1, 0);
    assert_eq!(
        Tile::visible([2032, 2032], [[0.25, 0.5], [0.5, 0.75]]).count(),
        1
    );
}

#[test]
#[ignore = "trusted local scanned PDF"]
fn local_scan() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../out/media-bench/tmp/pdfs/scan.pdf");
    let s = source(std::fs::read(path).unwrap(), 1);
    let [w, h] = decode(&s, 1., Limits::default()).unwrap().extent();
    assert_eq!(compare(&s, 2048. / w.max(h)), (0, 0, 0));
    for edge in [3072., 4096.] {
        assert_eq!(compare(&s, edge / w.max(h)), (0, 0, 0));
    }
}
