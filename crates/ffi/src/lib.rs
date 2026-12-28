//! Only the UI thread owns a Session. The input thread sends owned packets
//! and signals a static wake function. No raw session pointer crosses threads.
use std::{
    collections::VecDeque,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
};
use stonenote_core::{Canvas, PageSize, Point, Stroke, StrokeId, Tool};
mod files;
mod pages;
mod settings;
use stonenote_ink::{Brush, Pipeline};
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
    stroke: Option<StrokeId>,
    brush: Brush,
    latest: Option<(i32, (i32, i32), f64)>,
    extrema: Option<(i32, i32)>,
}
impl Pressure {
    fn push(&mut self, stroke: &Stroke, reading: Option<(i32, (i32, i32), f64)>) {
        if self.stroke != Some(stroke.id()) {
            self.stroke = Some(stroke.id());
            self.brush = stroke.style().brush;
            self.extrema = None;
        }
        self.latest = reading;
        if let Some((raw, _, _)) = reading {
            let (low, high) = self.extrema.unwrap_or((raw, raw));
            self.extrema = Some((low.min(raw), high.max(raw)));
        }
    }
    fn summary(&self, pressure: stonenote_ink::Pressure) -> String {
        if self.stroke.is_none() {
            return "压感读数    等待落笔".into();
        }
        let pipeline = Pipeline {
            brush: self.brush,
            pressure,
            ..Default::default()
        };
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
// The preview keeps both documents alive, including their own camera and
// history. Only tool preferences follow F7.
fn switch_canvas(
    current: &mut Canvas,
    other: &mut Option<Canvas>,
    time: u64,
    extent: Point,
) -> bool {
    if current.has_contact() {
        return false;
    }
    let next = other.get_or_insert_with(|| {
        let mut paged = Canvas::paged(&[PageSize::A4]).expect("valid A4 page");
        files::configure_clock(&mut paged);
        paged.fit_first_page(time, extent);
        paged
    });
    next.set_pen_style(current.pen_style());
    next.set_tool(current.tool());
    std::mem::swap(current, next);
    true
}

struct Session {
    input: Input,
    input_suspended: bool,
    gpu: Renderer,
    canvas: Canvas,
    other: Option<Canvas>,
    journals: [stonenote_core::storage::recovery::Journal; 2],
    area: Area,
    dpi: f64,
    anchor: Option<Point>,
    cursor: Option<Point>,
    log: Vec<Record>,
    stats: Metrics,
    dirty: bool,
}
impl Session {
    fn tick(&mut self, op: i32, area: Area, dpi: f64, args: [f64; 3]) -> Result<i32, String> {
        let t = now();
        let c = &mut self.canvas;
        let old_cursor = (c.tool(), self.cursor);
        let old_layout = c.layout().id();
        let old_view = c.view;
        let resized = self.area != area || self.dpi != dpi;
        let m = &mut self.stats;
        let mut batches = 0;
        let mut latest = None;
        while let Ok(p) = self.input.rx.try_recv() {
            let take = now();
            // Showing/hiding the input HWND is asynchronous. Discard stale
            // pointer packets during a modal prompt, but keep driver errors.
            if self.input_suspended && !matches!(p.event, Event::Error(_) | Event::Ready(_)) {
                continue;
            }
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
                        self.cursor = (!pan && !s.cancelled).then_some(s.pos);
                        m.sample(&s);
                        let id = s.pointer as u64;
                        if s.down {
                            c.end(id)
                        }
                        if s.contact && !s.cancelled {
                            let pressure = s.normalized();
                            if c.contact(
                                id,
                                if s.qpc == 0 { p.recv } else { s.qpc },
                                s.pos,
                                pressure,
                                pan,
                            )
                            .is_some()
                            {
                                let reading = s
                                    .pressure
                                    .zip(s.range)
                                    .zip(pressure)
                                    .map(|((raw, range), p)| (raw, range, p));
                                m.pressure.push(
                                    c.strokes().last().expect("just wrote a stroke"),
                                    reading,
                                );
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
                Event::Hover(pos) => self.cursor = pos,
                Event::Mouse(pos, pan, up) => {
                    self.cursor = (!pan).then_some(pos);
                    self.anchor = Some(pos);
                    if up {
                        // Windows may coalesce the final mouse move into button-up.
                        if !pan && c.is_erasing(u64::MAX) {
                            c.contact(u64::MAX, p.recv, pos, None, false);
                            self.dirty = true;
                        }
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
                    self.cursor = None;
                    c.cancel();
                    m.last = None;
                }
                Event::Error(e) => {
                    self.cursor = None;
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
        if resized {
            if !self.input_suspended {
                self.input.set_area(Some(area));
            }
            self.gpu.resize(area[2] as u32, area[3] as u32);
            self.area = area;
            self.dpi = dpi;
            self.dirty = true;
        }
        let center = [area[2] as f64 / dpi / 2., area[3] as f64 / dpi / 2.];
        let extent = center.map(|v| 2. * v);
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
            4 => self.dirty |= c.clear_at(center),
            5 => {
                self.cursor = None;
                c.cancel();
                m.last = None
            }
            6 => self.dirty = true,
            7 => {
                let [x, y, steps] = args;
                self.anchor = Some([x, y]);
                c.zoom(now(), [x, y], c.view.zoom * 1.15f64.powf(steps));
                self.dirty = true
            }
            8 => self.dirty |= c.undo(),
            9 => self.dirty |= c.redo(),
            10 => {
                self.log.clear();
                *m = Metrics {
                    thread: m.thread,
                    ..Default::default()
                };
            }
            11..=13 => {
                let tool = if op == 11 {
                    Tool::Pen
                } else {
                    let diameter = args[2];
                    if !(4.0..=128.0).contains(&diameter) || diameter.fract() != 0.0 {
                        return Err("橡皮直径应为 4 到 128 之间的整数".into());
                    }
                    let diameter_dip = diameter as u16;
                    if op == 13 {
                        Tool::AreaEraser { diameter_dip }
                    } else {
                        Tool::StrokeEraser { diameter_dip }
                    }
                };
                if tool != c.tool() {
                    if matches!(c.tool(), Tool::Pen) || matches!(tool, Tool::Pen) {
                        self.cursor = None;
                        self.input.preview(tool != Tool::Pen);
                    }
                    c.set_tool(tool);
                }
            }
            // Consume queued samples with the old style first. No redraw:
            // neither the active stroke nor completed ink changes color.
            14 => settings::set_pen_color(c, args)?,
            15 => {
                if switch_canvas(c, &mut self.other, now(), extent) {
                    self.anchor = None;
                    self.dirty = true;
                }
            }
            16..=22 => {
                if pages::command(c, op, args, now(), extent) {
                    self.anchor = None;
                    self.dirty = true;
                }
            }
            _ => (),
        }
        let changed_layout = c.layout().id() != old_layout;
        if changed_layout && op != 15 {
            c.show_page(
                now(),
                extent,
                c.target_page(),
                stonenote_core::PageFit::KeepZoom,
            );
            self.anchor = None;
        }
        // Hover, leaving the canvas, resizing the eraser and switching back to
        // the pen can all change the overlay without changing the document.
        if old_cursor.0 != Tool::Pen || c.tool() != Tool::Pen {
            self.dirty |= old_cursor != (c.tool(), self.cursor);
        }
        if self.dirty && self.gpu.draw(c, dpi, self.cursor)? {
            m.frame(t);
            self.dirty = false
        }
        // Positive result bits mirror Native.FrameFlags. Only bit 0 needs a retry.
        Ok(i32::from(self.dirty)
            | (i32::from(c.can_undo()) << 1)
            | (i32::from(c.can_redo()) << 2)
            | (i32::from(c.layout().is_paged()) << 3)
            | (i32::from(changed_layout || old_view != c.view || resized) << 4)
            | (i32::from(c.is_modified()) << 5))
    }
    fn info(&self) -> String {
        let m = &self.stats;
        format!(
            "{}  ·  DX12\nPointer Raw  ·  线程 {}\n\n{}\n\n接触采样    {:.1} Hz\n最近一秒    {} 帧\n回调    {}    展开    {}\n接触    {}    无压感    {}\nHID / HIMETRIC / 像素\n{}  /  {}  /  {}\n\nP50  /  P95  /  P99    (ms)\n采样间隔    {}\n入口延迟    {}\n队列等待    {}\n取样年龄    {}\nCPU 帧耗时    {}\n\n单帧最多    {} 批\n可见笔迹    {} / {}\n本帧新增    {} 段\n读取错误    {}\n{}",
            self.gpu.adapter,
            m.thread,
            m.pressure.summary(self.canvas.pressure()),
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
            self.canvas.stroke_count(),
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
        let mut canvas = Canvas::default();
        files::configure_clock(&mut canvas);
        Ok(Box::into_raw(Box::new(Session {
            input,
            input_suspended: false,
            gpu,
            area,
            dpi: l.dpi,
            anchor: None,
            cursor: None,
            canvas,
            other: None,
            journals: Default::default(),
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
extern "C" fn sn_suspend_input(s: &mut Session, suspended: i32) {
    s.input_suspended = suspended != 0;
    s.input.set_area((!s.input_suspended).then_some(s.area));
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
    fn switching_preserves_independent_views_histories_and_common_tools() {
        let mut c = Canvas::default();
        let mut other = None;
        let mut switch = |c: &mut Canvas| switch_canvas(c, &mut other, 2, [640., 480.]);
        let id = c.contact(1, 1, [0.; 2], None, false).unwrap();
        assert!(!switch(&mut c));
        c.end(1);
        c.zoom(1, [1.; 2], 2.);
        let view = c.view;
        assert!(switch(&mut c));
        assert!(c.layout().is_paged());
        let fit = c.view;
        assert_eq!(c.at(2), fit);
        assert!(fit.zoom < 1.);
        assert!(!c.can_undo());
        let p = c.contact(2, 3, [320., 100.], None, false).unwrap();
        c.end(2);
        c.set_tool(Tool::AreaEraser { diameter_dip: 20 });
        assert!(switch(&mut c));
        assert_eq!(c.view, view);
        assert_eq!(c.strokes()[0].id(), id);
        assert_eq!(c.tool(), Tool::AreaEraser { diameter_dip: 20 });
        assert!(c.undo());
        assert!(switch(&mut c));
        assert_eq!(c.view, fit);
        assert_eq!(c.strokes_on(0)[0].id(), p);
        assert!(!c.can_redo());
    }

    #[test]
    fn pressure_panel_preserves_short_peaks_and_resets_for_next_stroke() {
        let mut p = Pressure::default();
        let mut canvas = Canvas::default();
        let tap = |canvas: &mut Canvas| {
            canvas.contact(1, 1, [0.; 2], None, false).unwrap();
            canvas.end(1);
        };
        tap(&mut canvas);
        let first = &canvas.strokes()[0];
        for raw in [100, 8000, 200] {
            p.push(first, Some((raw, (0, 8191), raw as f64 / 8191.0)));
        }
        assert_eq!(p.extrema, Some((100, 8000)));
        assert!(p.summary(canvas.pressure()).contains("HID 200"));
        tap(&mut canvas);
        p.push(&canvas.strokes()[1], Some((4096, (1, 8191), 0.5)));
        assert_eq!(p.extrema, Some((4096, 4096)));
        assert!(p.summary(canvas.pressure()).contains("6.600"));
        tap(&mut canvas);
        p.push(&canvas.strokes()[2], None);
        assert_eq!(p.extrema, None);
        assert!(p.summary(canvas.pressure()).contains("1.89"));
        canvas.set_pen_style(stonenote_core::StrokeStyle {
            brush: Brush::Fixed { width: 5. },
            ..Default::default()
        });
        assert!(p.summary(canvas.pressure()).contains("1.89"));
        tap(&mut canvas);
        p.push(&canvas.strokes()[3], None);
        assert!(p.summary(canvas.pressure()).contains("5.00"));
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
