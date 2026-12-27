use crate::Point;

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
                pressure.map_or(1.89, |p| min + (max - min) * p) as f32
            }
        }
    }
    pub fn max_radius(self) -> f64 {
        0.5 * f64::from(self.width(Some(1.)).max(self.width(None)))
    }
}
