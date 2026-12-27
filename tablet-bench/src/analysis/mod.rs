pub mod frequency;
pub mod latency;
pub mod pressure;
use crate::sample::PenSample;
#[derive(Default)]
pub struct Stats {
    pub freq: frequency::Frequency,
    pub pressure: pressure::Range,
    pub x: pressure::Range,
    pub y: pressure::Range,
    pub latency: f64,
    pub same_pixel_changes: usize,
    pub rates: Vec<[f64; 2]>,
    pub pressures: Vec<[f64; 2]>,
}
impl Stats {
    pub fn add(&mut self, s: &PenSample, prev: Option<&PenSample>, start: u64) {
        if let Some(a) = prev {
            if a.device == s.device
                && a.contact
                && s.contact
                && a.pointer_id == s.pointer_id
                && (a.client_x_px.floor(), a.client_y_px.floor())
                    == (s.client_x_px.floor(), s.client_y_px.floor())
                && (a.x.zip(s.x).is_some_and(|(x, y)| x != y)
                    || a.y.zip(s.y).is_some_and(|(x, y)| x != y))
            {
                self.same_pixel_changes += 1;
            }
            self.freq.push(latency::interval(a, s), a.serial, s.serial)
        }
        self.pressure.add(s.pressure);
        self.x.add(s.x);
        self.y.add(s.y);
        self.latency += latency::delay(s);
        let time = (s.recv_qpc - start) as f64 / s.qpc_hz as f64;
        let hz = self.freq.rate(time, true);
        self.rates.push([time, hz as f64]);
        if let Some(p) = s.pressure {
            self.pressures.push([time, p as f64])
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn includes_zeroes_gaps_and_wrap() {
        let mut f = frequency::Frequency::default();
        for i in 0..100 {
            f.push(Some(i as f64), None, None)
        }
        assert_eq!(f.quantile(50), Some(49.));
        assert_eq!(f.quantile(95), Some(94.));
        assert_eq!(f.quantile(99), Some(98.));
        assert_eq!(f.mean(), Some(49.5));
        assert_eq!(f.max, 99.);
        f.push(None, Some(u32::MAX), Some(2));
        assert_eq!((f.backwards, f.gaps), (1, 2));
        for i in 0..300 {
            f.rate(i as f64 / 300., true);
        }
        assert_eq!(f.rate(0.999, false), 300);
        assert_eq!(f.rate(1., false), 299);
        assert_eq!(f.rate(2., false), 0);
    }
    #[test]
    fn raw_quantization() {
        let mut r = pressure::Range::default();
        for p in [Some(10), Some(26), None, Some(2), Some(2), Some(6)] {
            r.add(p)
        }
        assert_eq!((r.min, r.max, r.step, r.values.len()), (2, 26, 4, 4));
    }
    #[test]
    fn timing() {
        let mut a = PenSample {
            event_ms: u32::MAX,
            ..Default::default()
        };
        let mut b = PenSample {
            event_ms: 2,
            recv_tick_ms: 8,
            ..Default::default()
        };
        assert_eq!(latency::interval(&a, &b), Some(3.));
        assert_eq!(latency::delay(&b), 6.);
        a.event_qpc = Some(50);
        b.event_qpc = Some(75);
        b.recv_qpc = 100;
        b.qpc_hz = 10000;
        assert_eq!(latency::interval(&a, &b), Some(2.5));
        assert_eq!(latency::delay(&b), 2.5);
        assert_eq!(latency::interval(&b, &a), None);
    }
}
