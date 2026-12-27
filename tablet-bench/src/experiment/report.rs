use super::*;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
#[derive(Serialize, Clone)]
pub(super) struct Summary {
    run_id: u64,
    pub slot: usize,
    pub mode: char,
    pub cap: u32,
    round: usize,
    build: &'static str,
    display_hz: Option<u32>,
    vsync: bool,
    ui_tid: u32,
    owner_tid: u32,
    thread_errors: usize,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    qpc_hz: u64,
    armed: u64,
    contact_start: Option<u64>,
    record_start: Option<u64>,
    record_end: Option<u64>,
    finish: u64,
    reason: String,
    pub valid: bool,
    pub samples: usize,
    pub batches: usize,
    pub contact_points: usize,
    contact_batches: usize,
    pub errors: usize,
    pub lifts: usize,
    device_changes: usize,
    malformed: usize,
    missing_qpc: usize,
    clock_reversals: usize,
    pub hz: Option<f64>,
    interval_p99_ms: Option<f64>,
    max_ms: Option<f64>,
    over_10ms: usize,
    pub latest_p99_ms: Option<f64>,
    latest_p50_ms: Option<f64>,
    latest_p95_ms: Option<f64>,
    all_contact_p99_ms: Option<f64>,
    all_samples_p99_ms: Option<f64>,
    history_span_p99_ms: Option<f64>,
    read_p99_ms: Option<f64>,
    publish_p99_ms: Option<f64>,
    queue_p99_ms: Option<f64>,
    publish_to_take_p99_ms: Option<f64>,
    peak_pending_batches: usize,
    pub age_p99_ms: Option<f64>,
    paint_age_p99_ms: Option<f64>,
    cpu_one_core_pct: Option<f64>,
    frames: usize,
    pub fps: f64,
    repeat_frames: usize,
    batches_one: usize,
    batches_two: usize,
    batches_three_plus: usize,
    max_drain_batches: usize,
    negative_latency: usize,
}
fn pct(v: &[f64], p: usize) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut sorted = v.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(sorted[(p * sorted.len()).div_ceil(100) - 1])
}
impl Run {
    pub(super) fn summary(&self) -> Summary {
        let ms = |end: u64, start: u64| (end as f64 - start as f64) * 1000. / self.hz as f64;
        let mut intervals = vec![];
        let mut latest = vec![];
        let mut all = vec![];
        let mut every = vec![];
        let mut span = vec![];
        let mut read = vec![];
        let mut publish = vec![];
        let mut queue = vec![];
        let mut to_take = vec![];
        // Reconstruct backlog offline using pre-send and post-receive QPC.
        let mut first_pending = 0;
        let mut peak = 0;
        for (i, b) in self.batches.iter().enumerate() {
            while first_pending < i && self.batches[first_pending].dequeue_qpc <= b.publish_qpc {
                first_pending += 1
            }
            peak = peak.max(i + 1 - first_pending);
        }
        let mut lifts = 0;
        let mut changes = 0;
        let mut malformed = 0;
        let mut missing = 0;
        let mut backwards = 0;
        let mut samples = 0;
        let mut contacts = 0;
        let mut contact_batches = 0;
        let mut prev: Option<&PenSample> = None;
        let mut counts = [0; 4];
        for b in self.batches.iter().filter(|b| b.phase == "record") {
            counts[b.count.min(3)] += 1;
            let offset = b.first_seq as usize - 1;
            let points = &self.samples[offset..offset + b.count];
            samples += b.count;
            let Some(last) = points.last() else {
                prev = None;
                continue;
            };
            read.push(ms(b.read_qpc, b.recv_qpc));
            publish.push(ms(b.publish_qpc, b.recv_qpc));
            queue.push(ms(b.dequeue_qpc, b.publish_qpc));
            if let Some(u) = b.consume_qpc {
                to_take.push(ms(u, b.publish_qpc))
            }
            let steady = points.iter().all(|s| s.contact);
            if steady {
                contact_batches += 1;
                if let Some(q) = last.event_qpc {
                    latest.push(ms(b.recv_qpc, q))
                }
            }
            for (i, s) in points.iter().enumerate() {
                if s.history_count != Some(points.len())
                    || s.history_index != Some(points.len() - 1 - i)
                {
                    malformed += 1
                }
                if let Some(q) = s.event_qpc {
                    every.push(ms(b.recv_qpc, q));
                    if steady {
                        all.push(ms(b.recv_qpc, q));
                        if let Some(l) = last.event_qpc {
                            span.push(ms(l, q))
                        }
                    }
                } else {
                    missing += 1
                }
                if s.contact {
                    contacts += 1
                }
                if let Some(a) = prev {
                    if a.device != s.device || a.pointer_id != s.pointer_id {
                        changes += 1
                    } else if a.contact && !s.contact {
                        lifts += 1
                    } else if a.contact
                        && s.contact
                        && let (Some(x), Some(y)) = (a.event_qpc, s.event_qpc)
                    {
                        if y >= x {
                            intervals.push(ms(y, x))
                        } else {
                            backwards += 1
                        }
                    }
                }
                prev = Some(s)
            }
        }
        let mut age = vec![];
        let mut paint = vec![];
        let mut frames = 0;
        let mut repeated = 0;
        let mut prior = None;
        for f in self.frames.iter().filter(|f| f.phase == "record") {
            frames += 1;
            if f.contact
                && let Some(q) = f.event_qpc
            {
                age.push(ms(f.take_qpc, q));
                if let Some(t) = f.paint_qpc {
                    paint.push(ms(t, q))
                }
                if prior == f.last_seq {
                    repeated += 1
                }
            }
            prior = f.last_seq;
        }
        let duration = intervals.iter().sum::<f64>();
        let errors = self.batches.iter().filter(|b| b.error.is_some()).count();
        let thread_errors = self
            .batches
            .iter()
            .filter(|b| b.callback_tid != self.owner)
            .count();
        let valid = self.reason == "complete"
            && duration >= RECORD as f64 * 950.
            && contacts == samples
            && errors + thread_errors + malformed + missing + backwards + changes == 0
            && (!self.live() || !age.is_empty());
        Summary {
            run_id: self.id,
            slot: self.slot + 1,
            round: self.slot / 4 + 1,
            mode: self.mode,
            cap: self.cap,
            display_hz: self.display,
            vsync: true,
            build: env!("CARGO_PKG_VERSION"),
            ui_tid: self.ui,
            owner_tid: self.owner,
            thread_errors,
            left: self.area[0],
            top: self.area[1],
            width: self.area[2],
            height: self.area[3],
            qpc_hz: self.hz,
            armed: self.armed,
            contact_start: self.trigger,
            record_start: self.trigger.map(|q| q + WARM * self.hz),
            record_end: self.trigger.map(|q| q + (WARM + RECORD) * self.hz),
            finish: self.finish,
            reason: self.reason.clone(),
            valid,
            samples,
            batches: counts.iter().sum(),
            contact_points: contacts,
            contact_batches,
            errors,
            lifts,
            device_changes: changes,
            malformed,
            missing_qpc: missing,
            clock_reversals: backwards,
            hz: (duration > 0.).then_some(1000. * intervals.len() as f64 / duration),
            interval_p99_ms: pct(&intervals, 99),
            max_ms: pct(&intervals, 100),
            over_10ms: intervals.iter().filter(|&&d| d > 10.).count(),
            latest_p99_ms: pct(&latest, 99),
            latest_p50_ms: pct(&latest, 50),
            latest_p95_ms: pct(&latest, 95),
            all_contact_p99_ms: pct(&all, 99),
            all_samples_p99_ms: pct(&every, 99),
            history_span_p99_ms: pct(&span, 99),
            read_p99_ms: pct(&read, 99),
            publish_p99_ms: pct(&publish, 99),
            queue_p99_ms: pct(&queue, 99),
            publish_to_take_p99_ms: pct(&to_take, 99),
            peak_pending_batches: peak,
            age_p99_ms: pct(&age, 99),
            paint_age_p99_ms: pct(&paint, 99),
            cpu_one_core_pct: self
                .start_cpu
                .zip(self.end_cpu)
                .map(|(a, b)| (b - a) as f64 / 100. / ms(self.finish, self.armed)),
            frames,
            fps: frames as f64 / RECORD as f64,
            repeat_frames: repeated,
            batches_one: counts[1],
            batches_two: counts[2],
            batches_three_plus: counts[3],
            max_drain_batches: self.max_drain,
            negative_latency: every.iter().filter(|&&v| v < 0.).count(),
        }
    }
    pub(super) fn save(&self, root: &Path, summary: &Summary) -> io::Result<PathBuf> {
        fn write(path: PathBuf, values: &[impl Serialize]) -> io::Result<()> {
            let mut writer = csv::Writer::from_writer(fs::File::create_new(path)?);
            for v in values {
                writer.serialize(v)?
            }
            writer.flush()
        }
        fs::create_dir_all(root)?;
        let dir = root.join(format!(
            "{}-{:02}-{}-{}",
            self.id,
            self.slot + 1,
            self.mode,
            now().qpc
        ));
        fs::create_dir(&dir)?;
        write(dir.join("samples.csv"), &self.samples)?;
        write(dir.join("batches.csv"), &self.batches)?;
        write(dir.join("frames.csv"), &self.frames)?;
        write(dir.join("summary.csv"), std::slice::from_ref(summary))?;
        Ok(dir)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::Backend;
    #[test]
    fn phases_and_integrity() {
        let mut r = Run::new(1, 0, [0; 4], probe::tid(), None);
        r.hz = 300000;
        r.armed = 300000;
        r.reason = "complete".into();
        for i in 0..=6900 {
            let recv = r.armed + i * 1000;
            let sample = PenSample {
                backend: Backend::PointerRaw,
                recv_qpc: recv,
                qpc_hz: r.hz,
                event_qpc: Some(recv - 600),
                contact: true,
                history_count: Some(1),
                history_index: Some(0),
                ..Default::default()
            };
            r.accept(Packet {
                rects: None,
                recv,
                read: recv + 10,
                publish: recv + 12,
                thread: r.owner,
                data: Ok(vec![sample]),
            });
        }
        r.finish = r.armed + 23 * r.hz;
        assert_eq!(r.batches[899].phase, "warmup");
        assert_eq!(r.batches[900].phase, "record");
        assert_eq!(r.batches[6900].phase, "after");
        let s = r.summary();
        assert!(s.valid);
        assert_eq!(s.samples, 6000);
        assert!((s.hz.unwrap() - 300.).abs() < 1e-6);
        assert_eq!(s.latest_p99_ms, Some(2.));
        assert!(s.age_p99_ms.is_none());
        r.samples[1100].contact = false;
        assert!(!r.summary().valid);
        r.samples[1100].contact = true;
        r.batches[1300].callback_tid = 0;
        assert!(!r.summary().valid);
    }
    #[test]
    #[ignore = "set BENCH_REPLAY to the legacy Pointer Raw capture"]
    fn replay_baseline() {
        let mut csv = csv::Reader::from_path(std::env::var("BENCH_REPLAY").unwrap()).unwrap();
        let samples = csv
            .deserialize::<PenSample>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let mut r = Run::new(1, 0, [0; 4], probe::tid(), None);
        r.hz = samples[0].qpc_hz;
        r.armed = samples[0].recv_qpc - 3 * r.hz;
        r.trigger = Some(r.armed);
        for points in samples.chunk_by(|a, b| a.recv_qpc == b.recv_qpc) {
            let recv = points[0].recv_qpc;
            r.accept(Packet {
                rects: None,
                recv,
                read: recv,
                publish: recv,
                thread: r.owner,
                data: Ok(points.to_vec()),
            });
        }
        r.finish = samples.last().unwrap().recv_qpc;
        r.reason = "replay".into();
        let s = r.summary();
        eprintln!(
            "{} points {} batches {} contact batches, latest P99 {:?}, all P99 {:?}, Hz {:?}",
            s.samples, s.batches, s.contact_batches, s.latest_p99_ms, s.all_samples_p99_ms, s.hz
        );
        assert!(!s.valid);
        assert_eq!((s.samples, s.batches, s.contact_batches), (2041, 1120, 949));
        assert_eq!(s.latest_p99_ms, Some(4.0466));
        assert_eq!(s.all_samples_p99_ms, Some(6.6067));
        assert_eq!(s.malformed, 0);
        let path = r.save(&std::env::temp_dir(), &s).unwrap();
        for (file, count) in [("samples", 2041), ("batches", 1120), ("summary", 1)] {
            let mut reader = csv::Reader::from_path(path.join(format!("{file}.csv"))).unwrap();
            assert_eq!(
                reader
                    .records()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap()
                    .len(),
                count
            )
        }
        for (a, b) in csv::Reader::from_path(path.join("samples.csv"))
            .unwrap()
            .deserialize::<PenSample>()
            .zip(samples)
        {
            let a = a.unwrap();
            assert_eq!(a.hid_properties, b.hid_properties);
            assert_eq!(
                (a.event_qpc, a.recv_qpc, a.pressure),
                (b.event_qpc, b.recv_qpc, b.pressure)
            )
        }
        for file in ["summary", "samples", "batches", "frames"] {
            fs::remove_file(path.join(format!("{file}.csv"))).unwrap()
        }
        fs::remove_dir(path).unwrap();
    }
}
