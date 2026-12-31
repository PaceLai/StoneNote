use super::{EditSession, Session, guard};
use stonenote_core::{BlendMode, StrokeStyle};
use stonenote_ink::{Brush, Geometry, Pipeline, Pressure};

/// Command 14 uses the existing numeric command ABI. Decode all three
/// values before updating the next pen, independent of the current tool.
pub(super) fn set_pen_color(
    session: &mut EditSession,
    [rgb, opacity, blend]: [f64; 3],
) -> Result<(), String> {
    if !(0.0..=0xffffff as f64).contains(&rgb)
        || rgb.fract() != 0.
        || !(0.0..=255.).contains(&opacity)
        || opacity.fract() != 0.
    {
        return Err("颜色或不透明度超出范围".into());
    }
    let blend = match blend {
        0. => BlendMode::Normal,
        1. => BlendMode::Multiply,
        _ => return Err("未知颜色混合模式".into()),
    };
    let [_, r, g, b] = (rgb as u32).to_be_bytes();
    session.set_pen_style(StrokeStyle {
        rgb: [r, g, b],
        opacity: opacity as u8,
        blend,
        ..session.canvas().pen_style()
    });
    Ok(())
}

#[unsafe(no_mangle)]
extern "C" fn sn_pressure_filter(
    s: &mut Session,
    per_mille: u32,
    remap: u32,
    out: *mut u16,
) -> i32 {
    guard(out, -1, || {
        if remap > 1 || !s.edit.set_pressure_filter(per_mille, remap != 0) {
            return Err("压感过滤参数超出范围".into());
        }
        Ok(0)
    })
}

