use crate::input::now;
use eframe::egui::*;
use std::{cell::RefCell, path::PathBuf};
use windows::Win32::{
    Foundation::*,
    UI::{Input::Pointer::*, Shell::*, WindowsAndMessaging::*},
};

const LIMIT: usize = 50000;
const ID: usize = 0x53494445;
#[derive(Default, serde::Serialize)]
struct Row {
    recv_qpc: u64,
    qpc_hz: u64,
    event: &'static str,
    event_ms: Option<u32>,
    device: Option<usize>,
    pointer: Option<u32>,
    history_index: Option<usize>,
    flags: Option<u32>,
    pen_flags: Option<u32>,
    change: Option<i32>,
    contact: Option<bool>,
    pressure: Option<u32>,
    x: Option<i32>,
    y: Option<i32>,
    mouse_state: Option<u16>,
    code: Option<u32>,
}
impl Row {
    fn new(event: &'static str) -> Self {
        let t = now();
        Self {
            event,
            recv_qpc: t.qpc,
            qpc_hz: t.hz,
            ..Default::default()
        }
    }
    fn describe(&self) -> String {
        let mut s = self.event.to_owned();
        if let Some(p) = self.pen_flags {
            let buttons = (self.flags.unwrap_or_default() >> 4) & 31;
            s += &format!(
                "  #{}  {}  笔标志 {p:#x}  按钮 {buttons:#x}  变化 {}",
                self.pointer.unwrap_or_default(),
                if self.contact == Some(true) {
                    "接触"
                } else {
                    "悬停/离开"
                },
                self.change.unwrap_or_default()
            );
            if p & PEN_FLAG_BARREL != 0 {
                s += "  侧键";
            }
            if p & PEN_FLAG_ERASER != 0 {
                s += "  橡皮";
            }
        }
        if let Some(c) = self.code {
            s += &format!("  {c:#x}");
        }
        s
    }
}

#[derive(Default)]
struct Log {
    rows: Vec<Row>,
    changes: Vec<usize>,
    last: Option<(Option<u32>, Option<u32>, u32)>,
    dropped: usize,
}
impl Log {
    fn push(&mut self, row: Row) {
        if self.rows.len() >= LIMIT {
            self.dropped += 1;
            return;
        }
        let state = (
            row.pointer,
            row.pen_flags,
            row.flags.unwrap_or_default() & 0x1f6,
        );
        if row.event != "UPDATE" || self.last != Some(state) || row.change.unwrap_or_default() != 0
        {
            self.changes.push(self.rows.len());
        }
        if row.pen_flags.is_some() {
            self.last = Some(state);
        }
        self.rows.push(row);
    }
    fn save(&self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("experiments/side-buttons");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("buttons-{}.csv", now().qpc));
        let mut csv = csv::Writer::from_writer(std::fs::File::create_new(&path)?);
        for row in &self.rows {
            csv.serialize(row)?;
        }
        csv.flush()?;
        Ok(path)
    }
}
thread_local! { static LOG: RefCell<Log> = RefCell::default(); }

fn observe(msg: u32, w: WPARAM) {
    let event = match msg {
        WM_POINTERENTER => "ENTER",
        WM_POINTERLEAVE => "LEAVE",
        WM_POINTERDOWN => "DOWN",
        WM_POINTERUP => "UP",
        WM_POINTERUPDATE => "UPDATE",
        WM_POINTERCAPTURECHANGED => "CAPTURE_LOST",
        WM_SETFOCUS => "FOCUS",
        WM_KILLFOCUS => "BLUR",
        WM_CANCELMODE => "CANCEL",
        WM_LBUTTONDOWN => "LEFT_DOWN",
        WM_LBUTTONUP => "LEFT_UP",
        WM_RBUTTONDOWN => "RIGHT_DOWN",
        WM_RBUTTONUP => "RIGHT_UP",
        WM_MBUTTONDOWN => "MIDDLE_DOWN",
        WM_MBUTTONUP => "MIDDLE_UP",
        WM_XBUTTONDOWN => "X_DOWN",
        WM_XBUTTONUP => "X_UP",
        WM_CONTEXTMENU => "CONTEXT_MENU",
        WM_KEYDOWN | WM_SYSKEYDOWN => "KEY_DOWN",
        WM_KEYUP | WM_SYSKEYUP => "KEY_UP",
        _ => return,
    };
    let mut row = Row::new(event);
    match msg {
        WM_POINTERENTER | WM_POINTERLEAVE | WM_POINTERDOWN | WM_POINTERUP | WM_POINTERUPDATE => {
            let id = w.0 as u16 as u32;
            row.pointer = Some(id);
            let mut kind = Default::default();
            let mut pen = POINTER_PEN_INFO::default();
            unsafe {
                if GetPointerType(id, &mut kind).is_ok() && kind != PT_PEN {
                    return;
                }
                if let Err(e) = GetPointerPenInfo(id, &mut pen) {
                    row.code = Some(e.code().0 as u32);
                    LOG.with_borrow_mut(|log| log.push(row));
                    return;
                }
            }
            let mut n = pen.pointerInfo.historyCount.clamp(1, 65536);
            let mut history = vec![pen; n as usize];
            if n > 1 {
                if let Err(e) =
                    unsafe { GetPointerPenInfoHistory(id, &mut n, Some(history.as_mut_ptr())) }
                {
                    row.code = Some(e.code().0 as u32);
                    history.clear();
                    history.push(pen);
                } else {
                    history.truncate(n as usize);
                }
            }
            LOG.with_borrow_mut(|log| {
                for (index, p) in history.iter().enumerate().rev() {
                    let i = p.pointerInfo;
                    log.push(Row {
                        event_ms: Some(i.dwTime),
                        device: Some(i.sourceDevice.0 as usize),
                        history_index: Some(index),
                        flags: Some(i.pointerFlags.0),
                        pen_flags: Some(p.penFlags),
                        change: Some(i.ButtonChangeType.0),
                        contact: Some(i.pointerFlags.contains(POINTER_FLAG_INCONTACT)),
                        pressure: (p.penMask & PEN_MASK_PRESSURE != 0).then_some(p.pressure),
                        x: Some(i.ptPixelLocationRaw.x),
                        y: Some(i.ptPixelLocationRaw.y),
                        ..row
                    });
                }
            });
            return;
        }
        WM_POINTERCAPTURECHANGED => row.pointer = Some(w.0 as u16 as u32),
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            if !matches!(w.0,0x10..=0x12|0x70..=0x87) {
                return;
            }
            row.code = Some(w.0 as u32);
        }
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            row.code = Some((w.0 >> 16) as u32);
            row.mouse_state = Some(w.0 as u16);
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP => row.mouse_state = Some(w.0 as u16),
        _ => {}
    }
    LOG.with_borrow_mut(|log| log.push(row));
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    observe(msg, w);
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

