//! Pure ink processing. No window, OS, graphics or clock dependency.
pub mod brush;
pub mod geometry;
mod path;
pub mod pipeline;
pub mod pressure;
pub mod sample;
mod sweep;
pub mod trajectory;

pub use brush::{Brush, BrushPoint};
pub use geometry::{Geometry, Segment};
pub use path::Span;
pub use pipeline::Pipeline;
pub use pressure::{Pressure, PressureFilter};
pub use sample::{Point, RawSample};
pub use sweep::Sweep;
pub use trajectory::{Trajectory, Transform};
