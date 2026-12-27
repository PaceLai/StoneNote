mod panel;
mod report;
use crate::{
    analysis::Stats,
    input::{
        now,
        probe::{self, Area, Packet, Probe},
    },
    sample::PenSample,
};
use eframe::egui;
pub use panel::Lab;
use serde::Serialize;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use windows::Win32::{Foundation::*, Graphics::Gdi::*, System::Threading::*};

const ORDER: &[u8; 16] = b"ABCDBDACCADBDCBA";
const WARM: u64 = 3;
const RECORD: u64 = 20;

fn cpu() -> Option<u64> {
    let mut t = [FILETIME::default(); 4];
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut t[0],
            &mut t[1],
            &mut t[2],
            &mut t[3],
        )
        .ok()?;
    }
    Some(
        t[2..]
            .iter()
            .map(|f| ((f.dwHighDateTime as u64) << 32) + f.dwLowDateTime as u64)
            .sum(),
    )
}
fn refresh(h: HWND) -> Option<u32> {
    unsafe {
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut m = MONITORINFOEXW::default();
        m.monitorInfo.cbSize = std::mem::size_of_val(&m) as u32;
        GetMonitorInfoW(monitor, &mut m.monitorInfo).ok().ok()?;
        let mut d = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        EnumDisplaySettingsW(
            windows::core::PCWSTR(m.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut d,
        )
        .ok()
        .ok()?;
        Some(d.dmDisplayFrequency)
    }
}
#[derive(Serialize)]
struct Batch {
    run_id: u64,
    batch_id: u64,
    phase: &'static str,
    owner_tid: u32,
    callback_tid: u32,
    recv_qpc: u64,
    read_qpc: u64,
    publish_qpc: u64,
    dequeue_qpc: u64,
    consume_qpc: Option<u64>,
    first_seq: u64,
    count: usize,
    history_count: Option<usize>,
    error: Option<String>,
}
#[derive(Serialize)]
struct Frame {
    run_id: u64,
    app_frame_id: usize,
    phase: &'static str,
    update_qpc: u64,
    take_qpc: u64,
    last_seq: Option<u64>,
    event_qpc: Option<u64>,
    contact: bool,
    paint_qpc: Option<u64>,
    #[serde(skip)]
    stamp: Arc<AtomicU64>,
}
struct Run {
    id: u64,
    slot: usize,
    mode: char,
    cap: u32,
    hz: u64,
    ui: u32,
    owner: u32,
    area: Area,
    display: Option<u32>,
    armed: u64,
    trigger: Option<u64>,
    start_cpu: Option<u64>,
    end_cpu: Option<u64>,
    finish: u64,
    samples: Vec<PenSample>,
    batches: Vec<Batch>,
    frames: Vec<Frame>,
    stats: Stats,
    max_drain: usize,
    reason: String,
}
impl Run {
    fn new(slot: usize, cap: u32, area: Area, owner: u32, display: Option<u32>) -> Self {
        let t = now();
        Self {
            id: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            slot,
            mode: ORDER[slot] as char,
            cap,
            hz: t.hz,
            ui: probe::tid(),
            owner,
            area,
            display,
            armed: t.qpc,
            trigger: None,
            start_cpu: cpu(),
            end_cpu: None,
            finish: 0,
            samples: Vec::with_capacity(12000),
            batches: Vec::with_capacity(10000),
            frames: Vec::with_capacity(6000),
            stats: Stats::default(),
            max_drain: 0,
            reason: String::new(),
        }
    }
    fn live(&self) -> bool {
        matches!(self.mode, 'A' | 'C')
    }
    fn phase(&self, q: u64) -> &'static str {
        match self.trigger {
            None => "waiting",
            Some(t) if q < t => "waiting",
            Some(t) if q < t + WARM * self.hz => "warmup",
            Some(t) if q < t + (WARM + RECORD) * self.hz => "record",
            _ => "after",
        }
    }
    fn accept(&mut self, p: Packet) {
        let dequeue_qpc = now().qpc;
        let id = self.batches.len() as u64 + 1;
        let first = self.samples.len();
        let mut error = None;
        match p.data {
            Ok(points) => {
                if self.trigger.is_none() && points.iter().any(|s| s.contact) {
                    self.trigger = Some(p.recv)
                }
                for mut s in points {
                    s.run_id = Some(self.id);
                    s.batch_id = Some(id);
                    s.sample_seq = Some(self.samples.len() as u64 + 1);
                    if self.live() {
                        self.stats.add(&s, self.samples.last(), self.armed);
                    }
                    self.samples.push(s);
                }
            }
            Err(e) => error = Some(e),
        }
        self.batches.push(Batch {
            run_id: self.id,
            batch_id: id,
            phase: self.phase(p.recv),
            owner_tid: self.owner,
            callback_tid: p.thread,
            recv_qpc: p.recv,
            read_qpc: p.read,
            publish_qpc: p.publish,
            dequeue_qpc,
            consume_qpc: None,
            first_seq: first as u64 + 1,
            count: self.samples.len() - first,
            history_count: self.samples.get(first).and_then(|s| s.history_count),
            error,
        });
    }
    fn drain(&mut self, p: &Probe, update: Option<u64>) {
        let before = self.batches.len();
        for packet in p.rx.try_iter() {
            self.accept(packet)
        }
        self.max_drain = self.max_drain.max(self.batches.len() - before);
        let Some(start) = update else { return };
        let take = now().qpc;
        let live = self.live();
        if live {
            for b in &mut self.batches[before..] {
                b.consume_qpc = Some(take);
            }
        }
        let latest = self.samples.last().filter(|_| live);
        self.frames.push(Frame {
            run_id: self.id,
            app_frame_id: self.frames.len() + 1,
            phase: self.phase(take),
            update_qpc: start,
            take_qpc: take,
            last_seq: latest.and_then(|s| s.sample_seq),
            event_qpc: latest.and_then(|s| s.event_qpc),
            contact: latest.is_some_and(|s| s.contact),
            paint_qpc: None,
            stamp: Arc::default(),
        });
    }
}
struct Active {
    probe: Probe,
    run: Run,
}
impl Active {
    fn open(
        ctx: &egui::Context,
        hwnd: HWND,
        slot: usize,
        cap: u32,
        area: Area,
    ) -> Result<Self, String> {
        let ctx = ctx.clone();
        let armed = now().qpc;
        let probe = Probe::open(
            area,
            matches!(ORDER[slot], b'C' | b'D'),
            Arc::new(move || ctx.request_repaint()),
        )?;
        let mut run = Run::new(slot, cap, area, probe.owner, refresh(hwnd));
        run.armed = armed;
        Ok(Self { probe, run })
    }
    fn stop(mut self, reason: &str) -> Run {
        self.run.finish = now().qpc;
        self.run.end_cpu = cpu();
        self.run.reason = reason.into();
        self.probe.stop();
        self.run.drain(&self.probe, None);
        for f in &mut self.run.frames {
            let q = f.stamp.load(Ordering::Acquire);
            f.paint_qpc = (q != 0).then_some(q);
        }
        self.run
    }
}
