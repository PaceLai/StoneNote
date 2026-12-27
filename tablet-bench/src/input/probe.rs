//! Identical non-activating hit target in all experiment arms. No forwarding
//! through the eframe window: pointer history is read on the HWND owner thread.
use super::*;
use std::{
    cell::Cell,
    sync::Arc,
    thread::{self, JoinHandle},
};
use windows::{Win32::System::Threading::GetCurrentThreadId, core::w};

pub fn tid() -> u32 {
    unsafe { GetCurrentThreadId() }
}
pub type Area = [i32; 4];
pub fn screen_area(parent: HWND, mut area: Area) -> Area {
    let o = client_origin(parent);
    area[0] += o.x;
    area[1] += o.y;
    area
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rects {
    pub device: [i32; 4],
    pub display: [i32; 4],
}
fn query_rects(device: usize) -> Result<Rects, i32> {
    use windows::Win32::UI::Input::Pointer::GetPointerDeviceRects;
    let (mut dev, mut display) = (RECT::default(), RECT::default());
    unsafe { GetPointerDeviceRects(HANDLE(device as *mut _), &mut dev, &mut display) }
        .map_err(|e| e.code().0)?;
    let edges = |r: RECT| [r.left, r.top, r.right, r.bottom];
    Ok(Rects {
        device: edges(dev),
        display: edges(display),
    })
}
pub struct Packet {
    pub rects: Option<Result<Rects, i32>>,
    pub recv: u64,
    pub read: u64,
    pub publish: u64,
    pub thread: u32,
    pub data: Batch,
}
struct Sink {
    mapping: bool,
    tx: Sender<Packet>,
    wake: Arc<dyn Fn() + Send + Sync>,
    triggered: Cell<bool>,
    warned: Cell<bool>,
}
thread_local! {static SINK:RefCell<Option<Sink>>=const{RefCell::new(None)};}
const STOP: u32 = WM_APP + 713;
unsafe extern "system" fn handler(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    #[cfg(test)]
    let msg = if msg == WM_APP + 717 {
        WM_POINTERUPDATE
    } else {
        msg
    };
    match msg {
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        WM_POINTERACTIVATE => return LRESULT(PA_NOACTIVATE as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
            let t = now();
            let data = pointer::read(h, w.0 as u16 as u32, Backend::PointerRaw, t);
            let read = now().qpc;
            if matches!(&data, Ok(v) if v.is_empty()) {
                return LRESULT(0);
            }
            SINK.with_borrow(|sink| {
                if let Some(s) = sink {
                    let wake = match &data {
                        Ok(points) => {
                            points.iter().any(|p| p.contact) && !s.triggered.replace(true)
                        }
                        Err(_) => !s.warned.replace(true),
                    };
                    // Query here, before dispatching another event. A later UI
                    // query may already see the next driver mapping.
                    let rects = if s.mapping {
                        data.as_ref()
                            .ok()
                            .and_then(|v| v.first())
                            .map(|p| query_rects(p.device))
                    } else {
                        None
                    };
                    let packet = Packet {
                        rects,
                        recv: t.qpc,
                        read,
                        thread: tid(),
                        publish: now().qpc,
                        data,
                    };
                    let _ = s.tx.send(packet);
                    if wake {
                        (s.wake)()
                    }
                }
            });
            return LRESULT(0);
        }
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    unsafe { DefSubclassProc(h, msg, w, l) }
}
struct Target(HWND);
impl Target {
    fn create([x, y, width, height]: Area, sink: Sink) -> Result<Self, String> {
        if SINK.with_borrow(|s| s.is_some()) {
            return Err("已有实验窗口".into());
        }
        unsafe {
            // Alpha 1 keeps the whole canvas hit-testable. No owner or parent
            // across threads, so startup/shutdown never joins input queues.
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Tablet Bench Input"),
                WS_POPUP | WINDOW_STYLE(0x100),
                x,
                y,
                width,
                height,
                None,
                None,
                None,
                None,
            )
            .map_err(|e| e.to_string())?;
            let target = Self(h);
            SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA).map_err(|e| e.to_string())?;
            SetWindowSubclass(h, Some(handler), ID, 0)
                .ok()
                .map_err(|e| e.to_string())?;
            SINK.set(Some(sink));
            SetWindowPos(
                h,
                Some(HWND_TOP),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .map_err(|e| e.to_string())?;
            Ok(target)
        }
    }
}
impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.0, Some(handler), ID);
            let _ = DestroyWindow(self.0);
        }
        SINK.take();
    }
}
pub struct Probe {
    pub rx: Receiver<Packet>,
    pub owner: u32,
    pub hwnd: HWND,
    local: Option<Target>,
    worker: Option<JoinHandle<()>>,
}
impl Probe {
    pub fn open(
        area: Area,
        dedicated: bool,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::start(area, dedicated, wake, false)
    }
    pub fn mapping(area: Area, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Self, String> {
        Self::start(area, true, wake, true)
    }
    fn start(
        area: Area,
        dedicated: bool,
        wake: Arc<dyn Fn() + Send + Sync>,
        mapping: bool,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let sink = Sink {
            mapping,
            tx,
            wake,
            triggered: Cell::new(false),
            warned: Cell::new(false),
        };
        let (hwnd, local, worker) = if dedicated {
            let (ready, wait) = mpsc::sync_channel(1);
            let join = thread::Builder::new()
                .name("Pointer Raw".into())
                .spawn(move || {
                    let target = match Target::create(area, sink) {
                        Ok(t) => t,
                        Err(e) => {
                            let _ = ready.send(Err(e));
                            return;
                        }
                    };
                    if ready.send(Ok(target.0.0 as usize)).is_err() {
                        return;
                    }
                    unsafe {
                        let mut m = MSG::default();
                        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                            if m.hwnd == target.0 && m.message == STOP {
                                break;
                            }
                            let _ = TranslateMessage(&m);
                            DispatchMessageW(&m);
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            let addr = wait.recv().map_err(|e| e.to_string())??;
            (HWND(addr as *mut _), None, Some(join))
        } else {
            let target = Target::create(area, sink)?;
            (target.0, Some(target), None)
        };
        let owner = unsafe { GetWindowThreadProcessId(hwnd, None) };
        let probe = Self {
            rx,
            owner,
            hwnd,
            local,
            worker,
        };
        if owner == 0 || (owner == tid()) == dedicated {
            return Err("接收窗口线程校验失败".into());
        }
        Ok(probe)
    }
    pub fn stop(&mut self) {
        self.local.take();
        if let Some(join) = self.worker.take()
            && unsafe { PostMessageW(Some(self.hwnd), STOP, WPARAM(0), LPARAM(0)) }.is_ok()
        {
            let _ = join.join();
        }
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.stop()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callbacks_run_on_actual_owner() {
        for dedicated in [false, true, false, true] {
            let mut p = Probe::open([-30000, -30000, 32, 32], dedicated, Arc::new(|| {})).unwrap();
            // An invalid pointer exercises the real callback and error path.
            unsafe {
                SendMessageW(p.hwnd, WM_APP + 717, Some(WPARAM(0)), Some(LPARAM(0)));
            }
            let b =
                p.rx.recv_timeout(std::time::Duration::from_secs(2))
                    .unwrap();
            assert_eq!(b.thread, p.owner);
            assert_eq!(b.thread != tid(), dedicated);
            assert!(b.data.is_err());
            assert!(b.recv <= b.read && b.read <= b.publish);
            p.stop();
            assert!(p.rx.recv().is_err());
        }
    }
}
