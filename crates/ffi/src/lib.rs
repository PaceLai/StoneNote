//! Only the UI thread owns a Session. The input thread sends owned packets
//! and signals a static wake function. No raw session pointer crosses threads.
use std::{
    collections::VecDeque,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
};
use stonenote_core::{Canvas, Point};
mod settings;
use stonenote_ink::Pipeline;
use stonenote_platform_win::dx12::Renderer;
use stonenote_platform_win::input::{Area, Event, Input, Mapping, Sample, Wake, hz, now};

fn ms(t: u64, from: u64) -> f64 {
    (t as f64 - from as f64) * 1000. / hz() as f64
}
#[derive(Default)]
struct Series(VecDeque<f64>);
impl Series {
    fn add(&mut self, x: f64) {
        if self.0.len() == 2048 {
            self.0.pop_front();
        }
        self.0.push_back(x)
    }
    fn quantiles(&self) -> String {
        let mut a: Vec<_> = self.0.iter().copied().collect();
        a.sort_by(f64::total_cmp);
        if a.is_empty() {
            return "—".into();
        }
        let p = |percent: usize| a[(a.len() * percent).div_ceil(100) - 1];
        format!("{:.2}  /  {:.2}  /  {:.2}", p(50), p(95), p(99))
    }
}
// Update for every ink sample, even when the diagnostics panel is hidden.
// Key by actual stroke so a hover or a pan cannot overwrite the last reading.
#[derive(Default)]
struct Pressure {
    stroke: usize,
    latest: Option<(i32, (i32, i32), f64)>,
    extrema: Option<(i32, i32)>,
}
impl Pressure {
    fn push(&mut self, stroke: usize, reading: Option<(i32, (i32, i32), f64)>) {
        if self.stroke != stroke {
            self.stroke = stroke;
            self.extrema = None;
        }
        self.latest = reading;
        if let Some((raw, _, _)) = reading {
            let (low, high) = self.extrema.unwrap_or((raw, raw));
            self.extrema = Some((low.min(raw), high.max(raw)));
        }
    }
    fn summary(&self, pipeline: Pipeline) -> String {
        if self.stroke == 0 {
            return "压感读数    等待落笔".into();
        }
        let mut result = match self.latest {
            Some((raw, (min, max), p)) => format!(
                "最近落墨    HID {raw}    ({min}–{max})\n原始 {:.2}%    映射 {:.2}%\n文档笔宽    {:.3}",
                p * 100.0,
                pipeline.pressure.map(Some(p)).unwrap_or_default() * 100.,
                pipeline.width(Some(p))
            ),
            None => format!(
                "最近落墨    无有效压感    固定笔宽 {:.2}",
                pipeline.width(None)
            ),
        };
        if let Some((low, high)) = self.extrema {
            result.push_str(&format!("\n本笔原始范围    {low}–{high}"));
        }
        result
    }
}
#[derive(Default)]
struct Metrics {
    pressure: Pressure,
    thread: u32,
    callbacks: u64,
    rows: u64,
    contacts: u64,
    missing: u64,
    errors: u64,
    last_error: String,
    intervals: Series,
    entry: Series,
    queue: Series,
    age: Series,
    frames: Series,
    last: Option<(usize, u32, u64)>,
    present: VecDeque<u64>,
    modes: [u64; 3],
    peak: usize,
}
impl Metrics {
    fn sample(&mut self, s: &Sample) {
        self.rows += 1;
        if !s.contact || s.cancelled {
            self.last = None;
            return;
        }
        self.contacts += 1;
        self.modes[match s.mapping {
            Mapping::Hid => 0,
            Mapping::Himetric => 1,
            Mapping::Pixel => 2,
        }] += 1;
        self.missing += s.normalized().is_none() as u64;
        if let Some((device, id, t)) = self.last
            && !s.down
            && (device, id) == (s.device, s.pointer)
            && s.qpc >= t
        {
            self.intervals.add(ms(s.qpc, t))
        }
        self.last = (s.qpc > 0).then_some((s.device, s.pointer, s.qpc));
    }
    fn frame(&mut self, t: u64) {
        let n = now();
        self.frames.add(ms(n, t));
        self.present.push_back(n);
        while self.present.front().is_some_and(|p| n - *p >= hz()) {
            self.present.pop_front();
        }
    }
    fn fps(&self) -> usize {
        let t = now();
        self.present.iter().filter(|&&p| t - p < hz()).count()
    }
    fn rate(&self) -> f64 {
        let sum: f64 = self.intervals.0.iter().sum();
        if sum > 0. {
            self.intervals.0.len() as f64 * 1000. / sum
        } else {
            0.
        }
    }
}
struct Record {
    _recv: u64,
    _sample: Sample,
}
struct Session {
    input: Input,
    gpu: Renderer,
    canvas: Canvas,
    area: Area,
    dpi: f64,
    anchor: Option<Point>,
    log: Vec<Record>,
    stats: Metrics,
    dirty: bool,
}
impl Session {
    fn tick(&mut self, op: i32, area: Area, dpi: f64, wheel: [f64; 3]) -> Result<i32, String> {
        let t = now();
        let c = &mut self.canvas;
        let m = &mut self.stats;
        let mut batches = 0;
        let mut latest = None;
        while let Ok(p) = self.input.rx.try_recv() {
            let take = now();
            match p.event {
                Event::Pen(rows, pan) => {
                    batches += 1;
                    m.callbacks += 1;
                    m.queue.add(ms(take, p.publish));
                    if let Some(s) = rows.last()
                        && s.qpc != 0
                        && s.contact
                    {
                        latest = Some(s.qpc);
                        m.entry.add(ms(p.recv, s.qpc))
                    }
                    for s in rows {
                        self.anchor = Some(s.pos);
                        m.sample(&s);
                        let id = s.pointer as u64;
                        if s.down {
                            c.end(id)
                        }
                        if s.contact && !s.cancelled {
                            let pressure = s.normalized();
                            c.contact(
                                id,
                                if s.qpc == 0 { p.recv } else { s.qpc },
                                s.pos,
                                pressure,
                                pan,
                            );
                            if !pan {
                                let reading = s
                                    .pressure
                                    .zip(s.range)
                                    .zip(pressure)
                                    .map(|((raw, range), p)| (raw, range, p));
                                m.pressure.push(c.strokes.len(), reading);
                            }
                            self.dirty = true;
                        } else {
                            c.end(id)
                        }
                        if s.contact || s.cancelled || s.up {
                            self.log.push(Record {
                                _recv: p.recv,
                                _sample: s,
                            })
                        }
                    }
                }
                Event::Mouse(pos, pan, up) => {
                    self.anchor = Some(pos);
                    if up {
                        c.end(u64::MAX)
                    } else {
                        c.contact(u64::MAX, p.recv, pos, None, pan);
                        self.dirty = true
                    }
                }
                Event::Wheel(pos, steps) => {
                    self.anchor = Some(pos);
                    c.zoom(p.recv, pos, c.view.zoom * 1.15f64.powf(steps));
                    self.dirty = true
                }
                Event::Cancel => {
                    c.cancel();
                    m.last = None;
                }
                Event::Error(e) => {
                    c.cancel();
                    m.last = None;
                    m.errors += 1;
                    m.last_error = e;
                    if m.thread == 0 {
                        return Err(m.last_error.clone());
                    }
                }
                Event::Ready(tid) => m.thread = tid,
            }
        }
        m.peak = m.peak.max(batches);
        if let Some(q) = latest {
            m.age.add(ms(now(), q))
        }
        if self.area != area || self.dpi != dpi {
            self.input.resize(area);
            self.gpu.resize(area[2] as u32, area[3] as u32);
            self.area = area;
            self.dpi = dpi;
            self.dirty = true;
        }
        let center = [area[2] as f64 / dpi / 2., area[3] as f64 / dpi / 2.];
        match op {
            1..=3 => {
                let zoom = match op {
                    1 => c.view.zoom / 1.2,
                    2 => c.view.zoom * 1.2,
                    _ => 1.,
                };
                c.zoom(now(), self.anchor.unwrap_or(center), zoom);
                self.dirty = true;
            }
            4 => {
                c.clear();
                self.gpu.clear();
                self.log.clear();
                self.anchor = None;
                *m = Metrics {
                    thread: m.thread,
                    ..Default::default()
                };
                self.dirty = true
            }
            5 => {
                c.cancel();
                m.last = None
            }
            6 => self.dirty = true,
            7 => {
                let [x, y, steps] = wheel;
                self.anchor = Some([x, y]);
                c.zoom(now(), [x, y], c.view.zoom * 1.15f64.powf(steps));
                self.dirty = true
            }
            _ => (),
        }
        if self.dirty && self.gpu.draw(c, dpi)? {
            m.frame(t);
            self.dirty = false
        }
        Ok(self.dirty as i32)
    }
    fn info(&self) -> String {
        let m = &self.stats;
        format!(
            "{}  ·  DX12\nPointer Raw  ·  线程 {}\n\n{}\n\n接触采样    {:.1} Hz\n最近一秒    {} 帧\n回调    {}    展开    {}\n接触    {}    无压感    {}\nHID / HIMETRIC / 像素\n{}  /  {}  /  {}\n\nP50  /  P95  /  P99    (ms)\n采样间隔    {}\n入口延迟    {}\n队列等待    {}\n取样年龄    {}\nCPU 帧耗时    {}\n\n单帧最多    {} 批\n可见笔迹    {} / {}\n本帧新增    {} 段\n读取错误    {}\n{}",
            self.gpu.adapter,
            m.thread,
            m.pressure.summary(self.gpu.scene.ink),
            m.rate(),
            m.fps(),
            m.callbacks,
            m.rows,
            m.contacts,
            m.missing,
            m.modes[0],
            m.modes[1],
            m.modes[2],
            m.intervals.quantiles(),
            m.entry.quantiles(),
            m.queue.quantiles(),
            m.age.quantiles(),
            m.frames.quantiles(),
            m.peak,
            self.gpu.scene.visible,
            self.canvas.strokes.len(),
            self.gpu.scene.updated,
            m.errors,
            m.last_error
        )
    }
}
#[repr(C)]
pub struct Layout {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dpi: f64,
}
impl Layout {
    fn area(&self) -> Area {
        [self.x, self.y, self.w.max(1), self.h.max(1)]
    }
}
// The caller supplies a 2048-code-unit UTF-16 output buffer on every call.
fn output(out: *mut u16, text: &str) {
    let buf = unsafe { std::slice::from_raw_parts_mut(out, 2048) };
    let mut n = 0;
    for v in text.encode_utf16().take(2047) {
        buf[n] = v;
        n += 1
    }
    buf[n] = 0
}
fn guard<T>(out: *mut u16, fail: T, f: impl FnOnce() -> Result<T, String>) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(x)) => x,
        Ok(Err(e)) => {
            output(out, &e);
            fail
        }
        Err(e) => {
            let msg = e
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| e.downcast_ref::<&str>().copied())
                .unwrap_or("原生画布初始化失败");
            output(out, msg);
            fail
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn sn_open(
    parent: usize,
    panel: *mut c_void,
    l: &Layout,
    wake: Wake,
    out: *mut u16,
) -> *mut Session {
    guard(out, std::ptr::null_mut(), || {
        let area = l.area();
        let gpu = unsafe { Renderer::new(panel, area[2] as u32, area[3] as u32) }?;
        let input = Input::start(parent, area, wake)?;
        Ok(Box::into_raw(Box::new(Session {
            input,
            gpu,
            area,
            dpi: l.dpi,
            anchor: None,
            canvas: Canvas::default(),
            log: vec![],
            stats: Metrics::default(),
            dirty: true,
        })))
    })
}
#[unsafe(no_mangle)]
extern "C" fn sn_tick(
    s: &mut Session,
    op: i32,
    l: &Layout,
    x: f64,
    y: f64,
    steps: f64,
    zoom: &mut f64,
    out: *mut u16,
) -> i32 {
    guard(out, -1, || {
        let result = s.tick(op, l.area(), l.dpi, [x, y, steps])?;
        *zoom = s.canvas.view.zoom;
        if s.stats.errors > 0 {
            output(out, &s.stats.last_error)
        }
        Ok(result)
    })
}
#[unsafe(no_mangle)]
extern "C" fn sn_stats(s: &Session, out: *mut u16) {
    guard(out, (), || {
        output(out, &s.info());
        Ok(())
    })
}
#[unsafe(no_mangle)]
extern "C" fn sn_close(s: *mut Session) {
    if !s.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(s) })));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pressure_panel_preserves_short_peaks_and_resets_for_next_stroke() {
        let mut p = Pressure::default();
        for raw in [100, 8000, 200] {
            p.push(1, Some((raw, (0, 8191), raw as f64 / 8191.0)));
        }
        assert_eq!(p.extrema, Some((100, 8000)));
        assert!(p.summary(Pipeline::default()).contains("HID 200"));
        p.push(2, Some((4096, (1, 8191), 0.5)));
        assert_eq!(p.extrema, Some((4096, 4096)));
        assert!(p.summary(Pipeline::default()).contains("6.600"));
        p.push(3, None);
        assert_eq!(p.extrema, None);
        assert!(p.summary(Pipeline::default()).contains("1.89"));
    }
    #[test]
    fn nearest_rank() {
        let mut s = Series::default();
        for i in (1..=100).rev() {
            s.add(i as f64)
        }
        assert_eq!(s.quantiles(), "50.00  /  95.00  /  99.00");
    }
}
