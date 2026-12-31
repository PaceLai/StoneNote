mod cursor;
pub use cursor::Cursor;
mod pen;
mod region;
pub use pen::{Mapping, Sample};
use std::{
    cell::{Cell, RefCell},
    sync::{
        OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
use stonenote_core::Point;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
        System::{Performance::*, Threading::GetCurrentThreadId},
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

pub fn now() -> u64 {
    let mut n = 0;
    unsafe {
        let _ = QueryPerformanceCounter(&mut n);
    }
    n as u64
}
pub fn hz() -> u64 {
    static F: OnceLock<u64> = OnceLock::new();
    *F.get_or_init(|| {
        let mut n = 0;
        unsafe {
            let _ = QueryPerformanceFrequency(&mut n);
        }
        n as u64
    })
}
fn dpi(h: HWND) -> f64 {
    match unsafe { GetDpiForWindow(h) } {
        0 => 1.,
        n => n as f64 / 96.,
    }
}
fn space() -> bool {
    unsafe { GetAsyncKeyState(VK_SPACE.0 as i32) < 0 }
}
pub enum Event {
    Pen(Vec<Sample>, bool),
    Mouse {
        pos: Point,
        pan: bool,
        down: bool,
        up: bool,
    },
    Wheel(Point, f64),
    Context(Point),
    Hover(Option<Point>),
    Cancel,
    Error(String),
    Ready(u32),
}
pub struct Packet {
    pub shift: bool,
    pub alt: bool,
    pub recv: u64,
    pub publish: u64,
    pub event: Event,
}
pub type Wake = extern "system" fn();
struct Sink {
    tx: Sender<Packet>,
    wake: Wake,
    drag: Cell<Option<bool>>,
}
impl Sink {
    fn send(&self, t: u64, event: Event) {
        let down = match &event {
            Event::Mouse { down, .. } => *down,
            Event::Pen(rows, _) => rows.iter().any(|s| s.down),
            _ => false,
        };
        if self
            .tx
            .send(Packet {
                shift: down && unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 },
                alt: down && unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 },
                recv: t,
                publish: now(),
                event,
            })
            .is_ok()
        {
            (self.wake)()
        }
    }
}
thread_local! {static LOCAL:RefCell<Option<Sink>>=const{RefCell::new(None)};}
fn emit(t: u64, event: Event) {
    LOCAL.with_borrow(|s| {
        if let Some(s) = s {
            s.send(t, event)
        }
    })
}
const LAYOUT: u32 = WM_APP + 103;
const STOP: u32 = WM_APP + 104;
const CURSOR: u32 = WM_APP + 106;
const PREVIEW: u32 = WM_APP + 105;
thread_local! { static PREVIEW_ENABLED: Cell<bool> = const { Cell::new(false) }; }

fn mouse_hover(h: HWND, t: u64, pos: Point) {
    if !PREVIEW_ENABLED.get() {
        return;
    }
    let mut track = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: h,
        ..Default::default()
    };
    unsafe {
        let _ = TrackMouseEvent(&mut track);
    }
    emit(t, Event::Hover((!space()).then_some(pos)));
}

