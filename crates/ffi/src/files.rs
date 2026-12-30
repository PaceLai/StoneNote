//! Only detached snapshots and staged canvases cross the worker boundary.
//! File dialogs and the binding between the two slots and their paths live
//! in the host. The host serializes file commands, but not ink or F7.
use super::{Session, guard, output};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr};
use stonenote_core::Canvas;
use stonenote_core::storage::{
    DOCUMENT_FORMAT, Snapshot,
    recovery::{self, Batch, Journal},
};
use stonenote_ink::{Geometry, Pressure};
use stonenote_session::StagedDocument;

// No session or renderer required. As for other output() calls, the host
// supplies three separate 2048-code-unit UTF-16 buffers.
#[unsafe(no_mangle)]
extern "C" fn sn_document_format(name: *mut u16, extension: *mut u16, mime: *mut u16) -> u32 {
    output(name, DOCUMENT_FORMAT.name);
    output(extension, DOCUMENT_FORMAT.extension);
    output(mime, DOCUMENT_FORMAT.mime_type);
    DOCUMENT_FORMAT.version
}

fn path(data: *const u16, len: usize) -> PathBuf {
    // The caller pins a UTF-16 path for the duration of the worker call.
    OsString::from_wide(unsafe { std::slice::from_raw_parts(data, len) }).into()
}

use stonenote_clipboard::Job as ClipJob;

#[unsafe(no_mangle)]
extern "C" fn sn_context(s: &mut Session, x: &mut f64, y: &mut f64) -> i32 {
    if let Some([a, b]) = s.context.take() {
        *x = a;
        *y = b;
        1
    } else {
        0
    }
}
#[unsafe(no_mangle)]
extern "C" fn sn_clip_begin(
    s: &mut Session,
    mode: i32,
    x: f64,
    y: f64,
    out: *mut u16,
) -> *mut ClipJob {
    guard(out, ptr::null_mut(), || {
        let extent = [s.area[2], s.area[3]].map(|n| n as f64 / s.dpi);
        let job = ClipJob::begin(&mut s.edit, mode, extent, x.is_finite().then_some([x, y]))?;
        Ok(Box::into_raw(Box::new(job)))
    })
}
#[unsafe(no_mangle)]
extern "C" fn sn_clip_prepare(
    job: &mut ClipJob,
    data: *const u16,
    len: usize,
    out: *mut u16,
) -> i32 {
    guard(out, -1, || job.prepare(&path(data, len)))
}
#[unsafe(no_mangle)]
extern "C" fn sn_clip_commit(s: &mut Session, job: &mut ClipJob, out: *mut u16) -> i32 {
    guard(out, -1, || job.commit(&mut s.edit))
}
#[unsafe(no_mangle)]
extern "C" fn sn_clip_release(job: *mut ClipJob) {
    // The host releases each non-null handle once, after all worker calls.
    if !job.is_null() {
        drop(unsafe { Box::from_raw(job) })
    }
}

// Only the detached original and oriented dimensions cross from the worker.
use stonenote_core::media::Import;
use stonenote_session::media::Insertion;

#[unsafe(no_mangle)]
extern "C" fn sn_media_read(
    data: *const u16,
    len: usize,
    pages: &mut u32,
    out: *mut u16,
) -> *mut Import {
    guard(out, ptr::null_mut(), || {
        let file = stonenote_media::read_import(&path(data, len))?;
        *pages = file.pdf_pages();
        Ok(Box::into_raw(Box::new(file)))
    })
}

#[unsafe(no_mangle)]
extern "C" fn sn_media_insert(
    s: &mut Session,
    file: &Import,
    layout: u64,
    page: u32,
    mode: i32,
    data: *const u16,
    len: usize,
    out: *mut u16,
) -> i32 {
    guard(out, -1, || {
        // The host pins this UTF-16 page range for the call.
        let pages = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(data, len) });
        let request = Insertion {
            layout,
            page: page as usize,
            pages: &pages,
            after: match mode {
                0 => None,
                1 => Some(false),
                2 => Some(true),
                _ => return Err("插入方式无效。".into()),
            },
        };
        let extent = [s.area[2], s.area[3]].map(|n| n as f64 / s.dpi);
        s.edit.import_media(file, request, super::now(), extent)?;
        Ok(0)
    })
}

#[unsafe(no_mangle)]
extern "C" fn sn_media_release(file: *mut Import) {
    if !file.is_null() {
        // Exactly one release by the owner of a successful sn_media_read.
        drop(unsafe { Box::from_raw(file) });
    }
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
    *info = s
        .edit
        .document(paged != 0)
        .map_or_else(DocumentInfo::default, |c| DocumentInfo {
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
        let snapshot = s.edit.snapshot(paged != 0).map_err(|e| e.to_string())?;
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
    {
        s.edit.mark_saved(paged != 0, snapshot.point());
    }
}

#[unsafe(no_mangle)]
extern "C" fn sn_read(
    data: *const u16,
    len: usize,
    paged: &mut i32,
    out: *mut u16,
) -> *mut StagedDocument {
    guard(out, ptr::null_mut(), || {
        let c = Canvas::load(&path(data, len)).map_err(|e| e.to_string())?;
        *paged = i32::from(c.layout().is_paged());
        Ok(Box::into_raw(Box::new(StagedDocument::new(c))))
    })
}

#[unsafe(no_mangle)]
extern "C" fn sn_install(s: &mut Session, incoming: &mut StagedDocument, out: *mut u16) -> i32 {
    guard(out, -1, || {
        incoming.install(&mut s.edit)?;
        s.stats.pressure = Default::default();
        Ok(0)
    })
}

// After installation this handle holds the displaced canvas or a blank one.
#[unsafe(no_mangle)]
extern "C" fn sn_release_file(c: *mut StagedDocument) {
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
        if let Some(batch) = s.edit.capture_recovery(paged != 0) {
            *job = Box::into_raw(Box::new(RecoveryJob {
                batch: Some(batch),
                result: None,
            }));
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

// The host holds the instance lease throughout this worker call.
#[unsafe(no_mangle)]
extern "C" fn sn_log_cleanup(data: *const u16, len: usize, retire: i32, out: *mut u16) -> i32 {
    guard(out, -1, || {
        let log = path(data, len);
        if retire != 0 {
            recovery::retire(&log)
        } else {
            recovery::cleanup_orphans(&log)
        }
        .map_err(|e| e.to_string())?;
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
        s.edit.finish_recovery(paged != 0, cursor);
    }
}

#[unsafe(no_mangle)]
extern "C" fn sn_recover(
    data: *const u16,
    len: usize,
    paged: i32,
    torn: &mut i32,
    out: *mut u16,
) -> *mut StagedDocument {
    guard(out, ptr::null_mut(), || {
        let recovered = recovery::load(&path(data, len)).map_err(|e| e.to_string())?;
        let c = recovered.canvas;
        if c.layout().is_paged() != (paged != 0) {
            return Err("恢复文件与文档类型不匹配。".into());
        }
        *torn = i32::from(recovered.incomplete_tail);
        Ok(Box::into_raw(Box::new(StagedDocument::new(c))))
    })
}
