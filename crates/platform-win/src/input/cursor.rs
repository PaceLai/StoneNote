use super::*;
use std::collections::VecDeque;
use stonenote_core::PointerAppearance;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Hand,
    Eraser,
    Circle {
        diameter: u32,
        border: u32,
        rgb: [u8; 3],
    },
}

impl Cursor {
    pub fn from_appearance(appearance: PointerAppearance, scale: f64) -> Self {
        let (dip, border, rgb) = match appearance {
            PointerAppearance::Default => return Self::Arrow,
            PointerAppearance::Pan => return Self::Hand,
            PointerAppearance::Eraser { .. } => return Self::Eraser,
            PointerAppearance::Pen {
                writing_dip: Some(width),
                rgb,
                ..
            } => (width.max(2.), 0, rgb),
            PointerAppearance::Pen {
                min_dip, max_dip, ..
            } => (
                (min_dip.midpoint(max_dip) * 1.25).max(6.),
                scale.round().max(1.) as u32,
                [255; 3],
            ),
        };
        // Bound bitmap work and GDI memory at extreme magnification.
        Self::Circle {
            diameter: (dip * scale).round().clamp(2., 255.) as u32,
            border,
            rgb,
        }
    }
}

struct Owned(HCURSOR);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyCursor(self.0);
        }
    }
}

fn bitmap(diameter: u32, border: u32, rgb: [u8; 3]) -> Option<Owned> {
    let center = diameter / 2 + 1;
    let side = (center * 2 + 1) as i32;
    let mut pixels = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let dx = x - center as i32;
            let dy = y - center as i32;
            let coverage = (diameter as f32 + 1.) * 0.5 - ((dx * dx + dy * dy) as f32).sqrt();
            let alpha = coverage.clamp(0., 1.);
            let fill = (coverage - border as f32).clamp(0., 1.);
            let [r, g, b] = rgb.map(|v| (v as f32 * fill).round() as u8);
            pixels.push([b, g, r, (255. * alpha).round() as u8]);
        }
    }
    unsafe {
        let color = CreateBitmap(side, side, 1, 32, Some(pixels.as_ptr().cast()));
        if color.is_invalid() {
            return None;
        }
        let mask = CreateBitmap(side, side, 1, 1, None);
        let result = if mask.is_invalid() {
            None
        } else {
            let icon = CreateIconIndirect(&ICONINFO {
                xHotspot: center,
                yHotspot: center,
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            });
            let _ = DeleteObject(mask.into());
            icon.ok().map(|i| Owned(HCURSOR(i.0)))
        };
        let _ = DeleteObject(color.into());
        result
    }
}

thread_local! {
    static CURRENT: Cell<Cursor> = const { Cell::new(Cursor::Arrow) };
    static CACHE: RefCell<VecDeque<(Cursor, Owned)>> = const { RefCell::new(VecDeque::new()) };
}

pub(super) fn update(h: HWND, cursor: Cursor) {
    CURRENT.set(cursor);
    let mut point = POINT::default();
    unsafe {
        if GetCursorPos(&mut point).is_ok() && WindowFromPoint(point) == h {
            apply();
        }
    }
}

pub(super) fn apply() {
    let shape = CURRENT.get();
    unsafe {
        if shape == Cursor::Hand
            || space()
            || LOCAL.with_borrow(|s| s.as_ref().is_some_and(|s| s.drag.get() == Some(true)))
        {
            SetCursor(LoadCursorW(None, IDC_HAND).ok());
        } else if let Cursor::Circle {
            diameter,
            border,
            rgb,
        } = shape
        {
            CACHE.with_borrow_mut(|cache| {
                let found = cache.iter().find(|(k, _)| *k == shape).map(|(_, c)| c.0);
                if let Some(handle) = found {
                    SetCursor(Some(handle));
                } else if let Some(cursor) = bitmap(diameter, border, rgb) {
                    SetCursor(Some(cursor.0));
                    cache.push_back((shape, cursor));
                    if cache.len() > 64 {
                        cache.pop_front();
                    }
                } else {
                    SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                }
            });
        } else if shape == Cursor::Eraser {
            // The renderer already draws the eraser footprint.
            SetCursor(None);
        } else {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midpoint_hover_and_solid_contact() {
        let shape = |writing_dip| {
            Cursor::from_appearance(
                PointerAppearance::Pen {
                    min_dip: 4.,
                    max_dip: 20.,
                    writing_dip,
                    rgb: [30, 80, 200],
                    opacity: 100,
                },
                2.,
            )
        };
        assert_eq!(
            shape(None),
            Cursor::Circle {
                diameter: 30,
                border: 2,
                rgb: [255; 3]
            }
        );
        assert_eq!(
            shape(Some(12.)),
            Cursor::Circle {
                diameter: 24,
                border: 0,
                rgb: [30, 80, 200]
            }
        );
    }

    #[test]
    fn native_cursor_has_centered_hotspot() {
        for diameter in [2, 11, 255] {
            let handle = bitmap(diameter, 1, [255; 3]).unwrap();
            let mut info = ICONINFO::default();
            unsafe {
                GetIconInfo(HICON(handle.0.0), &mut info).unwrap();
                let _ = DeleteObject(info.hbmMask.into());
                let _ = DeleteObject(info.hbmColor.into());
            }
            assert!(!info.fIcon.as_bool());
            assert_eq!(
                (info.xHotspot, info.yHotspot),
                (diameter / 2 + 1, diameter / 2 + 1)
            );
        }
    }
}
