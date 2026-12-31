use stonenote_session::{
    PenBindings, PenButtons, Phase, Pointer, PointerSample, PointerTool, Session, Tilt, TouchFrame,
};

// PointerBuffer.kt, native order: uptime ns, physical x/y, raw pressure,
// tilt, orientation, then four bytes: masked action, tool, cancelled, flags.
const HAS_TILT: u8 = 1;
const STYLUS_PRIMARY: u8 = 32;
const STYLUS_SECONDARY: u8 = 64;

pub const BINDINGS: PenBindings = PenBindings {
    eraser_tip_pans: true,
    secondary_pans: true,
};
pub const ROW: usize = 32;

fn decode(row: &[u8; ROW], density: f64, device: i32, id: u64) -> Result<PointerSample, String> {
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
        tilt: (row[31] & HAS_TILT != 0).then(|| Tilt::PolarRadians {
            tilt: value(20),
            orientation: value(24),
        }),
        in_contact,
        cancelled: row[30] != 0,
        buttons: PenButtons {
            primary: row[31] & STYLUS_PRIMARY != 0,
            secondary: row[31] & STYLUS_SECONDARY != 0,
        },
        pan: false,
    })
}

// Finger batches append the active positions in MotionEvent index order.
// Never retain a borrow of the pooled Android buffer beyond this call.
pub fn touch(
    session: &mut Session,
    density: f64,
    device: i32,
    pointer: i32,
    rows: &[u8],
    positions: &[u8],
    slop: i32,
) -> Result<i32, String> {
    let id = u64::try_from(pointer).map_err(|_| "Invalid pointer")?;
    let (rows, tail) = rows.as_chunks::<ROW>();
    let (points, extra) = positions.as_chunks::<8>();
    if !tail.is_empty() || !extra.is_empty() || points.len() > 32 {
        return Err("Invalid touch frame".into());
    }
    let (last, earlier) = rows.split_last().ok_or("Missing finger sample")?;
    let sample = decode(last, density, device, id)?;
    let history = earlier
        .iter()
        .map(|row| decode(row, density, device, id))
        .collect::<Result<Vec<_>, _>>()?;
    let mut contacts = [[0.; 2]; 32];
    for (point, bytes) in contacts.iter_mut().zip(points) {
        let coord =
            |i| f64::from(f32::from_ne_bytes(bytes[i..i + 4].try_into().unwrap())) / density;
        *point = [coord(0), coord(4)];
        if !point.iter().all(|p| p.is_finite()) {
            return Err("Invalid finger position".into());
        }
    }
    session.touch(TouchFrame {
        sample,
        history: &history,
        contacts: &contacts[..points.len()],
        slop: f64::from(slop) / density,
        pixel: 1. / density,
    });
    Ok(i32::from(session.needs_redraw()))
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
    let (rows, remainder) = bytes.as_chunks::<ROW>();
    if !remainder.is_empty() {
        return Err("Incomplete pointer sample".into());
    }
    for row in rows {
        let sample = decode(row, density, device, id)?;
        let lifted = sample.phase == Phase::Up && session.canvas().is_erasing(id);
        wrote |= session.pointer(sample).is_some();
        // Android has no hover stream bound to this SurfaceView. A stationary
        // lift must also invalidate the last frame containing the eraser ring.
        if lifted && !session.canvas().has_contact() {
            session.request_redraw();
        }
    }
    // Positive means schedule a frame. For the single-stroke benchmark this
    // also reports the cumulative number of samples written to its trial.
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU64;

    fn row(action: u8, time: u64, x: f32, pressure: f32) -> [u8; ROW] {
        let mut out = [0; ROW];
        out[..8].copy_from_slice(&time.to_ne_bytes());
        out[8..12].copy_from_slice(&x.to_ne_bytes());
        out[12..16].copy_from_slice(&4.25_f32.to_ne_bytes());
        out[16..20].copy_from_slice(&pressure.to_ne_bytes());
        out[28] = action;
        out[29] = 2;
        out
    }

    #[test]
    fn finger_frames_scale_slop_and_replay_history_only_after_commit() {
        use stonenote_session::InputMode;
        let mut s = Session::with_input(1000.try_into().unwrap(), InputMode::PenAndFinger);
        let finger = |action, time, x| {
            let mut r = row(action, time, x, 0.75);
            r[29] = 1;
            r
        };
        let pos = |x: f32| [x.to_ne_bytes(), 4.25_f32.to_ne_bytes()].concat();
        touch(&mut s, 2., -1, 7, &finger(0, 1, 8.), &pos(8.), 8).unwrap();
        touch(&mut s, 2., -1, 7, &finger(2, 2, 15.), &pos(15.), 0).unwrap();
        assert!(!s.canvas().has_contact());
        let batch = [finger(2, 3, 15.5), finger(2, 4, 16.)].concat();
        touch(&mut s, 2., -1, 7, &batch, &pos(16.), 0).unwrap();
        assert!(s.canvas().has_contact());
        touch(&mut s, 2., -1, 7, &finger(1, 5, 30.), &[], 0).unwrap();
        let points = s.canvas().strokes()[0].samples();
        assert_eq!(points.len(), 3);
        assert_eq!(points[0].time, 1);
        assert_eq!(points[1].pos, [7.75, 2.125]);
        assert_eq!(points[1].pressure, Some(0.75));
        assert_eq!(points[2].time, 4);
        assert!(!s.canvas().has_contact());
    }

    #[test]
    fn button_bits_do_not_fabricate_tilt_and_history_keeps_the_down_action() {
        use stonenote_session::InputMode;
        let mut session = Session::with_input(1.try_into().unwrap(), InputMode::PenOnly);
        session.set_pen_bindings(BINDINGS);
        for (tool, flags) in [(4, 0), (2, 64), (2, 96)] {
            let mut down = row(0, 1, 10., 0.);
            down[29] = tool;
            down[31] = flags;
            assert_eq!(decode(&down, 2., 3, 7).unwrap().tilt, None);
            let batch = [
                down,
                row(2, 2, 14., 0.5),
                row(2, 3, 20., 0.),
                row(1, 4, 22., 0.),
            ]
            .concat();
            push(&mut session, 2., 3, 7, &batch).unwrap();
            assert!(!session.canvas().has_contact());
        }
        assert_eq!(session.canvas().view.origin, [-15., 0.]);
        assert!(!session.canvas().can_undo());
        let mut primary = row(0, 5, 12., 1.);
        primary[31] = 33;
        let sample = decode(&primary, 2., 3, 7).unwrap();
        assert!(sample.tilt.is_some() && sample.buttons.primary);
        push(&mut session, 2., 3, 7, &primary).unwrap();
        assert!(session.canvas().is_erasing(7));
    }

    #[test]
    fn preserves_history_subpixels_timestamps_and_unclamped_pressure() {
        let mut session = Session::new(NonZeroU64::new(1_000_000_000).unwrap());
        let t = 123_456_789_123_456;
        assert_eq!(push(&mut session, 2., 3, 0, &row(0, t, 1.25, 0.)), Ok(1));
        let history = [row(2, t, 1.5, 1.25), row(2, t + 1, 1.75, 0.5)].concat();
        assert_eq!(push(&mut session, 2., 3, 0, &history), Ok(3));
        let samples = session.canvas().strokes()[0].samples();
        assert_eq!(samples[0].pressure, Some(0.));
        assert_eq!(samples[1].pressure, Some(1.25));
        assert_eq!(samples[1].time, t);
        assert_eq!(samples[2].time, t + 1);
        assert_eq!(samples[2].pos, [0.875, 2.125]);
    }

    #[test]
    fn rapid_taps_and_reused_pointer_stay_separate() {
        let mut session = Session::new(NonZeroU64::new(1_000_000_000).unwrap());
        for i in 0..1000 {
            assert_eq!(
                push(&mut session, 1., 3, 7, &row(0, i, i as f32, 1.)),
                Ok(1)
            );
            if i % 3 != 2 {
                let action = if i % 3 == 0 { 1 } else { 3 };
                push(&mut session, 1., 3, 7, &row(action, i, 0., 0.)).unwrap();
            } // else no UP
        }
        assert_eq!(session.canvas().stroke_count(), 1000);
        assert!(!session.canvas().has_contact());
    }

    #[test]
    fn lift_preserves_metadata_and_preceding_history_without_inking_its_position() {
        let mut session = Session::new(NonZeroU64::new(1_000_000_000).unwrap());
        push(&mut session, 2., -1, 7, &row(5, 1, 5., 0.25)).unwrap();
        let mut up = row(6, 3, 21.5, 0.75);
        up[20..24].copy_from_slice(&0.5_f32.to_ne_bytes());
        up[24..28].copy_from_slice(&(-0.25_f32).to_ne_bytes());
        up[31] = 1;
        let sample = decode(&up, 2., -1, 7).unwrap();
        assert_eq!(sample.phase, Phase::Up);
        assert!(!sample.in_contact);
        assert_eq!(sample.pressure, Some(0.75));
        assert_eq!(
            sample.tilt,
            Some(Tilt::PolarRadians {
                tilt: 0.5,
                orientation: -0.25
            })
        );
        let rows = [row(2, 2, 15., 0.5), up].concat();
        assert_eq!(push(&mut session, 2., -1, 7, &rows), Ok(2));
        assert_eq!(session.cursor(), Some([10.75, 2.125]));
        assert_eq!(session.canvas().strokes()[0].samples()[1].pos[0], 7.5);
        assert!(!session.canvas().has_contact());
    }
}
