pub type Point = [f64; 2];

/// Device-independent ink input before document pressure curves. World
/// position is frozen at event time. Pressure includes optional dead-zone
/// calibration but is not clamped here.
/// The platform retains native coordinates, native pressure and batch metadata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawSample {
    pub pos: Point,
    pub time: u64,
    pub pressure: Option<f64>,
}

pub fn normalize(raw: i32, min: i32, max: i32) -> Option<f64> {
    (max > min).then(|| (f64::from(raw) - f64::from(min)) / (f64::from(max) - f64::from(min)))
}
