//! Pure ink processing. No window, OS, graphics or clock dependency.
pub mod brush;
pub mod geometry;
pub mod pipeline;
pub mod pressure;
pub mod sample;
pub mod trajectory;

pub use brush::{Brush, BrushPoint};
pub use geometry::{Geometry, Segment};
pub use pipeline::Pipeline;
pub use pressure::Pressure;
pub use sample::{Point, RawSample};
pub use trajectory::Trajectory;