const SUBCLASS: usize = 0x534e02;
unsafe extern "system" fn proc(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let t = now();
    match msg {
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        WM_SETCURSOR => {
            cursor::apply();
            return LRESULT(1);
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
            match pen::read(h, w.0 as u16 as u32) {
                Ok(rows) if !rows.is_empty() => emit(t, Event::Pen(rows, space())),
                Err(e) => emit(t, Event::Error(e)),
                _ => return unsafe { DefSubclassProc(h, msg, w, l) },
            }
            return LRESULT(0);
        }
        WM_POINTERLEAVE | WM_MOUSELEAVE => {
            if PREVIEW_ENABLED.get() {
                emit(t, Event::Hover(None));
            }
        }
        WM_CANCELMODE | WM_POINTERCAPTURECHANGED | WM_CAPTURECHANGED => {
            LOCAL.with_borrow(|s| {
                if let Some(s) = s {
                    s.drag.set(None)
                }
            });
            emit(t, Event::Cancel);
        }
        WM_RBUTTONUP | WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP | WM_MOUSEMOVE => {
            // Ignore mouse events promoted by the pen/touch stack.
            if unsafe { GetMessageExtraInfo().0 as u32 } & 0xffffff00 == 0xff515700 {
                return LRESULT(0);
            }
            let mut pt = POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            let d = dpi(h);
            if msg == WM_MOUSEWHEEL {
                unsafe {
                    let _ = ScreenToClient(h, &mut pt);
                }
                emit(
                    t,
                    Event::Wheel(
                        [pt.x as f64 / d, pt.y as f64 / d],
                        (w.0 >> 16) as i16 as f64 / 120.,
                    ),
                );
                return LRESULT(0);
            }
            let pos = [pt.x as f64 / d, pt.y as f64 / d];
            if msg == WM_RBUTTONUP {
                emit(t, Event::Context(pos));
                return LRESULT(0);
            }
            let down = matches!(msg, WM_LBUTTONDOWN | WM_MBUTTONDOWN);
            let up = matches!(msg, WM_LBUTTONUP | WM_MBUTTONUP);
            if msg == WM_MOUSEMOVE
                && LOCAL.with_borrow(|s| s.as_ref().is_some_and(|s| s.drag.get().is_none()))
            {
                mouse_hover(h, t, pos);
            }
            if down {
                unsafe {
                    let _ = SetCapture(h);
                }
            }
            LOCAL.with_borrow(|s| {
                if let Some(s) = s {
                    if down {
                        s.drag.set(Some(msg == WM_MBUTTONDOWN || space()))
                    }
                    if let Some(pan) = s.drag.get() {
                        s.send(t, Event::Mouse { pos, pan, down, up })
                    }
                    if up {
                        s.drag.set(None)
                    }
                }
            });
            if up {
                unsafe {
                    let _ = ReleaseCapture();
                }
                mouse_hover(h, t, pos);
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => unsafe { PostQuitMessage(0) },
        _ => (),
    }
    unsafe { DefSubclassProc(h, msg, w, l) }
}
pub type Area = [i32; 4];
fn place(h: HWND, [x, y, w, hg]: Area) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(
            h,
            Some(HWND_TOP),
            x,
            y,
            w,
            hg,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        )
    }
}
#[derive(Clone, Copy, PartialEq)]
struct Placement {
    area: Area,
    // Child-local physical pixels, [left, top, right, bottom).
    exclusion: [Option<Area>; 2],
}

