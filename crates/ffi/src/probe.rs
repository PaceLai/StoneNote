//! Only the standalone Windows hit-testing experiment uses these exports.
use super::Session;

#[unsafe(no_mangle)]
extern "C" fn sn_probe_region(s: &mut Session, left: i32, top: i32, right: i32, bottom: i32) {
    let rect = (left < right && top < bottom).then_some([left, top, right, bottom]);
    s.input.set_exclusions(Some(s.area), [rect, None]);
}

#[repr(C)]
#[derive(Default)]
struct Reading {
    strokes: usize,
    points: usize,
    inside: usize,
    pressure: usize,
    writing: i32,
}

// Only called at diagnostic refresh, never on the input thread. Reproject
// the most recent stroke into the current view of this infinite canvas.
#[unsafe(no_mangle)]
extern "C" fn sn_probe_read(s: &Session, x: f64, y: f64, w: f64, h: f64, out: &mut Reading) {
    *out = read(s.edit.canvas(), x, y, w, h);
}

fn read(c: &stonenote_core::Canvas, x: f64, y: f64, w: f64, h: f64) -> Reading {
    let mut out = Reading {
        strokes: c.stroke_count(),
        writing: c.writing_page().is_some() as i32,
        ..Reading::default()
    };
    if let Some(last) = c.strokes().last() {
        for sample in last.samples() {
            let [px, py] = c.view.screen(sample.pos);
            out.points += 1;
            if (x..x + w).contains(&px) && (y..y + h).contains(&py) {
                out.inside += 1;
                out.pressure += sample.pressure.is_some() as usize;
            }
        }
    }
    out
}

#[cfg(test)]
#[test]
fn count_subpixel_samples_and_pressure_after_zoom() {
    let mut c = stonenote_core::Canvas::default();
    for (i, x) in [9.75, 10., 10.25, 19.75, 20.].into_iter().enumerate() {
        c.contact(1, i as u64, [x, 10.], (i != 2).then_some(x / 20.), false);
    }
    let r = read(&c, 10., 10., 10., 1.);
    assert_eq!(
        (r.writing, r.strokes, r.points, r.inside, r.pressure),
        (1, 1, 5, 3, 2)
    );
    c.end(1);
    c.zoom(10, [0., 0.], 2.);
    let r = read(&c, 20., 20., 20., 2.);
    assert_eq!((r.writing, r.inside, r.pressure), (0, 3, 2));
}
