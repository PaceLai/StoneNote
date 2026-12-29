//! Derived from Tablet Bench. Read both arrays inside WM_POINTER, before
//! another message invalidates the history. Windows returns newest first.
use super::*;
use windows::Win32::UI::{Controls::POINTER_DEVICE_PROPERTY as Property, Input::Pointer::*};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mapping {
    Hid,
    Himetric,
    Pixel,
}

pub struct Sample {
    pub device: usize,
    pub pointer: u32,
    pub qpc: u64,
    pub millis: u32,
    pub flags: u32,
    pub index: u32,
    pub count: u32,
    pub contact: bool,
    pub down: bool,
    pub up: bool,
    pub cancelled: bool,
    pub barrel: bool,
    pub eraser: bool,
    pub pos: Point,
    pub mapping: Mapping,
    pub pixel: [i32; 2],
    pub himetric: [i32; 2],
    pub raw: [Option<i32>; 2],
    pub pressure: Option<i32>,
    pub range: Option<(i32, i32)>,
    pub standard_pressure: u32,
    pub tilt: [i32; 2],
    pub mask: u32,
}
impl Sample {
    pub fn tilt_degrees(&self) -> Option<Point> {
        let axes = PEN_MASK_TILT_X | PEN_MASK_TILT_Y;
        (self.mask & axes == axes).then(|| self.tilt.map(f64::from))
    }

    pub fn normalized(&self) -> Option<f64> {
        let (min, max) = self.range?;
        let raw = self.pressure?;
        stonenote_ink::sample::normalize(raw, min, max)
    }
}

