use super::{pointer_raw::Raw, *};
use windows::Win32::UI::Input::Pointer::*;

pub fn read(hwnd: HWND, id: u32, backend: Backend, t: Stamp) -> Result<Vec<PenSample>, String> {
    let mut kind = Default::default();
    let mut first = POINTER_PEN_INFO::default();
    unsafe {
        GetPointerType(id, &mut kind).map_err(|e| e.to_string())?;
        if kind != PT_PEN {
            return Ok(vec![]);
        }
        GetPointerPenInfo(id, &mut first).map_err(|e| e.to_string())?;
    }
    let mut n = first.pointerInfo.historyCount.max(1);
    if n > 65536 {
        return Err("历史点数量异常".into());
    }
    let mut pens = vec![first; n as usize];
    if n > 1 {
        unsafe {
            GetPointerPenInfoHistory(id, &mut n, Some(pens.as_mut_ptr()))
                .map_err(|e| e.to_string())?;
        }
        if n as usize != pens.len() {
            return Err("历史点数量不一致".into());
        }
    }
    let raw = if backend == Backend::PointerRaw {
        Some(
            Raw::read(first.pointerInfo.sourceDevice, id, pens.len())
                .map_err(|e| format!("Pointer Raw 读取失败 · {e}"))?,
        )
    } else {
        None
    };
    let origin = client_origin(hwnd);
    // History includes the current point at index zero.
    Ok(pens
        .iter()
        .enumerate()
        .rev()
        .map(|(index, p)| {
            let i = p.pointerInfo;
            let px = i.ptPixelLocationRaw;
            let hm = i.ptHimetricLocationRaw;
            let mut s = PenSample {
                device: i.sourceDevice.0 as usize,
                event_ms: i.dwTime,
                event_qpc: (i.PerformanceCount != 0).then_some(i.PerformanceCount),
                pointer_id: Some(id),
                frame_id: Some(i.frameId),
                history_index: Some(index),
                history_count: Some(pens.len()),
                himetric_x: Some(hm.x),
                himetric_y: Some(hm.y),
                pixel_x: Some(px.x),
                pixel_y: Some(px.y),
                client_x_px: f64::from(px.x - origin.x),
                client_y_px: f64::from(px.y - origin.y),
                flags: i.pointerFlags.0,
                pen_flags: Some(p.penFlags),
                pen_mask: Some(p.penMask),
                contact: i.pointerFlags.contains(POINTER_FLAG_INCONTACT),
                pointer_pressure: Some(p.pressure),
                tilt_x_deg: (p.penMask & PEN_MASK_TILT_X != 0).then_some(p.tiltX),
                tilt_y_deg: (p.penMask & PEN_MASK_TILT_Y != 0).then_some(p.tiltY),
                rotation_deg: (p.penMask & PEN_MASK_ROTATION != 0).then_some(p.rotation),
                ..PenSample::new(backend, t)
            };
            if let Some(raw) = &raw {
                raw.fill(index, &mut s)
            } else {
                s.x = Some(hm.x);
                s.y = Some(hm.y);
                if p.penMask & PEN_MASK_PRESSURE != 0 {
                    s.pressure = Some(p.pressure as i32);
                    s.pressure_min = Some(0);
                    s.pressure_max = Some(1024);
                }
            }
            s
        })
        .collect())
}
