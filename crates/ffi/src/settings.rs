use super::{Session, guard};
use stonenote_ink::{Brush, Geometry, Pipeline, Pressure};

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
        if (s.canvas.ink(), s.canvas.geometry(), scene.antialias) != (ink, geometry, aa) {
            s.canvas.set_ink(ink, geometry);
            scene.antialias = aa;
            s.dirty = true;
        }
        Ok(0)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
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
