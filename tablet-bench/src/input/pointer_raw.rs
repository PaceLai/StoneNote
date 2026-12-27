use crate::sample::PenSample;
use std::fmt::Write;
use windows::Win32::{
    Foundation::HANDLE,
    UI::{Controls::POINTER_DEVICE_PROPERTY as Property, Input::Pointer::*},
};

pub struct Raw {
    props: Vec<Property>,
    values: Vec<i32>,
}

impl Raw {
    pub fn read(device: HANDLE, id: u32, count: usize) -> Result<Self, String> {
        let mut n = 0;
        unsafe {
            GetPointerDeviceProperties(device, &mut n, None).map_err(|e| e.to_string())?;
            if n == 0 || n > 4096 {
                return Err("设备没有可用的 HID 属性".into());
            }
            let mut props = vec![Property::default(); n as usize];
            GetPointerDeviceProperties(device, &mut n, Some(props.as_mut_ptr()))
                .map_err(|e| e.to_string())?;
            if n == 0 || n as usize > props.len() {
                return Err("设备属性已改变".into());
            }
            props.truncate(n as usize);
            let mut values = vec![0; count * props.len()];
            GetRawPointerDeviceData(id, count as u32, &props, values.as_mut_ptr())
                .map_err(|e| e.to_string())?;
            Ok(Self { props, values })
        }
    }
    pub fn fill(&self, index: usize, s: &mut PenSample) {
        let mut raw = String::new();
        for (p, v) in self
            .props
            .iter()
            .zip(self.values[index * self.props.len()..].iter().copied())
        {
            let _ = write!(
                raw,
                "{:04X}.{:04X}={},{},{},{},{},{},{}|",
                p.usagePageId,
                p.usageId,
                v,
                p.logicalMin,
                p.logicalMax,
                p.physicalMin,
                p.physicalMax,
                p.unit,
                p.unitExponent
            );
            match (p.usagePageId, p.usageId) {
                (1, 0x30) => {
                    s.x = Some(v);
                    s.x_min = Some(p.logicalMin);
                    s.x_max = Some(p.logicalMax)
                }
                (1, 0x31) => {
                    s.y = Some(v);
                    s.y_min = Some(p.logicalMin);
                    s.y_max = Some(p.logicalMax)
                }
                (13, 0x30) => {
                    s.pressure = Some(v);
                    s.pressure_min = Some(p.logicalMin);
                    s.pressure_max = Some(p.logicalMax)
                }
                _ => {}
            }
        }
        s.hid_properties = Some(raw);
    }
}
#[test]
fn hid_rows_keep_native_pressure_and_vendor_fields() {
    let props = [
        (1, 48, 45000),
        (1, 49, 32000),
        (13, 48, 8191),
        (0xff00, 2, 255),
    ]
    .map(|(page, id, max)| Property {
        usagePageId: page,
        usageId: id,
        logicalMax: max,
        ..Default::default()
    })
    .to_vec();
    let raw = Raw {
        props,
        values: vec![12, 18, 3000, 4, 11, 17, 2500, 5],
    };
    let mut s = PenSample {
        pointer_pressure: Some(300),
        ..Default::default()
    };
    raw.fill(1, &mut s);
    assert_eq!(
        (s.x, s.y, s.pressure, s.pressure_max),
        (Some(11), Some(17), Some(2500), Some(8191))
    );
    assert_eq!(s.pointer_pressure, Some(300));
    assert!(s.hid_properties.unwrap().contains("FF00.0002=5,"));
}
