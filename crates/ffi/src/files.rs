//! Only detached snapshots and staged canvases cross the worker boundary.
//! File dialogs and the binding between the two slots and their paths live
//! in the host. The host serializes file commands, but not ink or F7.
use super::{Canvas, Session, guard, hz};
use std::{ffi::OsString, num::NonZeroU64, os::windows::ffi::OsStringExt, path::PathBuf, ptr};
use stonenote_core::storage::{
    Snapshot,
    recovery::{self, Batch, Journal},
};
use stonenote_ink::{Geometry, Pressure};

pub(super) fn configure_clock(c: &mut Canvas) {
    c.set_input_clock(NonZeroU64::new(hz()).expect("QPC frequency"));
}

fn slot(s: &mut Session, paged: i32) -> Option<&mut Canvas> {
    if s.canvas.layout().is_paged() == (paged != 0) {
        Some(&mut s.canvas)
    } else {
        s.other.as_mut()
    }
}

fn path(data: *const u16, len: usize) -> PathBuf {
    // The caller pins a UTF-16 path for the duration of the worker call.
    OsString::from_wide(unsafe { std::slice::from_raw_parts(data, len) }).into()
}

#[repr(C)]
#[derive(Default)]
struct DocumentInfo {
    state: u64,
    gamma: f64,
    pressure: i32,
    geometry: i32,
    modified: i32,
}

#[unsafe(no_mangle)]
extern "C" fn sn_document_info(s: &mut Session, paged: i32, info: &mut DocumentInfo) {
    *info = slot(s, paged).map_or_else(DocumentInfo::default, |c| DocumentInfo {
        state: c.content_state(),
        gamma: c.gamma(),
        pressure: i32::from(matches!(c.pressure(), Pressure::Gamma(_))),
        geometry: i32::from(c.geometry() == Geometry::Tangent),
        modified: i32::from(c.is_modified()),
    });
}

#[unsafe(no_mangle)]
extern "C" fn sn_snapshot(s: &mut Session, paged: i32, out: *mut u16) -> *mut Snapshot {
    guard(out, ptr::null_mut(), || {
        let c = slot(s, paged).ok_or("文档已关闭。")?;
        let snapshot = c.snapshot().map_err(|e| e.to_string())?;
        Ok(Box::into_raw(Box::new(snapshot)))
    })
}

#[unsafe(no_mangle)]
extern "C" fn sn_write(snapshot: &Snapshot, data: *const u16, len: usize, out: *mut u16) -> i32 {
    guard(out, -1, || {
        snapshot.save(&path(data, len)).map_err(|e| e.to_string())?;
        Ok(0)
    })
}

// Consumes the snapshot exactly once, including on failure.
#[unsafe(no_mangle)]
extern "C" fn sn_finish_save(s: *mut Session, paged: i32, snapshot: *mut Snapshot, success: i32) {
    let snapshot = unsafe { Box::from_raw(snapshot) };
    if success != 0
        && let Some(s) = unsafe { s.as_mut() }
        && let Some(c) = slot(s, paged)
    {
        c.mark_saved(snapshot.point());
    }
}

#[unsafe(no_mangle)]
extern "C" fn sn_read(data: *const u16, len: usize, paged: &mut i32, out: *mut u16) -> *mut Canvas {
    guard(out, ptr::null_mut(), || {
        let mut c = Canvas::load(&path(data, len)).map_err(|e| e.to_string())?;
        configure_clock(&mut c);
        *paged = i32::from(c.layout().is_paged());
        Ok(Box::into_raw(Box::new(c)))
    })
}

fn install(
    current: &mut Canvas,
    other: &mut Option<Canvas>,
    incoming: &mut Canvas,
) -> Result<(), String> {
    if current.has_contact() {
        return Err("请先抬笔或结束拖动，再打开文档。".into());
    }
    incoming.set_pen_style(current.pen_style());
    incoming.set_tool(current.tool());
    let switch = incoming.layout().is_paged() != current.layout().is_paged();
    std::mem::swap(current, incoming);
    if switch {
        *other = Some(std::mem::take(incoming));
    }
    Ok(())
}

#[unsafe(no_mangle)]
extern "C" fn sn_install(s: &mut Session, incoming: &mut Canvas, out: *mut u16) -> i32 {
    guard(out, -1, || {
        install(&mut s.canvas, &mut s.other, incoming)?;
        s.journals[usize::from(s.canvas.layout().is_paged())] = Journal::default();
        s.cursor = None;
        s.anchor = None;
        s.stats.pressure = Default::default();
        s.dirty = true;
        Ok(0)
    })
}

