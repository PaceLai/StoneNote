use crate::{Point, RawSample};

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub enum Trajectory {
    #[default]
    Raw,
}
impl Trajectory {
    pub fn position(self, input: &RawSample) -> Point {
        match self {
            Self::Raw => input.pos,
        }
    }
}
