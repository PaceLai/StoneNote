use crate::{Point, RawSample};

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub enum Trajectory {
    #[default]
    Raw,
    Placed(Transform),
}
impl Trajectory {
    pub fn position(self, input: &RawSample) -> Point {
        match self {
            Self::Raw => input.pos,
            Self::Placed(t) => t.map(input.pos),
        }
    }
}

/// Orientation-preserving similarity. The x axis stores scale times
/// (cos(angle), sin(angle)). Positive angles turn clockwise on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    axis: Point,
    offset: Point,
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            axis: [1., 0.],
            offset: [0.; 2],
        }
    }
}
impl Transform {
    pub fn new(axis: Point, offset: Point) -> Option<Self> {
        let t = Self { axis, offset };
        ((1e-12..=1e12).contains(&t.scale()) && offset.iter().all(|x| x.abs() <= 1e30)).then_some(t)
    }
    pub fn around(pivot: Point, scale: f64, radians: f64, delta: Point) -> Option<Self> {
        if scale <= 0. {
            return None;
        }
        let (s, c) = radians.sin_cos();
        let t = Self::new([scale * c, scale * s], [0.; 2])?;
        let p = t.vector(pivot);
        Self::new(
            t.axis,
            std::array::from_fn(|i| (pivot[i] - p[i]) + delta[i]),
        )
    }
    pub fn axis(self) -> Point {
        self.axis
    }
    pub fn offset(self) -> Point {
        self.offset
    }
    pub fn scale(self) -> f64 {
        self.axis[0].hypot(self.axis[1])
    }
    pub fn angle(self) -> f64 {
        self.axis[1].atan2(self.axis[0])
    }
    pub fn vector(self, [x, y]: Point) -> Point {
        let [a, b] = self.axis;
        [a * x - b * y, b * x + a * y]
    }
    pub fn map(self, p: Point) -> Point {
        let [x, y] = self.vector(p);
        [x + self.offset[0], y + self.offset[1]]
    }
    pub fn then(self, next: Self) -> Option<Self> {
        Self::new(next.vector(self.axis), next.map(self.offset))
    }
}
