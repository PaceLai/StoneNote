use crate::sample::PenSample;
pub fn delay(s: &PenSample) -> f64 {
    match s.event_qpc {
        Some(q) => (s.recv_qpc as f64 - q as f64) * 1000. / s.qpc_hz as f64,
        None => (s.recv_tick_ms as u32).wrapping_sub(s.event_ms) as i32 as f64,
    }
}
pub fn interval(a: &PenSample, b: &PenSample) -> Option<f64> {
    let dt = match (a.event_qpc, b.event_qpc) {
        (Some(x), Some(y)) => (y as f64 - x as f64) * 1000. / b.qpc_hz as f64,
        _ => b.event_ms.wrapping_sub(a.event_ms) as i32 as f64,
    };
    (dt >= 0.).then_some(dt)
}
