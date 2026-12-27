//! Coordinate experiment. All diagnostics use the same delivered samples.
//! OS rectangle queries are opt-in and never run in the A-D latency lab.
mod model;
mod panel;
mod report;
#[cfg(test)]
mod tests;
use crate::{
    input::{
        now,
        probe::{Area, Packet, Probe, Rects},
    },
    sample::PenSample,
};
pub use panel::Lab;
use serde::Serialize;
use std::collections::HashMap;

const NAMES: [&str; 5] = ["A 普通", "B 精确", "C 精确移区", "D 悬停切换", "E 自定义"];
const TIPS: [&str; 5] = [
    "使用普通模式，在白区内画大 8 字约 5 秒。准备切换时先按 4。",
    "确认已开启精确模式。在可达范围内画 8 字和斜线，保持约 5 秒。",
    "确认精确区域已移到另一位置。重复画 8 字，用来检查位置偏移。",
    "保持悬停并缓慢移动，切换驱动模式。切换完成后按 1、2 或 3 标记新模式。",
    "使用自定义映射或另一台显示器。在当前窗口内画 8 字约 5 秒。",
];
fn letter(mode: usize) -> char {
    (b'A' + mode as u8) as char
}

#[derive(Serialize)]
struct Mark {
    segment: usize,
    mode: char,
    recv_qpc: u64,
}
struct Batch {
    id: u64,
    segment: usize,
    recv: u64,
    publish: u64,
    rects: Option<Result<Rects, i32>>,
    error: Option<String>,
    range: std::ops::Range<usize>,
}
struct Run {
    area: Area,
    dpi: f32,
    note: String,
    start: u64,
    hz: u64,
    marks: Vec<Mark>,
    batches: Vec<Batch>,
    samples: Vec<PenSample>,
    counts: Vec<[usize; 2]>,
    errors: usize,
    rect_errors: usize,
    end: u64,
    reason: String,
}
impl Run {
    fn new(area: Area, dpi: f32, note: String, mode: usize) -> Self {
        let t = now();
        Self {
            area,
            dpi,
            note,
            start: t.qpc,
            hz: t.hz,
            marks: vec![Mark {
                segment: 1,
                mode: letter(mode),
                recv_qpc: t.qpc,
            }],
            counts: vec![[0; 2]],
            batches: vec![],
            samples: vec![],
            errors: 0,
            rect_errors: 0,
            end: 0,
            reason: String::new(),
        }
    }
    fn mark(&mut self, mode: usize) {
        self.marks.push(Mark {
            segment: self.marks.len() + 1,
            mode: letter(mode),
            recv_qpc: now().qpc,
        });
        self.counts.push([0; 2]);
    }
    fn accept(&mut self, p: Packet) {
        let segment = self.marks.partition_point(|m| m.recv_qpc <= p.recv).max(1);
        let id = 1 + self.batches.len() as u64;
        let first = self.samples.len();
        let mut error = None;
        match p.data {
            Ok(points) => {
                if !matches!(p.rects, Some(Ok(_))) {
                    self.rect_errors += 1;
                }
                for mut s in points {
                    self.counts[segment - 1][usize::from(s.contact)] += 1;
                    s.sample_seq = Some(self.samples.len() as u64 + 1);
                    s.batch_id = Some(id);
                    s.run_id = Some(self.start);
                    self.samples.push(s);
                }
            }
            Err(e) => {
                self.errors += 1;
                error = Some(e);
            }
        }
        self.batches.push(Batch {
            id,
            segment,
            recv: p.recv,
            publish: p.publish,
            rects: p.rects,
            error,
            range: first..self.samples.len(),
        });
    }
    fn drain(&mut self, probe: &Probe) {
        for packet in probe.rx.try_iter() {
            self.accept(packet)
        }
    }
}

#[derive(Default)]
struct Device {
    // Build a frozen reference from the first half of the first A segment.
    reference: [model::Fit; 2],
    recent: [model::Rolling; 2],
    prev: Option<Rects>,
    trained: usize,
}
#[derive(Default)]
struct Group {
    total: usize,
    same_pixel: usize,
    subpixel: [usize; 2],
    switches: usize,
    selected: [usize; 3],
    errors: [Vec<f64>; 6],
    missing_rects: usize,
    fits: [model::Fit; 2],
    lo: model::Point,
    hi: model::Point,
}
const METHODS: [&str; 6] = [
    "rect_hid",
    "rect_hm",
    "frozen_hid",
    "frozen_hm",
    "rolling_hid",
    "rolling_hm",
];
#[derive(Serialize)]
struct PointResult {
    sample_seq: u64,
    batch_id: u64,
    segment: usize,
    mode: char,
    device: usize,
    contact: bool,
    train: bool,
    changed: bool,
    chosen: &'static str,
    rect_hid: Option<f64>,
    rect_hm: Option<f64>,
    frozen_hid: Option<f64>,
    frozen_hm: Option<f64>,
    rolling_hid: Option<f64>,
    rolling_hm: Option<f64>,
}
type GroupKey = (usize, usize, bool);
#[derive(Default)]
struct Analysis {
    rows: Vec<PointResult>,
    groups: std::collections::BTreeMap<GroupKey, Group>,
    changes: usize,
}

