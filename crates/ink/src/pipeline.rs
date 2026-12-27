use crate::{Brush, BrushPoint, Pressure, RawSample, Segment, Trajectory};

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Pipeline {
    pub trajectory: Trajectory,
    pub pressure: Pressure,
    pub brush: Brush,
}
impl Pipeline {
    pub fn width(self, pressure: Option<f64>) -> f32 {
        self.brush.width(self.pressure.map(pressure))
    }
    pub fn point(self, raw: &RawSample) -> BrushPoint {
        BrushPoint {
            pos: self.trajectory.position(raw),
            width: self.width(raw.pressure),
        }
    }
    /// First segment is a tap. On an incremental append, join to exactly
    /// one preceding sample, without reprocessing the immutable prefix.
    pub fn segments(self, raw: &[RawSample], first: usize) -> impl Iterator<Item = Segment> + '_ {
        let mut previous = first
            .checked_sub(1)
            .and_then(|i| raw.get(i))
            .map(|p| self.point(p));
        raw[first..].iter().map(move |p| {
            let end = self.point(p);
            let start = previous.replace(end).unwrap_or(end);
            Segment { start, end }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn append_matches_one_pass_without_changing_input() {
        let raw = [0., 0.2, 1.4, 0.7].map(|p| RawSample {
            pos: [1e12 + p, 2.],
            time: 5,
            pressure: Some(p),
        });
        let original = raw;
        let pipeline = Pipeline::default();
        let all: Vec<_> = pipeline.segments(&raw, 0).collect();
        let chunks: Vec<_> = pipeline
            .segments(&raw[..2], 0)
            .chain(pipeline.segments(&raw, 2))
            .collect();
        assert_eq!(all, chunks);
        assert_eq!(all[0].start, all[0].end);
        assert_eq!(all[2].end.width, 12.6);
        assert!(all[1].local_discs(raw[0].pos)[1][0] > 0.);
        assert_eq!(raw, original);
    }
    #[test]
    fn linear_pressure_keeps_all_8192_steps() {
        let width = |p| Pipeline::default().width(p);
        assert_eq!(width(None), 1.89);
        assert_eq!(width(Some(0.0)), 0.6);
        assert_eq!(width(Some(0.5)), 6.6);
        assert_eq!(width(Some(1.0)), 12.6);
        assert_eq!(width(Some(1.1)), 12.6);
        let mut last = width(Some(0.0));
        for raw in 1..=8191 {
            let next = width(Some(f64::from(raw) / 8191.0));
            assert!(next > last);
            assert!((next - last - 12.0 / 8191.0).abs() < 1e-6);
            last = next;
        }
    }
}
