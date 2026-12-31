//! Only the UI thread owns a Session. The input thread sends owned packets
//! and signals a static wake function. No raw session pointer crosses threads.
use std::{
    collections::VecDeque,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use stonenote_core::{Stroke, StrokeId, Tool};
use stonenote_session::{
    Command, Phase, Pointer, PointerSample, PointerTool, Session as EditSession, Tilt,
    media::ObjectAction,
};
mod files;
mod pages;
#[cfg(feature = "floating-probe")]
mod probe;
mod settings;
use stonenote_ink::{Brush, Pipeline};
use stonenote_platform_win::dx12::Renderer;
use stonenote_platform_win::input::{Area, Cursor, Event, Input, Mapping, Sample, Wake, hz, now};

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
    effective: Option<f64>,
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
        self.effective = stroke.samples().last().and_then(|s| s.pressure);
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
            Some((raw, (min, max), p)) => {
                let effective = self.effective.unwrap_or(p);
                format!(
                    "最近落墨    HID {raw}    ({min}–{max})\n原始 {:.2}%    映射 {:.2}%\n文档笔宽    {:.3}",
                    p * 100.0,
                    pipeline.pressure.map(Some(effective)).unwrap_or_default() * 100.,
                    pipeline.width(Some(effective))
                )
            }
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
    last_down: Option<(&'static str, &'static str, &'static str)>,
    barrel_contacts: u64,
    mouse_downs: u64,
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
    presents: u64,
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
        self.barrel_contacts += u64::from(s.barrel);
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
        self.presents += 1;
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
fn pen_sample(s: &Sample, received: u64, pan: bool) -> PointerSample {
    PointerSample {
        pointer: Pointer {
            device: s.device as u64,
            id: s.pointer as u64,
            tool: if s.eraser {
                PointerTool::Eraser
            } else {
                PointerTool::Pen
            },
        },
        phase: if s.down {
            Phase::Down
        } else if s.up {
            Phase::Up
        } else {
            Phase::Update
        },
        time: if s.qpc == 0 { received } else { s.qpc },
        pos: s.pos,
        pressure: s.normalized(),
        tilt: s.tilt_degrees().map(Tilt::AxesDegrees),
        in_contact: s.contact,
        cancelled: s.cancelled,
        buttons: stonenote_session::PenButtons {
            primary: s.barrel,
            secondary: false,
        },
        pan,
    }
}

struct Record {
    _recv: u64,
    _sample: Sample,
}
// A completion can race with present. Consume the signal before drawing,
// independently of the edit session's redraw bit. The static WinUI callback
// only posts to the dispatcher and coalesces input and media notifications.
struct MediaWake {
    ready: AtomicBool,
    post: Wake,
}
impl MediaWake {
    fn notify(&self) {
        if !self.ready.swap(true, Ordering::Release) {
            (self.post)();
        }
    }
    fn take(&self) -> bool {
        self.ready.swap(false, Ordering::Acquire)
    }
}

struct Session {
    media: Arc<MediaWake>,
    input: Input,
    input_suspended: bool,
    gpu: Renderer,
    edit: EditSession,
    context: Option<[f64; 2]>,
    area: Area,
    dpi: f64,
    log: Vec<Record>,
    stats: Metrics,
}
impl Session {
    fn tick(&mut self, op: i32, area: Area, dpi: f64, args: [f64; 3]) -> Result<i32, String> {
        let t = now();
        let edit = &mut self.edit;
        let old_layout = edit.canvas().layout().id();
        let old_view = edit.canvas().view;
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
            if edit.selecting() {
                edit.selection_modifiers(p.shift, p.alt);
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
                        m.sample(&s);
                        let sample = pen_sample(&s, p.recv, pan);
                        let wrote = edit.pointer(sample).is_some();
                        if s.down && s.contact && !s.cancelled {
                            m.last_down = Some((
                                if s.barrel { "按下" } else { "未按" },
                                if s.eraser { "橡皮端" } else { "笔尖" },
                                if edit.canvas().is_erasing(sample.pointer.id) {
                                    "擦除"
                                } else if wrote {
                                    "落墨"
                                } else {
                                    "未落墨"
                                },
                            ));
                        }
                        if wrote {
                            let reading = s
                                .pressure
                                .zip(s.range)
                                .zip(sample.pressure)
                                .map(|((raw, range), p)| (raw, range, p));
                            m.pressure.push(
                                edit.canvas().strokes().last().expect("just wrote a stroke"),
                                reading,
                            );
                        }
                        if s.contact || s.cancelled || s.up {
                            self.log.push(Record {
                                _recv: p.recv,
                                _sample: s,
                            })
                        }
                    }
                }
                Event::Hover(pos) => edit.hover(pos),
                Event::Mouse { pos, pan, down, up } => {
                    m.mouse_downs += u64::from(down);
                    edit.pointer(PointerSample {
                        pointer: Pointer {
                            device: 0,
                            id: u64::MAX,
                            tool: PointerTool::Mouse,
                        },
                        phase: if down {
                            Phase::Down
                        } else if up {
                            Phase::Up
                        } else {
                            Phase::Move
                        },
                        time: p.recv,
                        pos,
                        pressure: None,
                        tilt: None,
                        in_contact: !up,
                        cancelled: false,
                        buttons: Default::default(),
                        pan,
                    });
                }
                Event::Context(pos) => self.context = Some(pos),
                Event::Wheel(pos, steps) => {
                    edit.zoom(p.recv, pos, edit.canvas().view.zoom * 1.15f64.powf(steps));
                }
                Event::Cancel => {
                    edit.cancel();
                    m.last = None;
                }
                Event::Error(e) => {
                    edit.cancel();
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
            edit.request_redraw();
        }
        let extent = [area[2], area[3]].map(|v| v as f64 / dpi);
        match op {
            1..=3 => {
                let zoom = match op {
                    1 => edit.canvas().view.zoom / 1.2,
                    2 => edit.canvas().view.zoom * 1.2,
                    _ => 1.,
                };
                edit.zoom_at_pointer(now(), extent.map(|v| v * 0.5), zoom);
            }
            5 => {
                edit.cancel();
                m.last = None
            }
            6 => edit.request_redraw(),
            7 => {
                let [x, y, steps] = args;
                edit.zoom(now(), [x, y], edit.canvas().view.zoom * 1.15f64.powf(steps));
            }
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
                if (edit.canvas().tool() == Tool::Pen) != (tool == Tool::Pen) {
                    self.input.preview(tool != Tool::Pen);
                }
                edit.set_tool(tool);
            }
            // The queue has been consumed with the previous style.
            14 => settings::set_pen_color(edit, args)?,
            30 => edit.set_selecting(true),
            35..=44 => edit.selection_command(op),
            45..=52 => {
                edit.edit_command(op, args[2]);
            }
            31..=34 => {
                edit.object_action(match op {
                    31 => ObjectAction::Raise,
                    32 => ObjectAction::Lower,
                    33 => ObjectAction::Rotate,
                    _ => ObjectAction::Delete,
                });
            }
            _ => {
                let command = match op {
                    4 => Some(Command::Clear),
                    8 => Some(Command::Undo),
                    9 => Some(Command::Redo),
                    15 => Some(Command::SwitchCanvas),
                    16..=22 => pages::decode(op, args),
                    _ => None,
                };
                if let Some(command) = command {
                    edit.command(command, now(), extent);
                }
            }
        }
        self.input
            .set_cursor(Cursor::from_appearance(edit.pointer_appearance(), dpi));
        if self.media.take() {
            edit.request_redraw();
        }
        if edit.needs_redraw() {
            self.gpu.scene.set_interaction(
                edit.preview().map(|p| (p.id, p.placement)),
                edit.handle_frame(),
            );
            self.gpu.scene.set_element_preview(edit.element_preview());
            self.gpu.scene.set_selection_lines(edit.selection_lines());
        }
        if edit.needs_redraw() && self.gpu.draw(edit.canvas(), dpi, edit.cursor())? {
            if edit.selecting() {
                edit.displayed_objects(self.gpu.scene.displayed_objects());
            }
            m.frame(t);
            edit.presented();
            if self.gpu.scene.media_status().needs_frame {
                // Cached uploads get another dispatcher turn, not the 100 ms
                // surface-retry timer. An outstanding decode wakes us itself.
                self.media.notify();
            }
        }
        let c = edit.canvas();
        let changed_layout = c.layout().id() != old_layout;
        // Positive result bits mirror Native.FrameFlags. Only bit 0 needs a retry.
        let media = self.gpu.scene.media_status();
        Ok(i32::from(edit.needs_redraw())
            | (i32::from(c.can_undo()) << 1)
            | (i32::from(c.can_redo()) << 2)
            | (i32::from(c.layout().is_paged()) << 3)
            | (i32::from(changed_layout || old_view != c.view || resized) << 4)
            | (i32::from(c.is_modified()) << 5)
            | (edit.selection_flags() << 9)
            | (i32::from(edit.selecting()) << 6)
            | (i32::from(edit.selected_object().is_some()) << 7)
            | (i32::from(media.failed != 0 || media.limited) << 8))
    }
    fn info(&self) -> String {
        let m = &self.stats;
        let media = self.gpu.scene.media_status();
        format!(
            "{}  ·  DX12\nPointer Raw  ·  线程 {}\n{}\n侧键接触采样    {}    鼠标按下    {}\n\n{}\n\n接触采样    {:.1} Hz\n最近一秒    {} 帧\n回调    {}    展开    {}\n接触    {}    无压感    {}\nHID / HIMETRIC / 像素\n{}  /  {}  /  {}\n\nP50  /  P95  /  P99    (ms)\n采样间隔    {}\n入口延迟    {}\n队列等待    {}\n取样年龄    {}\nCPU 帧耗时    {}\n\n单帧最多    {} 批\n可见笔迹    {} / {}\n本帧新增    {} 段\n呈现    {}    媒体上传    {} B\n媒体纹理    {} B    待刷新    {}\n解码失败    {}    受限    {}\n读取错误    {}\n{}",
            self.gpu.adapter,
            m.thread,
            match m.last_down {
                Some((key, tip, action)) => format!("最近落笔    主侧键{key} · {tip} · {action}"),
                None => "最近落笔    未收到笔按下事件".into(),
            },
            m.barrel_contacts,
            m.mouse_downs,
            m.pressure.summary(self.edit.canvas().pressure()),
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
            self.edit.canvas().stroke_count(),
            self.gpu.scene.updated,
            m.presents,
            media.uploaded,
            media.gpu_bytes,
            u8::from(media.waiting || media.needs_frame),
            media.failed,
            u8::from(media.limited),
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
        let mut gpu = unsafe { Renderer::new(panel, area[2] as u32, area[3] as u32) }?;
        let media = Arc::new(MediaWake {
            ready: AtomicBool::new(false),
            post: wake,
        });
        let signal = Arc::downgrade(&media);
        gpu.scene
            .enable_media(move || {
                if let Some(signal) = signal.upgrade() {
                    signal.notify();
                }
            })
            .map_err(|e| e.to_string())?;
        let input = Input::start(parent, area, wake)?;
        let clock = std::num::NonZeroU64::new(hz()).expect("QPC frequency");
        Ok(Box::into_raw(Box::new(Session {
            media,
            input,
            input_suspended: false,
            context: None,
            gpu,
            area,
            dpi: l.dpi,
            edit: EditSession::new(clock),
            log: vec![],
            stats: Metrics::default(),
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
        *zoom = s.edit.canvas().view.zoom;
        if s.stats.errors > 0 {
            output(out, &s.stats.last_error)
        }
        Ok(result)
    })
}
#[unsafe(no_mangle)]
extern "C" fn sn_edit_info(s: &Session, out: &mut [f64; 6]) {
    *out = s.edit.edit_info();
}
#[unsafe(no_mangle)]
extern "C" fn sn_overlay_regions(s: &mut Session, bounds: &[[i32; 4]; 2]) {
    let rects = bounds.map(|[l, t, r, b]| (l < r && t < b).then_some([l, t, r, b]));
    s.input
        .set_exclusions((!s.input_suspended).then_some(s.area), rects);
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
    use stonenote_core::Canvas;
    #[test]
    fn raw_pen_flags_reach_the_shared_session_independently() {
        let mut raw = Sample {
            device: 23,
            pointer: 7,
            qpc: 0,
            millis: 0,
            flags: 0,
            index: 0,
            count: 1,
            contact: true,
            barrel: false,
            eraser: false,
            down: true,
            up: false,
            cancelled: false,
            pos: [4.25, 2.5],
            mapping: Mapping::Hid,
            pixel: [4, 3],
            himetric: [0; 2],
            raw: [None; 2],
            pressure: Some(125),
            range: Some((0, 100)),
            standard_pressure: 0,
            tilt: [10, -20],
            mask: 0,
        };
        let mut edit = EditSession::new(10_000_000.try_into().unwrap());
        let down = pen_sample(&raw, 42, false);
        raw.barrel = true;
        assert!(pen_sample(&raw, 42, false).buttons.primary);
        raw.barrel = false;
        assert_eq!(down.time, 42);
        assert_eq!(down.tilt, None);
        assert_eq!(down.pressure, Some(1.25));
        edit.pointer(down).unwrap();
        raw.down = false;
        raw.up = true;
        raw.contact = false;
        raw.qpc = 43;
        raw.pos = [30., 40.];
        let up = pen_sample(&raw, 50, false);
        assert_eq!(up.time, 43);
        assert_eq!(up.phase, Phase::Up);
        assert_eq!(up.pressure, down.pressure);
        edit.pointer(up);
        assert_eq!(edit.cursor(), Some(raw.pos));
        assert_eq!(edit.canvas().strokes()[0].samples().len(), 1);
        assert!(!edit.canvas().has_contact());

        // Reuse the Windows pointer across hover, erasure and writing.
        raw.pos = down.pos;
        raw.barrel = true;
        raw.up = false;
        raw.qpc += 1;
        edit.pointer(pen_sample(&raw, 51, false));
        assert_eq!(edit.canvas().stroke_count(), 1);
        raw.contact = true;
        raw.down = true;
        raw.qpc += 1;
        assert!(edit.pointer(pen_sample(&raw, 52, false)).is_none());
        assert!(edit.canvas().is_erasing(7));
        assert_eq!(edit.canvas().stroke_count(), 0);
        assert_eq!(edit.canvas().tool(), Tool::Pen);
        raw.down = false;
        raw.up = true;
        raw.contact = false;
        raw.qpc += 1;
        edit.pointer(pen_sample(&raw, 53, false));
        assert_eq!(edit.canvas().effective_tool(), Tool::Pen);
        raw.up = false;
        raw.contact = true;
        raw.down = true;
        raw.barrel = false;
        raw.qpc += 1;
        assert!(edit.pointer(pen_sample(&raw, 54, false)).is_some());
        assert_eq!(edit.canvas().stroke_count(), 1);

        // Wacom can report PEN_FLAG_ERASER alone for the same physical switch.
        edit.cancel();
        raw.eraser = true;
        raw.qpc += 1;
        let tip = pen_sample(&raw, 55, false);
        assert_eq!(tip.pointer.tool, PointerTool::Eraser);
        assert!(!tip.buttons.primary);
        assert!(edit.pointer(tip).is_none());
        assert!(edit.canvas().is_erasing(7));
        assert_eq!(edit.canvas().stroke_count(), 0);
        raw.eraser = false;
        raw.down = false;
        raw.qpc += 1;
        edit.pointer(pen_sample(&raw, 56, false));
        assert!(edit.canvas().is_erasing(7));
        raw.up = true;
        raw.contact = false;
        raw.qpc += 1;
        edit.pointer(pen_sample(&raw, 57, false));
        assert_eq!(edit.canvas().effective_tool(), Tool::Pen);
        assert!(edit.pointer(down).is_some());
    }

    #[test]
    fn pressure_panel_uses_calibrated_ink_for_gamma_and_width() {
        let mut c = Canvas::default();
        let filter = stonenote_ink::PressureFilter::new(150, true).unwrap();
        c.contact_with_filter(1, 1, [0.; 2], Some(0.575), false, filter);
        let mut panel = Pressure::default();
        panel.push(&c.strokes()[0], Some((575, (0, 1000), 0.575)));
        let text = panel.summary(stonenote_ink::Pressure::Gamma(2.));
        assert!(text.contains("原始 57.50%") && text.contains("映射 25.00%"));
        assert!(text.contains("文档笔宽    3.600"));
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
    fn media_wake_during_present_survives_the_edit_acknowledgement() {
        use std::sync::atomic::AtomicUsize;
        static POSTS: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn post() {
            POSTS.fetch_add(1, Ordering::Relaxed);
        }
        let signal = MediaWake {
            ready: AtomicBool::new(false),
            post,
        };
        let mut edit = EditSession::new(10_000_000.try_into().unwrap());
        signal.notify();
        signal.notify();
        assert_eq!(POSTS.load(Ordering::Relaxed), 1);
        assert!(signal.take());
        edit.request_redraw();
        std::thread::scope(|s| {
            s.spawn(|| signal.notify());
        });
        edit.presented();
        assert!(!edit.needs_redraw());
        assert!(signal.take());
        assert!(!signal.take());
        assert_eq!(POSTS.load(Ordering::Relaxed), 2);
        assert!(!edit.canvas().is_modified() && !edit.canvas().can_undo());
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
