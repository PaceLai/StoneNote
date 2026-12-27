mod pointer;
mod pointer_raw;
mod wintab;
pub use wintab::devices;

use crate::sample::{Backend, PenSample, Stamp};
use std::{
    cell::RefCell,
    sync::{
        OnceLock,
        mpsc::{self, Receiver, Sender},
    },
};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::ClientToScreen,
    System::{Performance::*, SystemInformation::GetTickCount64},
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub fn now() -> Stamp {
    static HZ: OnceLock<u64> = OnceLock::new();
    unsafe {
        let mut q = 0;
        let _ = QueryPerformanceCounter(&mut q);
        let tick_ms = GetTickCount64();
        let hz = *HZ.get_or_init(|| {
            let mut f = 0;
            let _ = QueryPerformanceFrequency(&mut f);
            f as u64
        });
        Stamp {
            qpc: q as u64,
            tick_ms,
            hz,
        }
    }
}
fn client_origin(hwnd: HWND) -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut p);
    }
    p
}
pub type Batch = Result<Vec<PenSample>, String>;
struct Listener {
    backend: Backend,
    tab: Option<wintab::Wintab>,
    tx: Sender<Batch>,
}
// The subclass and its state live on the HWND owner thread. No rendering
// or statistics in the callback, and no borrowed application pointer in Win32.
thread_local! {static ACTIVE:RefCell<Option<Listener>>=const{RefCell::new(None)};}
const ID: usize = 0x54424e43;
pub struct Capture {
    hwnd: HWND,
    pub rx: Receiver<Batch>,
}
impl Capture {
    pub fn start(hwnd: HWND, backend: Backend, index: u32) -> Result<Self, String> {
        if ACTIVE.with_borrow(|a| a.is_some()) {
            return Err("已有采集任务".into());
        }
        let (tx, rx) = mpsc::channel();
        let tab = if backend == Backend::Wintab {
            Some(wintab::Wintab::open(hwnd, index)?)
        } else {
            None
        };
        unsafe {
            SetWindowSubclass(hwnd, Some(proc), ID, 0)
                .ok()
                .map_err(|e| e.to_string())?;
        }
        ACTIVE.set(Some(Listener { backend, tab, tx }));
        Ok(Self { hwnd, rx })
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(proc), ID);
        }
        drop(ACTIVE.take());
    }
}
unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if matches!(
        msg,
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | wintab::MESSAGE
    ) {
        let t = now();
        ACTIVE.with_borrow(|state| {
            if let Some(a) = state {
                let batch = match (&a.tab, msg) {
                    (Some(tab), wintab::MESSAGE) => tab.read(hwnd, w.0 as u32, l, t),
                    (None, WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP) => {
                        pointer::read(hwnd, w.0 as u16 as u32, a.backend, t)
                    }
                    _ => return,
                };
                if !matches!(&batch,Ok(v) if v.is_empty()) {
                    let _ = a.tx.send(batch);
                }
            }
        });
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    fn window() -> HWND {
        unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("bench test"),
                WS_POPUP,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }
    #[test]
    fn exclusive_capture_and_restart() {
        let hwnd = window();
        let first = Capture::start(hwnd, Backend::Pointer, 0).unwrap();
        assert!(Capture::start(hwnd, Backend::PointerRaw, 0).is_err());
        drop(first);
        drop(Capture::start(hwnd, Backend::PointerRaw, 0).unwrap());
        unsafe { DestroyWindow(hwnd).unwrap() }
    }
    #[test]
    #[ignore = "requires a connected Wintab tablet"]
    fn wintab_driver() {
        let hwnd = window();
        for (i, label) in devices().unwrap().iter().enumerate() {
            eprintln!("{label}");
            drop(Capture::start(hwnd, Backend::Wintab, i as u32).unwrap());
        }
        let cap = Capture::start(hwnd, Backend::Wintab, 0);
        let error = cap.as_ref().err().cloned();
        drop(cap);
        unsafe { DestroyWindow(hwnd).unwrap() }
        assert_eq!(error, None);
    }
}
pub mod probe;
