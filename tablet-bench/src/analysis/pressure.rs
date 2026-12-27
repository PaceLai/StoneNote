use std::collections::HashSet;
#[derive(Default)]
pub struct Range {
    pub min: i32,
    pub max: i32,
    pub step: u32,
    pub values: HashSet<i32>,
}
impl Range {
    pub fn add(&mut self, v: Option<i32>) {
        let Some(v) = v else { return };
        if !self.values.insert(v) {
            return;
        }
        if self.values.len() == 1 {
            self.min = v;
            self.max = v;
            return;
        }
        let mut d = self.min.abs_diff(v);
        while d != 0 {
            (self.step, d) = (d, self.step % d)
        }
        self.min = self.min.min(v);
        self.max = self.max.max(v);
    }
}
