//! Optional local regression using the recorded Tablet Bench CSV, without
//! a window, tablet or access to its driver.
use stonenote_core::Canvas;

#[test]
#[ignore = "requires the local 2041-row Tablet Bench baseline"]
fn tablet_bench_baseline() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tablet-bench/tablet-PointerRaw-1798336495518.csv");
    let csv = std::fs::read_to_string(path).unwrap();
    let mut c = Canvas::default();
    let mut received = Vec::new();
    let mut remaining = 0;
    let mut batches = 0;
    for line in csv.lines().skip(1) {
        // The quoted HID descriptor is after all the numeric columns used here.
        let fields: Vec<_> = line.splitn(27, ',').collect();
        let number = |i: usize| fields[i].parse::<u64>().unwrap();
        if remaining == 0 {
            remaining = number(11);
            batches += 1;
        }
        remaining -= 1;
        assert_eq!(number(10), remaining);
        let id = number(8);
        if fields[22] == "true" {
            let pos = [fields[20].parse().unwrap(), fields[21].parse().unwrap()];
            let p = (number(23) - number(24)) as f64 / (number(25) - number(24)) as f64;
            received.push((number(3), pos, Some(p)));
            c.contact(id, number(3), pos, Some(p), false);
        } else {
            c.end(id)
        }
    }
    assert_eq!(
        (batches, remaining, received.len(), c.strokes().len()),
        (1120, 0, 1734, 2)
    );
    let actual: Vec<_> = c
        .strokes()
        .iter()
        .flat_map(|s| s.samples().iter().map(|p| (p.time, p.pos, p.pressure)))
        .collect();
    assert_eq!(actual, received);
}
