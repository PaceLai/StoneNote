/// Input calibration, before the document's pressure curve. A zero threshold
/// is a true bypass, including devices that report contact at zero pressure.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct PressureFilter {
    threshold: f64,
    remap: bool,
}

impl PressureFilter {
    pub fn new(per_mille: u32, remap: bool) -> Option<Self> {
        (per_mille <= 500).then_some(Self {
            threshold: f64::from(per_mille) / 1000.,
            remap,
        })
    }

    /// Missing pressure retains the brush fallback. False means a break in
    /// the ink, never a synthetic pointer lift or a zero-width sample.
    pub fn accepts(self, pressure: &mut Option<f64>) -> bool {
        if self.threshold > 0.
            && let Some(p) = pressure
            && p.is_finite()
        {
            // Android MotionEvent delivers f32. Its exact 15% sample, for
            // example, widens to a value just above the f64 threshold.
            if *p <= self.threshold || *p == f64::from(self.threshold as f32) {
                return false;
            }
            if self.remap {
                *p = (*p - self.threshold) / (1. - self.threshold);
            }
        }
        true
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub enum Pressure {
    #[default]
    Linear,
    Gamma(f64),
}
impl Pressure {
    pub fn map(self, value: Option<f64>) -> Option<f64> {
        let p = value.filter(|n| n.is_finite())?.clamp(0., 1.);
        Some(match self {
            Self::Linear => p,
            Self::Gamma(gamma) => p.powf(gamma),
        })
    }
}
