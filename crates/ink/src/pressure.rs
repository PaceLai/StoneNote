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
