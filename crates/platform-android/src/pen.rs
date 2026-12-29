use stonenote_session::{Phase, Pointer, PointerSample, PointerTool, Session, Tilt};

// PointerBuffer.kt, native order: uptime ns, physical x/y, raw pressure,
// tilt, orientation, then four bytes: masked action, tool, cancelled, hasTilt.
pub const ROW: usize = 32;

fn decode(row: &[u8], density: f64, device: i32, id: u64) -> Result<PointerSample, String> {
    // MotionEvent.ACTION_* and TOOL_TYPE_* are Android ABI values.
    let (phase, in_contact) = match row[28] {
        0 | 5 => (Phase::Down, true),
        1 | 6 => (Phase::Up, false),
        2 => (Phase::Move, true),
        3 => (Phase::Cancel, false),
        _ => return Err("Invalid motion action".into()),
    };
    let tool = match row[29] {
        1 => PointerTool::Finger,
        2 => PointerTool::Pen,
        3 => PointerTool::Mouse,
        4 => PointerTool::Eraser,
        _ => PointerTool::Unknown,
    };
    let value = |i: usize| f32::from_ne_bytes(row[i..i + 4].try_into().unwrap()) as f64;
    let pos = [value(8) / density, value(12) / density];
    let pressure = value(16);
    if !pos.iter().all(|v| v.is_finite()) || !pressure.is_finite() {
        return Err("Invalid pen sample".into());
    }
    Ok(PointerSample {
        pointer: Pointer {
            device: device as u64,
            id,
            tool,
        },
        phase,
        time: u64::from_ne_bytes(row[..8].try_into().unwrap()),
        pos,
        pressure: Some(pressure),
        tilt: (row[31] != 0).then(|| Tilt::PolarRadians {
            tilt: value(20),
            orientation: value(24),
        }),
        in_contact,
        cancelled: row[30] != 0,
        pan: false,
    })
}

pub fn push(
    session: &mut Session,
    density: f64,
    device: i32,
    pointer: i32,
    bytes: &[u8],
) -> Result<i32, String> {
    let id = u64::try_from(pointer).map_err(|_| "Invalid pointer")?;
    let mut wrote = false;
    for row in bytes.chunks_exact(ROW) {
        let sample = decode(row, density, device, id)?;
        let lifted = sample.phase == Phase::Up && session.canvas().is_erasing(id);
        wrote |= session.pointer(sample).is_some();
        // Android has no hover stream bound to this SurfaceView. A stationary
        // lift must also invalidate the last frame containing the eraser ring.
        if lifted && !session.canvas().has_contact() {
            session.request_redraw();
        }
    }
    if wrote {
        Ok(session
            .canvas()
            .strokes()
            .last()
            .ok_or("No stroke")?
            .point_count() as i32)
    } else {
        Ok(i32::from(session.needs_redraw()))
    }
}
