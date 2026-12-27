use super::*;
use libloading::Library;
use std::{ffi::c_void, mem::size_of};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

type Context = *mut c_void;
type Info = unsafe extern "system" fn(u32, u32, *mut c_void) -> u32;
type Open = unsafe extern "system" fn(HWND, *mut LogContext, i32) -> Context;
type Close = unsafe extern "system" fn(Context) -> i32;
type Read = unsafe extern "system" fn(Context, u32, *mut Packet) -> i32;
type Queue = unsafe extern "system" fn(Context, i32) -> i32;
pub const MESSAGE: u32 = 0x7ff0;
const ORIENTATION: u32 = 0x1000;

#[repr(C)]
struct LogContext {
    name: [u8; 40],
    options: u32,
    status: u32,
    locks: u32,
    message: u32,
    device: u32,
    rate: u32,
    data: u32,
    mode: u32,
    movement: u32,
    down: u32,
    up: u32,
    input_origin: [i32; 3],
    input_extent: [i32; 3],
    output_origin: [i32; 3],
    output_extent: [i32; 3],
    sensitivity: [u32; 3],
    system: i32,
    screen_origin: [i32; 2],
    screen_extent: [i32; 2],
    screen_sensitivity: [u32; 2],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Axis {
    min: i32,
    max: i32,
    units: u32,
    resolution: u32,
}
// Wintab serializes selected fields in ascending PK_* order.
#[repr(C)]
#[derive(Default)]
struct Packet {
    status: u32,
    time: u32,
    serial: u32,
    cursor: u32,
    buttons: u32,
    x: i32,
    y: i32,
    pressure: u32,
    orientation: [i32; 3],
}
const _: () = assert!(size_of::<LogContext>() == 172);
// Only called with integer-only repr(C) types and fixed-size Wintab items.
unsafe fn query<T>(info: Info, cat: u32, item: u32) -> Option<T> {
    let mut out = std::mem::MaybeUninit::<T>::zeroed();
    unsafe {
        if info(cat, item, std::ptr::null_mut()) as usize != size_of::<T>() {
            return None;
        }
        (info(cat, item, out.as_mut_ptr().cast()) as usize == size_of::<T>())
            .then(|| out.assume_init())
    }
}

pub struct Wintab {
    ctx: Context,
    lc: LogContext,
    pressure: Axis,
    x_max: Option<i32>,
    y_max: Option<i32>,
    circle: Option<f64>,
    read: Read,
    close: Close,
    _dll: Library,
}
impl Drop for Wintab {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.ctx);
        }
    }
}
fn library() -> Result<Library, String> {
    unsafe {
        let mut path = [0; 512];
        let len = GetSystemDirectoryW(Some(&mut path)) as usize;
        if len == 0 || len >= path.len() {
            return Err("无法定位 Windows 系统目录".into());
        }
        let dll = Library::new(
            std::path::PathBuf::from(String::from_utf16_lossy(&path[..len])).join("Wintab32.dll"),
        )
        .map_err(|e| format!("Wintab32.dll · {e}"))?;
        Ok(dll)
    }
}
pub fn devices() -> Result<Vec<String>, String> {
    let dll = library()?;
    unsafe {
        let info: Info = *dll.get(b"WTInfoA").map_err(|e| e.to_string())?;
        let count = query::<u32>(info, 1, 4).unwrap_or(1).clamp(1, 64);
        Ok((0..count)
            .map(|i| {
                let rate = query::<u32>(info, 100 + i, 5).unwrap_or_default();
                format!("#{} · {} Hz", i, rate)
            })
            .collect())
    }
}
impl Wintab {
    pub fn open(hwnd: HWND, index: u32) -> Result<Self, String> {
        let dll = library()?;
        unsafe {
            let info: Info = *dll.get(b"WTInfoA").map_err(|e| e.to_string())?;
            let open: Open = *dll.get(b"WTOpenA").map_err(|e| e.to_string())?;
            let close: Close = *dll.get(b"WTClose").map_err(|e| e.to_string())?;
            let read: Read = *dll.get(b"WTPacket").map_err(|e| e.to_string())?;
            let mut lc: LogContext = query(info, 500 + index, 0)
                .or_else(|| query(info, 4, 0))
                .ok_or("无法读取 Wintab 系统上下文，请检查驱动及连接")?;
            lc.device = index;
            let dev = 100 + index;
            if let Some(rate) = query::<u32>(info, dev, 5).filter(|r| *r > 0) {
                lc.rate = rate;
            }
            let pressure: Axis = query(info, dev, 15).ok_or("Wintab 未报告压感轴")?;
            let axes: Option<[Axis; 3]> = query(info, dev, 17);
            let circle = axes
                .filter(|a| a[0].resolution != 0 && a[1].resolution != 0)
                .map(|a| a[1].resolution as f64 / 65536.);
            lc.options |= 4; // CXO_MESSAGES
            lc.message = MESSAGE;
            lc.data = 2 | 4 | 16 | 32 | 64 | 128 | 256 | 1024;
            if circle.is_some() {
                lc.data |= ORIENTATION
            }
            lc.mode = 0;
            lc.movement = lc.data & (128 | 256 | 1024 | ORIENTATION);
            lc.up = lc.down;
            // Identity transform preserves tablet units. Only the preview flips Y.
            lc.output_origin = lc.input_origin;
            lc.output_extent = lc.input_extent;
            if lc.input_extent[..2].contains(&0) {
                return Err("Wintab 坐标范围无效".into());
            }
            let requested = lc.data;
            let ctx = open(hwnd, &mut lc, 1);
            if ctx.is_null() {
                return Err("WTOpenA 失败，请检查 Wacom 驱动".into());
            }
            if lc.data != requested || lc.mode != 0 {
                close(ctx);
                return Err("驱动修改了 Wintab 数据包布局".into());
            }
            #[cfg(test)]
            eprintln!(
                "device {} rate {} pressure {}..{} output {:?} screen {:?}",
                lc.device, lc.rate, pressure.min, pressure.max, lc.output_extent, lc.screen_extent
            );
            let tab = Self {
                ctx,
                lc,
                pressure,
                x_max: query::<Axis>(info, dev, 12).map(|a| a.max),
                y_max: query::<Axis>(info, dev, 13).map(|a| a.max),
                circle,
                read,
                close,
                _dll: dll,
            };
            if let Ok(set) = tab._dll.get::<Queue>(b"WTQueueSizeSet") {
                set(ctx, 512);
            }
            Ok(tab)
        }
    }
    pub fn read(
        &self,
        hwnd: HWND,
        serial: u32,
        context: LPARAM,
        t: Stamp,
    ) -> Result<Vec<PenSample>, String> {
        if context.0 as Context != self.ctx {
            return Ok(vec![]);
        }
        let mut p = Packet::default();
        if unsafe { (self.read)(self.ctx, serial, &mut p) } == 0 {
            return Err(format!("WTPacket 失败 · {serial}"));
        }
        let o = client_origin(hwnd);
        let lc = &self.lc;
        let map = |v: i32, k: usize| {
            let ratio = (v as f64 - lc.input_origin[k] as f64) / lc.input_extent[k] as f64;
            lc.screen_origin[k] as f64
                + lc.screen_extent[k] as f64 * if k == 0 { ratio } else { 1. - ratio }
        };
        let angle = |k: usize| self.circle.map(|_| p.orientation[k]);
        Ok(vec![PenSample {
            device: lc.device as usize,
            flags: p.status,
            event_ms: p.time,
            serial: Some(p.serial),
            cursor: Some(p.cursor),
            buttons: Some(p.buttons),
            x: Some(p.x),
            y: Some(p.y),
            x_max: self.x_max,
            y_max: self.y_max,
            client_x_px: map(p.x, 0) - o.x as f64,
            client_y_px: map(p.y, 1) - o.y as f64,
            pressure: Some(p.pressure as i32),
            pressure_min: Some(self.pressure.min),
            pressure_max: Some(self.pressure.max),
            contact: p.pressure as i32 > self.pressure.min,
            azimuth: angle(0),
            altitude: angle(1),
            twist: angle(2),
            orientation_units_per_circle: self.circle,
            ..PenSample::new(Backend::Wintab, t)
        }])
    }
}
