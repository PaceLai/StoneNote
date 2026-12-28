use crate::Point;

// Fraction of the width range, after pressure mapping. Preserves the
// original 1.89-unit mouse width for the default 0.6..12.6 pen.
const MISSING_PRESSURE_FRACTION: f64 = 0.1075;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushPoint {
    pub pos: Point,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Brush {
    PressurePen { min: f64, max: f64 },
    Fixed { width: f64 },
}
impl Default for Brush {
    fn default() -> Self {
        Self::PressurePen {
            min: 0.6,
            max: 12.6,
        }
    }
}
impl Brush {
    pub fn width(self, pressure: Option<f64>) -> f32 {
        match self {
            Self::Fixed { width } => width as f32,
            Self::PressurePen { min, max } => {
                (min + (max - min) * pressure.unwrap_or(MISSING_PRESSURE_FRACTION)) as f32
            }
        }
    }
    pub fn max_radius(self) -> f64 {
        0.5 * f64::from(self.width(Some(1.)))
    }
}
