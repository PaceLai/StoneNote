//! Input HWND only. No clipping is applied to the DX12 surface.
use super::Area;
use windows::{
    Win32::{Foundation::HWND, Graphics::Gdi::*},
    core::{Error, Result},
};

struct OwnedRegion(HRGN);
impl OwnedRegion {
    fn rect([l, t, r, b]: Area) -> Result<Self> {
        let handle = unsafe { CreateRectRgn(l, t, r, b) };
        if handle.is_invalid() {
            return Err(Error::from_thread());
        }
        Ok(Self(handle))
    }
}
impl Drop for OwnedRegion {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

pub(super) fn apply(hwnd: HWND, [_, _, w, h]: Area, exclusion: [Option<Area>; 2]) -> Result<()> {
    let region = if exclusion != [None; 2] {
        let full = OwnedRegion::rect([0, 0, w, h])?;
        for rect in exclusion.into_iter().flatten() {
            let cut = OwnedRegion::rect(rect)?;
            if unsafe { CombineRgn(Some(full.0), Some(full.0), Some(cut.0), RGN_DIFF) } == RGN_ERROR
            {
                return Err(Error::from_thread());
            }
        }
        Some(full)
    } else {
        None
    };
    if unsafe { SetWindowRgn(hwnd, region.as_ref().map(|r| r.0), true) } == 0 {
        return Err(Error::from_thread());
    }
    // Windows takes ownership only after a successful SetWindowRgn.
    std::mem::forget(region);
    Ok(())
}