fn run(
    parent: usize,
    area: Area,
    layouts: Receiver<Option<Placement>>,
    cursors: Receiver<Cursor>,
) -> windows::core::Result<()> {
    // A child tracks the host's position and clipping, including minimization.
    // Never block the XAML thread waiting for cross-thread child creation/teardown.
    unsafe {
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("StoneNote Ink"),
            WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(0x100),
            0,
            0,
            1,
            1,
            Some(HWND(parent as *mut _)),
            None,
            None,
            None,
        )?;
        struct Guard(HWND);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        let _guard = Guard(h);
        SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA)?;
        SetWindowSubclass(h, Some(proc), SUBCLASS, 0).ok()?;
        place(h, area)?;
        let mut current = Some(Placement {
            area,
            exclusion: [None; 2],
        });
        emit(now(), Event::Ready(GetCurrentThreadId()));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                STOP => break,
                CURSOR => {
                    if let Some(shape) = cursors.try_iter().last() {
                        cursor::update(h, shape);
                    }
                }
                PREVIEW => {
                    PREVIEW_ENABLED.set(msg.wParam.0 != 0);
                    let mut p = POINT::default();
                    if PREVIEW_ENABLED.get()
                        && GetCursorPos(&mut p).is_ok()
                        && WindowFromPoint(p) == h
                    {
                        let _ = ScreenToClient(h, &mut p);
                        let scale = dpi(h);
                        mouse_hover(h, now(), [p.x as f64 / scale, p.y as f64 / scale]);
                    }
                }
                LAYOUT => {
                    let Some(next) = layouts.try_iter().last() else {
                        continue;
                    };
                    match next {
                        Some(p) => {
                            let moved = current.map(|v| v.area) != Some(p.area);
                            let old_cutout = current.map(|v| v.exclusion).unwrap_or_default();
                            if old_cutout != p.exclusion || (moved && p.exclusion != [None; 2]) {
                                region::apply(h, p.area, p.exclusion)?;
                            }
                            if moved {
                                place(h, p.area)?;
                            }
                        }
                        None => {
                            // Let the XAML modal layer receive pointer hits.
                            LOCAL.with_borrow(|s| {
                                if let Some(sink) = s {
                                    sink.drag.set(None);
                                }
                            });
                            if GetCapture() == h {
                                let _ = ReleaseCapture();
                            }
                            let _ = ShowWindow(h, SW_HIDE);
                            if let Some(p) = current
                                && p.exclusion != [None; 2]
                            {
                                region::apply(h, p.area, [None; 2])?;
                            }
                        }
                    }
                    current = next;
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let _ = RemoveWindowSubclass(h, Some(proc), SUBCLASS);
        Ok(())
    }
}
pub struct Input {
    pub rx: Receiver<Packet>,
    layout: Sender<Option<Placement>>,
    cursor: Sender<Cursor>,
    last_cursor: Option<Cursor>,
    exclusion: [Option<Area>; 2],
    tid: u32,
}
impl Input {
    pub fn start(parent: usize, area: Area, wake: Wake) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let (cursor, cursors) = mpsc::channel();
        let (layout, layouts) = mpsc::channel();
        let (ready, wait) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("StoneNote Pointer Raw".into())
            .spawn(move || {
                LOCAL.set(Some(Sink {
                    tx,
                    wake,
                    drag: Cell::new(None),
                }));
                // Only wait for the message queue, before touching the host HWND.
                unsafe {
                    let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
                    if ready.send(GetCurrentThreadId()).is_err() {
                        return;
                    }
                }
                if let Err(e) = run(parent, area, layouts, cursors) {
                    emit(now(), Event::Error(format!("输入窗口 {e}")))
                }
                LOCAL.take();
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            rx,
            layout,
            cursor,
            last_cursor: None,
            exclusion: [None; 2],
            tid: wait.recv().map_err(|e| e.to_string())?,
        })
    }
    pub fn set_cursor(&mut self, shape: Cursor) {
        if self.last_cursor != Some(shape)
            && self.cursor.send(shape).is_ok()
            && unsafe { PostThreadMessageW(self.tid, CURSOR, WPARAM(0), LPARAM(0)) }.is_ok()
        {
            self.last_cursor = Some(shape);
        }
    }
    pub fn preview(&self, enabled: bool) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, PREVIEW, WPARAM(enabled as usize), LPARAM(0));
        }
    }
    /// The two independent XAML bars must leave the gap between them writable.
    /// While a dialog is open only cache the next cutouts for set_area on resume.
    pub fn set_exclusions(&mut self, area: Option<Area>, exclusion: [Option<Area>; 2]) {
        if self.exclusion != exclusion {
            self.exclusion = exclusion;
            if area.is_some() {
                self.set_area(area);
            }
        }
    }
    pub fn set_area(&self, area: Option<Area>) {
        let next = area.map(|area| Placement {
            area,
            exclusion: self.exclusion,
        });
        if self.layout.send(next).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.tid, LAYOUT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, STOP, WPARAM(0), LPARAM(0));
        }
    }
}
