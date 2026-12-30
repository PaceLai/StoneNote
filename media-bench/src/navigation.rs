//! Deterministic viewport trace. Actual CPU pixels are retained, no GPU or vsync.
use crate::raster::{Raster, TILE};
use hayro::vello_cpu::Pixmap;
use std::{collections::VecDeque, time::Instant};

#[derive(Clone, Copy, PartialEq)]
struct Key {
    zoom: usize,
    x: usize,
    y: usize,
}
const CAP: usize = 12;

#[derive(Default)]
struct Tiles(VecDeque<(Key, Pixmap)>);
impl Tiles {
    fn access(&mut self, key: Key, render: impl FnOnce() -> Pixmap) -> bool {
        if let Some(idx) = self.0.iter().position(|p| p.0 == key) {
            let hit = self.0.remove(idx).unwrap();
            self.0.push_back(hit);
            return true;
        }
        if self.0.len() == CAP {
            self.0.pop_front();
        }
        self.0.push_back((key, render()));
        false
    }
}

pub fn run(pdf: &Raster<'_>) {
    let mut tiles = Tiles::default();
    let mut hits = 0;
    let mut misses = 0;
    let mut peak = 0;
    let mut fallback = 0;
    let mut cost = Vec::new();
    let [w, h] = pdf.size();
    // A 1024 px viewport, zoom around page centre then pan down and back.
    // Probe coarse coverage before filling misses, with a fixed tile budget.
    for zoom in [1, 2, 4, 2, 1] {
        let x = (w * zoom).saturating_sub(1024) / 2;
        let max_y = (h * zoom).saturating_sub(1024);
        let start = max_y / 2;
        for i in (0..=8).chain((0..8).rev()) {
            let y = (start + i * 128).min(max_y);
            let t = Instant::now();
            for ty in y / TILE..(y + 1024).min(h * zoom).div_ceil(TILE) {
                for tx in x / TILE..(x + 1024).min(w * zoom).div_ceil(TILE) {
                    let key = Key { zoom, x: tx, y: ty };
                    let parent = Key {
                        zoom: zoom / 2,
                        x: tx / 2,
                        y: ty / 2,
                    };
                    let coarse = tiles.0.iter().any(|p| p.0 == parent);
                    if tiles.access(key, || {
                        pdf.region(zoom, [tx * TILE, ty * TILE], [TILE; 2], 2)
                    }) {
                        hits += 1;
                    } else {
                        misses += 1;
                        fallback += usize::from(coarse);
                    }
                    peak = peak.max(tiles.0.len());
                }
            }
            cost.push(t.elapsed());
        }
    }
    println!(
        "navigation views={} hits={hits} misses={misses} parent_available={fallback} peak_rgba_bytes={} synchronous_fill {}",
        cost.len(),
        peak * (TILE + 4).pow(2) * 4,
        crate::stats(&mut cost)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lru_and_zoom_isolation() {
        let mut cache = Tiles::default();
        let key = |x| Key { zoom: 1, x, y: 0 };
        for x in 0..CAP {
            assert!(!cache.access(key(x), || Pixmap::new(1, 1)));
        }
        assert!(cache.access(key(0), || panic!()));
        assert!(!cache.access(Key { zoom: 2, ..key(0) }, || Pixmap::new(1, 1)));
        assert!(cache.access(key(0), || panic!()));
        assert!(!cache.access(key(1), || Pixmap::new(1, 1)));
        assert_eq!(cache.0.len(), CAP);
    }
}