// Matches Native.InkSettings. Validate the entire snapshot before applying it.
#[repr(C)]
#[derive(Clone, Copy)]
struct InkSettings {
    brush: u32,
    pressure: u32,
    geometry: u32,
    antialias: u32,
    min: f64,
    max: f64,
    fixed: f64,
    gamma: f64,
}
impl InkSettings {
    fn decode(self) -> Result<(Pipeline, Geometry, bool), String> {
        if !(0.1..=32.).contains(&self.min)
            || !(self.min..=32.).contains(&self.max)
            || !(0.1..=32.).contains(&self.fixed)
            || !(0.25..=4.).contains(&self.gamma)
            || self.antialias > 1
        {
            return Err("笔宽或压感参数超出范围".into());
        }
        let brush = match self.brush {
            0 => Brush::PressurePen {
                min: self.min,
                max: self.max,
            },
            1 => Brush::Fixed { width: self.fixed },
            _ => return Err("未知笔刷".into()),
        };
        let pressure = match self.pressure {
            0 => Pressure::Linear,
            1 => Pressure::Gamma(self.gamma),
            _ => return Err("未知压感算法".into()),
        };
        let geometry = match self.geometry {
            0 => Geometry::Projected,
            1 => Geometry::Tangent,
            _ => return Err("未知几何算法".into()),
        };
        Ok((
            Pipeline {
                pressure,
                brush,
                ..Default::default()
            },
            geometry,
            self.antialias != 0,
        ))
    }
}
#[unsafe(no_mangle)]
extern "C" fn sn_configure(s: &mut Session, options: &InkSettings, out: *mut u16) -> i32 {
    guard(out, -1, || {
        let (ink, geometry, aa) = options.decode()?;
        let scene = &mut s.gpu.scene;
        s.edit.set_pen_style(StrokeStyle {
            brush: ink.brush,
            ..s.edit.canvas().pen_style()
        });
        s.edit.set_appearance(ink.pressure, geometry, options.gamma);
        if scene.antialias != aa {
            scene.antialias = aa;
            s.edit.request_redraw();
        }
        Ok(0)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use stonenote_session::{Phase, Pointer, PointerSample, PointerTool};

    fn pen(phase: Phase, time: u64) -> PointerSample {
        PointerSample {
            pointer: Pointer {
                device: 0,
                id: 1,
                tool: PointerTool::Pen,
            },
            phase,
            time,
            pos: [time as f64; 2],
            pressure: None,
            tilt: None,
            in_contact: phase != Phase::Up,
            cancelled: false,
            buttons: Default::default(),
            pan: false,
        }
    }

    #[test]
    fn color_command_is_atomic_and_latched_on_next_down() {
        let mut c = EditSession::new(1.try_into().unwrap());
        let style = StrokeStyle {
            brush: Brush::Fixed { width: 7.5 },
            ..Default::default()
        };
        c.set_pen_style(style);
        let id = c.pointer(pen(Phase::Down, 1));
        set_pen_color(&mut c, [0xffe000 as f64, 166., 1.]).unwrap();
        assert_eq!(c.pointer(pen(Phase::Move, 2)), id);
        c.pointer(pen(Phase::Up, 2));
        assert_eq!(c.canvas().strokes()[0].style(), style);
        let marker = StrokeStyle {
            rgb: [255, 224, 0],
            opacity: 166,
            blend: BlendMode::Multiply,
            ..style
        };
        assert_eq!(c.canvas().pen_style(), marker);
        for invalid in [
            [f64::NAN, 255., 0.],
            [-1., 255., 0.],
            [0x1000000 as f64, 255., 0.],
            [1.5, 255., 0.],
            [0., f64::INFINITY, 1.],
            [0., 256., 0.],
            [0., 1.2, 0.],
            [0., 10., 2.],
        ] {
            assert!(set_pen_color(&mut c, invalid).is_err());
            assert_eq!(c.canvas().pen_style(), marker);
        }
        c.pointer(pen(Phase::Down, 3));
        c.pointer(pen(Phase::Up, 3));
        assert_eq!(c.canvas().strokes()[1].style(), marker);
        assert!(c.command(crate::Command::Undo, 4, [640., 480.]));
        let revision = c.canvas().edit_revision();
        set_pen_color(&mut c, [0x171c24 as f64, 255., 0.]).unwrap();
        assert_eq!(c.canvas().pen_style(), style);
        assert_eq!(c.canvas().edit_revision(), revision);
        assert!(c.command(crate::Command::Redo, 5, [640., 480.]));
        assert_eq!(c.canvas().strokes()[1].style(), marker);
    }

    #[test]
    fn changing_pen_color_does_not_end_an_eraser_gesture() {
        let mut c = EditSession::new(1.try_into().unwrap());
        let tool = stonenote_core::Tool::AreaEraser { diameter_dip: 10 };
        c.set_tool(tool);
        c.pointer(pen(Phase::Down, 1));
        set_pen_color(&mut c, [0x0152fa as f64, 77., 0.]).unwrap();
        assert_eq!(c.canvas().pen_style().rgb, [1, 82, 250]);
        assert_eq!(c.canvas().tool(), tool);
        assert!(c.canvas().is_erasing(1));
        assert!(!c.canvas().can_undo());
    }
    const BASE: InkSettings = InkSettings {
        brush: 0,
        pressure: 0,
        geometry: 0,
        antialias: 1,
        min: 0.6,
        max: 12.6,
        fixed: 2.,
        gamma: 2.,
    };
    #[test]
    fn options_validate_before_applying() {
        assert_eq!(std::mem::size_of::<InkSettings>(), 48);
        assert_eq!(BASE.decode().unwrap().0, Pipeline::default());
        for invalid in [
            InkSettings { min: 13., ..BASE },
            InkSettings {
                gamma: f64::NAN,
                ..BASE
            },
            InkSettings {
                geometry: 99,
                ..BASE
            },
            InkSettings {
                pressure: 9,
                ..BASE
            },
        ] {
            assert!(invalid.decode().is_err());
        }
    }
    #[test]
    fn gamma_and_fixed_width_are_independent() {
        let (ink, _, _) = InkSettings {
            pressure: 1,
            ..BASE
        }
        .decode()
        .unwrap();
        assert_eq!(ink.width(Some(0.5)), 3.6);
        let (fixed, _, _) = InkSettings {
            brush: 1,
            pressure: 1,
            ..BASE
        }
        .decode()
        .unwrap();
        assert_eq!(fixed.width(Some(0.5)), 2.);
        assert_eq!(fixed.width(None), 2.);
    }
}