impl Run {
    fn analyze(&self) -> Analysis {
        let mut out = Analysis::default();
        let first_a = self.marks.iter().find(|m| m.mode == 'A').map(|m| m.segment);
        let mut sizes = HashMap::<usize, usize>::new();
        for b in &self.batches {
            if Some(b.segment) == first_a {
                for s in &self.samples[b.range.clone()] {
                    if s.contact {
                        *sizes.entry(s.device).or_default() += 1;
                    }
                }
            }
        }
        let mut devices = HashMap::<usize, Device>::new();
        let mut previous: Option<(usize, &PenSample, usize)> = None;
        for b in &self.batches {
            if b.error.is_some() {
                previous = None;
            }
            let rects = b.rects.and_then(Result::ok);
            let mode = self.marks[b.segment - 1].mode;
            for s in &self.samples[b.range.clone()] {
                let dev = devices.entry(s.device).or_default();
                let changed =
                    rects.is_some_and(|r| dev.prev.replace(r).is_some_and(|prev| prev != r));
                out.changes += usize::from(changed);
                let pixel = model::pixel(s);
                let raw = model::coords(s);
                let train_n = sizes.get(&s.device).copied().unwrap_or_default() / 2;
                let train = Some(b.segment) == first_a && s.contact && dev.trained < train_n;
                let pred = model::system(s, rects);
                let mut errors = [None; 6];
                let g = out
                    .groups
                    .entry((b.segment, s.device, s.contact))
                    .or_default();
                if g.total == 0 {
                    g.lo = pixel;
                    g.hi = pixel;
                }
                for i in 0..2 {
                    g.lo[i] = g.lo[i].min(pixel[i]);
                    g.hi[i] = g.hi[i].max(pixel[i]);
                    errors[i] = pred[i].map(|p| model::error(p, pixel));
                    if let Some(x) = raw[i] {
                        g.fits[i].add(x, pixel);
                        if train {
                            dev.reference[i].add(x, pixel);
                        } else if train_n > 0 && dev.trained == train_n {
                            errors[2 + i] = dev.reference[i]
                                .transform()
                                .map(|f| model::error(f.apply(x), pixel));
                        }
                    }
                    errors[4 + i] = dev.recent[i]
                        .observe(raw[i], pixel)
                        .map(|p| model::error(p, pixel));
                }
                dev.trained += usize::from(train);
                let choice = errors[..2]
                    .iter()
                    .position(|e| e.is_some_and(|v| v <= 1.))
                    .unwrap_or(2);
                // Only compare adjacent rows inside one continuous pointer phase.
                if let Some((seg, prev, old)) = previous
                    && seg == b.segment
                    && prev.device == s.device
                    && prev.pointer_id == s.pointer_id
                    && prev.contact == s.contact
                    && s.flags & windows::Win32::UI::Input::Pointer::POINTER_FLAG_DOWN.0 == 0
                {
                    g.switches += usize::from(old != choice);
                    if model::pixel(prev) == pixel {
                        g.same_pixel += 1;
                        for (i, (x, y)) in model::coords(prev).into_iter().zip(raw).enumerate() {
                            g.subpixel[i] += usize::from(x.zip(y).is_some_and(|(a, b)| a != b));
                        }
                    }
                }
                previous = Some((b.segment, s, choice));
                g.selected[choice] += 1;
                g.total += 1;
                g.missing_rects += usize::from(rects.is_none());
                for (dst, e) in g.errors.iter_mut().zip(errors) {
                    if let Some(e) = e {
                        dst.push(e)
                    }
                }
                out.rows.push(PointResult {
                    sample_seq: s.sample_seq.unwrap(),
                    batch_id: b.id,
                    segment: b.segment,
                    mode,
                    device: s.device,
                    contact: s.contact,
                    train,
                    changed,
                    chosen: ["hid", "hm", "pixel"][choice],
                    rect_hid: errors[0],
                    rect_hm: errors[1],
                    frozen_hid: errors[2],
                    frozen_hm: errors[3],
                    rolling_hid: errors[4],
                    rolling_hm: errors[5],
                });
            }
        }
        for g in out.groups.values_mut() {
            for v in &mut g.errors {
                v.sort_by(f64::total_cmp)
            }
        }
        out
    }
}
fn p99(sorted: &[f64]) -> Option<f64> {
    sorted
        .get((sorted.len() * 99).div_ceil(100).checked_sub(1)?)
        .copied()
}