fn project(v: i32, lo: i32, hi: i32, start: i32, end: i32) -> f64 {
    start as f64 + (v as f64 - lo as f64) * (end as f64 - start as f64) / (hi as f64 - lo as f64)
}
fn map(
    pixel: [i32; 2],
    hm: [i32; 2],
    hid: [Option<(i32, i32, i32)>; 2],
    rects: Option<(RECT, RECT)>,
) -> (Point, Mapping) {
    // Precision mode and driver-defined tablet areas can change the transform
    // independently of DPI. Never extrapolate from desktop dimensions.
    let reference = pixel.map(f64::from);
    let matches = |p: Point| (0..2).all(|i| (p[i] - reference[i]).abs() <= 1.0);
    if let Some((dev, scr)) = rects {
        let spans = [(scr.left, scr.right), (scr.top, scr.bottom)];
        if let [Some(x), Some(y)] = hid {
            let p = std::array::from_fn(|i| {
                let (v, l, h) = [x, y][i];
                let (a, b) = spans[i];
                project(v, l, h, a, b)
            });
            if matches(p) {
                return (p, Mapping::Hid);
            }
        }
        let p = [
            project(hm[0], dev.left, dev.right, scr.left, scr.right),
            project(hm[1], dev.top, dev.bottom, scr.top, scr.bottom),
        ];
        if matches(p) {
            return (p, Mapping::Himetric);
        }
    }
    (reference, Mapping::Pixel)
}
pub fn read(hwnd: HWND, id: u32) -> Result<Vec<Sample>, String> {
    let mut kind = Default::default();
    let mut first = POINTER_PEN_INFO::default();
    unsafe {
        GetPointerType(id, &mut kind).map_err(|e| e.to_string())?;
        if kind != PT_PEN {
            return Ok(vec![]);
        }
        GetPointerPenInfo(id, &mut first).map_err(|e| e.to_string())?;
    }
    let device = first.pointerInfo.sourceDevice;
    let mut n = first.pointerInfo.historyCount.max(1);
    if n > 65536 {
        return Err("笔历史长度异常".into());
    }
    let mut pens = vec![first; n as usize];
    let mut m = 0;
    let mut dev = RECT::default();
    let mut scr = RECT::default();
    let mut origin = POINT::default();
    let (props, data, rects, scale) = unsafe {
        if n > 1 {
            GetPointerPenInfoHistory(id, &mut n, Some(pens.as_mut_ptr()))
                .map_err(|e| e.to_string())?;
            if pens.len() != n as usize {
                return Err("历史数量变化".into());
            }
        }
        GetPointerDeviceProperties(device, &mut m, None).map_err(|e| e.to_string())?;
        if m == 0 || m > 4096 || m as u64 * n as u64 > 4_194_304 {
            return Err("HID 属性异常".into());
        }
        let mut props = vec![Property::default(); m as usize];
        GetPointerDeviceProperties(device, &mut m, Some(props.as_mut_ptr()))
            .map_err(|e| e.to_string())?;
        if m as usize != props.len() {
            return Err("HID 属性变化".into());
        }
        let mut data = vec![0; m as usize * n as usize];
        GetRawPointerDeviceData(id, n, &props, data.as_mut_ptr()).map_err(|e| e.to_string())?;
        let rects = GetPointerDeviceRects(device, &mut dev, &mut scr)
            .ok()
            .map(|_| (dev, scr));
        ClientToScreen(hwnd, &mut origin)
            .ok()
            .map_err(|e| e.to_string())?;
        (props, data, rects, dpi(hwnd))
    };
    Ok(pens
        .iter()
        .enumerate()
        .rev()
        .map(|(index, pen)| {
            let pi = pen.pointerInfo;
            let mut hid = [None; 2];
            let mut pressure = None;
            let mut range = None;
            for (p, &v) in props.iter().zip(&data[index * m as usize..]) {
                match (p.usagePageId, p.usageId) {
                    (1, k @ (48 | 49)) => {
                        hid[k as usize - 48] = Some((v, p.logicalMin, p.logicalMax))
                    }
                    (13, 48) => {
                        pressure = Some(v);
                        range = Some((p.logicalMin, p.logicalMax));
                    }
                    _ => (),
                }
            }
            let pixel = [pi.ptPixelLocationRaw.x, pi.ptPixelLocationRaw.y];
            let himetric = [pi.ptHimetricLocationRaw.x, pi.ptHimetricLocationRaw.y];
            let (screen, mapping) = map(pixel, himetric, hid, rects);
            Sample {
                device: pi.sourceDevice.0 as usize,
                pointer: id,
                qpc: pi.PerformanceCount,
                millis: pi.dwTime,
                flags: pi.pointerFlags.0,
                index: index as u32,
                count: n,
                contact: pi.pointerFlags.contains(POINTER_FLAG_INCONTACT),
                down: pi.pointerFlags.contains(POINTER_FLAG_DOWN),
                up: pi.pointerFlags.contains(POINTER_FLAG_UP),
                cancelled: pi.pointerFlags.contains(POINTER_FLAG_CANCELED),
                barrel: pen.penFlags & PEN_FLAG_BARREL != 0,
                eraser: pen.penFlags & PEN_FLAG_ERASER != 0,
                pos: [
                    (screen[0] - origin.x as f64) / scale,
                    (screen[1] - origin.y as f64) / scale,
                ],
                mapping,
                pixel,
                himetric,
                raw: hid.map(|x| x.map(|p| p.0)),
                pressure,
                range,
                standard_pressure: pen.pressure,
                tilt: [pen.tiltX, pen.tiltY],
                mask: pen.penMask,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    #[test]
    fn precision_mode_preserves_subpixels() {
        let r = Some((rect(0, 0, 24000, 13500), rect(-800, 100, 640, 360)));
        let pos = |x| {
            map(
                [-480, 280],
                [12000, 6750],
                [Some((x, 0, 32767)), Some((16384, 0, 32767))],
                r,
            )
        };
        assert_eq!(pos(16384).1, Mapping::Hid);
        assert!(pos(16385).0[0] > pos(16384).0[0]);
    }
    #[test]
    fn driver_crop_and_unknown_mapping() {
        let r = Some((rect(500, 500, 2000, 2000), rect(0, 0, 1000, 1000)));
        let hid = [Some((100, 0, 1024)); 2];
        assert_eq!(
            map([500; 2], [1501; 2], hid, r),
            ([500.5; 2], Mapping::Himetric)
        );
        assert_eq!(
            map([700; 2], [1501; 2], hid, r),
            ([700.; 2], Mapping::Pixel)
        );
    }
}