#[derive(Default)]
pub struct Monitor {
    window: Option<HWND>,
    status: String,
}
impl Monitor {
    pub fn running(&self) -> bool {
        self.window.is_some()
    }
    fn stop(&mut self) {
        if let Some(h) = self.window.take() {
            unsafe {
                let _ = RemoveWindowSubclass(h, Some(callback), ID);
            }
            LOG.with_borrow_mut(|log| log.push(Row::new("STOP")));
        }
    }
    pub fn update(&mut self, ctx: &Context, h: HWND) {
        CentralPanel::default().show(ctx, |ui| {
            ui.heading("手写笔侧键监视");
            ui.label(
                "用鼠标控制记录，在下方区域测试笔。依次试悬停、按住落笔、笔中松开和移出感应区。",
            );
            ui.horizontal(|ui| {
                if ui
                    .button(if self.running() {
                        "停止"
                    } else {
                        "开始 / 继续"
                    })
                    .clicked()
                {
                    if self.running() {
                        self.stop()
                    } else {
                        self.status.clear();
                        match unsafe { SetWindowSubclass(h, Some(callback), ID, 0).ok() } {
                            Ok(()) => {
                                self.window = Some(h);
                                LOG.with_borrow_mut(|log| {
                                    log.last = None;
                                    log.push(Row::new("START"));
                                });
                            }
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                }
                ui.add_enabled_ui(
                    !self.running() && LOG.with_borrow(|l| !l.rows.is_empty()),
                    |ui| {
                        if ui.button("导出 CSV").clicked() {
                            self.status = match LOG.with_borrow(Log::save) {
                                Ok(p) => p.display().to_string(),
                                Err(e) => e.to_string(),
                            };
                        }
                        if ui.button("清空").clicked() {
                            LOG.set(Log::default());
                            self.status.clear();
                        }
                    },
                );
                if self.running() {
                    ui.colored_label(Color32::LIGHT_GREEN, "记录中");
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
            });
            ui.label(&self.status);
            LOG.with_borrow(|log| {
                ui.label(format!(
                    "共 {} 条    最近事件与状态变化（最新在上）",
                    log.rows.len()
                ));
                if log.dropped > 0 {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        format!("记录已满，丢弃 {} 条，请停止并导出", log.dropped),
                    );
                }
                if let Some(r) = log.rows.last() {
                    ui.strong(format!("当前 {}   压力 {:?}", r.describe(), r.pressure));
                }
                ui.separator();
                for &i in log.changes.iter().rev().take(20) {
                    ui.label(format!("{}   {}", i + 1, log.rows[i].describe()));
                }
            });
        });
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[test]
    fn movement_does_not_hide_short_presses() {
        let mut log = Log::default();
        for flags in [0, 0, PEN_FLAG_BARREL, 0, 0] {
            log.push(Row {
                pen_flags: Some(flags),
                ..Row::new("UPDATE")
            });
        }
        assert_eq!(log.changes, [0, 2, 3]);
        assert_eq!(log.rows.len(), 5);
        assert!(log.rows[2].describe().contains("侧键"));
        let path = log.save().unwrap();
        let mut reader = csv::Reader::from_path(&path).unwrap();
        let p = reader
            .headers()
            .unwrap()
            .iter()
            .position(|s| s == "pen_flags")
            .unwrap();
        let flags = reader
            .records()
            .map(|r| r.unwrap()[p].parse::<u32>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(flags, [0, 0, PEN_FLAG_BARREL, 0, 0]);
        drop(reader);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn window_messages_only_during_capture() {
        unsafe {
            let h = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("side"),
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
            .unwrap();
            SetWindowSubclass(h, Some(callback), ID, 0).ok().unwrap();
            let mut monitor = Monitor {
                window: Some(h),
                status: String::new(),
            };
            let send = |m, k| SendMessageW(h, m, Some(WPARAM(k)), Some(LPARAM(0)));
            send(WM_RBUTTONDOWN, 2);
            send(WM_RBUTTONUP, 0);
            send(WM_KEYDOWN, 0x41);
            send(WM_KEYUP, 0x70);
            send(WM_KILLFOCUS, 0);
            monitor.stop();
            send(WM_RBUTTONDOWN, 2);
            DestroyWindow(h).unwrap();
            let events = LOG
                .take()
                .rows
                .into_iter()
                .map(|r| r.event)
                .collect::<Vec<_>>();
            assert_eq!(
                events,
                [
                    "RIGHT_DOWN",
                    "RIGHT_UP",
                    "CONTEXT_MENU",
                    "KEY_UP",
                    "BLUR",
                    "STOP"
                ]
            );
        }
    }
}
