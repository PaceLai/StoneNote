use serde::Serialize;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub enum Backend {
    #[default]
    Wintab,
    Pointer,
    PointerRaw,
}

#[derive(Default, Debug, Clone, Copy, Serialize)]
pub struct Stamp {
    pub qpc: u64,
    pub tick_ms: u64,
    pub hz: u64,
}

// Flat fields keep missing values distinct from zeros in CSV.
#[derive(Default, Debug, Clone, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct PenSample {
    pub run_id: Option<u64>,
    pub batch_id: Option<u64>,
    pub sample_seq: Option<u64>,
    pub backend: Backend,
    pub device: usize,
    pub event_ms: u32,
    pub event_qpc: Option<u64>,
    pub recv_qpc: u64,
    pub recv_tick_ms: u64,
    pub qpc_hz: u64,
    pub serial: Option<u32>,
    pub pointer_id: Option<u32>,
    pub frame_id: Option<u32>,
    pub history_index: Option<usize>,
    pub history_count: Option<usize>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    // Keep the existing free-test and latency CSV schemas unchanged.
    #[serde(skip)]
    pub x_min: Option<i32>,
    #[serde(skip)]
    pub y_min: Option<i32>,
    pub x_max: Option<i32>,
    pub y_max: Option<i32>,
    pub himetric_x: Option<i32>,
    pub himetric_y: Option<i32>,
    pub pixel_x: Option<i32>,
    pub pixel_y: Option<i32>,
    pub client_x_px: f64,
    pub client_y_px: f64,
    pub contact: bool,
    pub pressure: Option<i32>,
    pub pressure_min: Option<i32>,
    pub pressure_max: Option<i32>,
    pub pointer_pressure: Option<u32>,
    pub tilt_x_deg: Option<i32>,
    pub tilt_y_deg: Option<i32>,
    pub rotation_deg: Option<u32>,
    pub azimuth: Option<i32>,
    pub altitude: Option<i32>,
    pub twist: Option<i32>,
    pub orientation_units_per_circle: Option<f64>,
    pub flags: u32,
    pub pen_flags: Option<u32>,
    pub pen_mask: Option<u32>,
    pub buttons: Option<u32>,
    pub cursor: Option<u32>,
    pub hid_properties: Option<String>,
}
impl PenSample {
    pub fn new(backend: Backend, t: Stamp) -> Self {
        Self {
            backend,
            recv_qpc: t.qpc,
            recv_tick_ms: t.tick_ms,
            qpc_hz: t.hz,
            ..Default::default()
        }
    }
}
