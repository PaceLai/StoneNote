use std::collections::{BTreeMap, VecDeque};
#[derive(Default)]
pub struct Frequency {
    bins: BTreeMap<u64, usize>,
    count: usize,
    sum: f64,
    recent: VecDeque<f64>,
    pub max: f64,
    pub gaps: u64,
    pub backwards: usize,
}
impl Frequency {
    pub fn push(&mut self, dt: Option<f64>, a: Option<u32>, b: Option<u32>) {
        if let (Some(x), Some(y)) = (a, b) {
            let delta = y.wrapping_sub(x);
            if (2..=i32::MAX as u32).contains(&delta) {
                self.gaps += u64::from(delta - 1)
            }
        }
        let Some(ms) = dt else {
            self.backwards += 1;
            return;
        };
        *self.bins.entry((ms * 1e6).round() as u64).or_default() += 1;
        self.count += 1;
        self.sum += ms;
        self.max = self.max.max(ms);
    }
    pub fn quantile(&self, p: usize) -> Option<f64> {
        let mut rank = (self.count * p).div_ceil(100);
        for (&ns, &n) in &self.bins {
            if rank <= n {
                return Some(ns as f64 / 1e6);
            }
            rank -= n;
        }
        None
    }
    pub fn mean(&self) -> Option<f64> {
        (self.count > 0).then_some(self.sum / self.count as f64)
    }
    pub fn rate(&mut self, time: f64, insert: bool) -> usize {
        if insert {
            self.recent.push_back(time)
        }
        while self.recent.front().is_some_and(|x| *x <= time - 1.) {
            self.recent.pop_front();
        }
        self.recent.len()
    }
}