// After installation this handle holds the displaced canvas or a blank one.
#[unsafe(no_mangle)]
extern "C" fn sn_release_file(c: *mut Canvas) {
    if !c.is_null() {
        drop(unsafe { Box::from_raw(c) });
    }
}

// The host serializes these jobs with open/save and close. No Session
// pointer travels with the detached work item.
#[derive(Default)]
struct RecoveryJob {
    batch: Option<Batch>,
    result: Option<Journal>,
}

#[unsafe(no_mangle)]
extern "C" fn sn_log_capture(
    s: &mut Session,
    paged: i32,
    job: &mut *mut RecoveryJob,
    out: *mut u16,
) -> i32 {
    guard(out, -1, || {
        *job = ptr::null_mut();
        let index = usize::from(paged != 0);
        let mut journal = std::mem::take(&mut s.journals[index]);
        let Some(canvas) = slot(s, paged) else {
            return Ok(0);
        };
        if let Some(batch) = journal.capture(canvas) {
            *job = Box::into_raw(Box::new(RecoveryJob {
                batch: Some(batch),
                result: None,
            }));
        } else {
            s.journals[index] = journal;
        }
        Ok(0)
    })
}

#[unsafe(no_mangle)]
extern "C" fn sn_log_write(
    job: &mut RecoveryJob,
    data: *const u16,
    len: usize,
    out: *mut u16,
) -> i32 {
    guard(out, -1, || {
        let batch = job.batch.take().ok_or("重复提交恢复记录。")?;
        job.result = Some(batch.write(&path(data, len)).map_err(|e| e.to_string())?);
        Ok(0)
    })
}

// A null job resets the cursor after its recovery file was retired.
#[unsafe(no_mangle)]
extern "C" fn sn_log_finish(s: *mut Session, paged: i32, job: *mut RecoveryJob) {
    let cursor = if job.is_null() {
        None
    } else {
        unsafe { Box::from_raw(job) }.result
    };
    if let Some(s) = unsafe { s.as_mut() } {
        s.journals[usize::from(paged != 0)] = cursor.unwrap_or_default();
    }
}

#[unsafe(no_mangle)]
extern "C" fn sn_recover(
    data: *const u16,
    len: usize,
    paged: i32,
    torn: &mut i32,
    out: *mut u16,
) -> *mut Canvas {
    guard(out, ptr::null_mut(), || {
        let recovered = recovery::load(&path(data, len)).map_err(|e| e.to_string())?;
        let mut c = recovered.canvas;
        if c.layout().is_paged() != (paged != 0) {
            return Err("恢复文件与文档类型不匹配。".into());
        }
        *torn = i32::from(recovered.incomplete_tail);
        configure_clock(&mut c);
        Ok(Box::into_raw(Box::new(c)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::switch_canvas;
    use stonenote_core::{PageSize, Tool};

    #[test]
    fn opening_replaces_only_matching_type_and_keeps_shared_tools() {
        let mut c = Canvas::default();
        let mut other = Some(Canvas::paged(&[PageSize::A4; 3]).unwrap());
        c.contact(1, 1, [5.; 2], None, false);
        let mut next = Canvas::paged(&[PageSize::A4; 2]).unwrap();
        next.set_algorithms(Pressure::Gamma(2.), Geometry::Projected);
        assert!(install(&mut c, &mut other, &mut next).is_err());
        assert_eq!(other.as_ref().unwrap().layout().page_count(), 3);
        c.end(1);
        c.set_tool(Tool::AreaEraser { diameter_dip: 10 });
        install(&mut c, &mut other, &mut next).unwrap();
        assert_eq!(c.layout().page_count(), 2);
        assert_eq!(c.tool(), Tool::AreaEraser { diameter_dip: 10 });
        assert!(switch_canvas(&mut c, &mut other, 2, [640., 480.]));
        assert_eq!(c.stroke_count(), 1);
        assert!(c.is_modified() && c.can_undo());
        assert_eq!(c.pressure(), Pressure::Linear);
        assert!(switch_canvas(&mut c, &mut other, 3, [640., 480.]));
        assert_eq!(
            (c.pressure(), c.geometry()),
            (Pressure::Gamma(2.), Geometry::Projected)
        );
        install(
            &mut c,
            &mut other,
            &mut Canvas::paged(&[PageSize::A4]).unwrap(),
        )
        .unwrap();
        assert_eq!(c.layout().page_count(), 1);
        assert!(other.unwrap().can_undo());
    }
}
