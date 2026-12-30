//! Detached work items cross loopers by opaque tokens. A renderer never waits
//! for disk I/O and no pointers into a Session leave its owning thread.
use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex},
};
use stonenote_core::{
    Canvas,
    storage::{
        SavePoint, Snapshot,
        recovery::{self, Batch, Journal},
    },
};
use stonenote_session::{Session, StagedDocument};

enum Job {
    Clip(Box<stonenote_clipboard::Job>),
    Save(Snapshot),
    Log(Batch),
    Saved(SavePoint),
    Logged(Journal),
    Incoming(Box<StagedDocument>, bool),
    Displaced(Box<StagedDocument>),
    Media(std::sync::Arc<stonenote_core::media::Import>),
}

#[derive(Default)]
struct Registry {
    next: i32,
    jobs: HashMap<i32, Job>,
}
static JOBS: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);

fn put(job: Job) -> i32 {
    let mut r = JOBS.lock().unwrap();
    loop {
        r.next = (r.next % i32::MAX) + 1;
        let key = r.next;
        if let std::collections::hash_map::Entry::Vacant(e) = r.jobs.entry(key) {
            e.insert(job);
            return key;
        }
    }
}

fn take(key: i32) -> Result<Job, String> {
    JOBS.lock()
        .unwrap()
        .jobs
        .remove(&key)
        .ok_or_else(|| "文件任务已结束。".into())
}

pub fn clip_begin(
    s: &mut Session,
    mode: i32,
    extent: [f64; 2],
    at: Option<[f64; 2]>,
) -> Result<i32, String> {
    Ok(put(Job::Clip(Box::new(stonenote_clipboard::Job::begin(
        s, mode, extent, at,
    )?))))
}
pub fn clip_prepare(key: i32, path: &Path) -> Result<i32, String> {
    let Job::Clip(mut job) = take(key)? else {
        return Err("剪贴板任务无效。".into());
    };
    let result = job.prepare(path)?;
    JOBS.lock().unwrap().jobs.insert(key, Job::Clip(job));
    Ok(result)
}
pub fn clip_commit(s: &mut Session, key: i32) -> Result<i32, String> {
    let Job::Clip(mut job) = take(key)? else {
        return Err("剪贴板任务无效。".into());
    };
    job.commit(s)
}

pub fn release(key: i32) {
    if let Ok(Job::Displaced(old)) = take(key) {
        drop(old);
    }
}

pub fn capture(s: &mut Session, paged: bool, log: bool) -> Result<i32, String> {
    if log {
        Ok(s.capture_recovery(paged)
            .map_or(0, |batch| put(Job::Log(batch))))
    } else {
        let snap = s.snapshot(paged).map_err(|e| e.to_string())?;
        Ok(put(Job::Save(snap)))
    }
}

// I/O thread. A failed log write leaves the session with a fresh cursor.
// A failed provider copy drops the saved point without acknowledging it.
pub fn write(key: i32, path: &Path) -> Result<i32, String> {
    let ack = match take(key)? {
        Job::Save(snap) => Job::Saved(snap.save(path).map_err(|e| e.to_string())?),
        Job::Log(batch) => Job::Logged(batch.write(path).map_err(|e| e.to_string())?),
        _ => return Err("文件写入任务无效。".into()),
    };
    Ok(put(ack))
}

pub fn finish(s: &mut Session, paged: bool, key: i32) -> Result<i32, String> {
    if key == 0 {
        s.finish_recovery(paged, None);
    } else {
        match take(key)? {
            Job::Saved(point) => s.mark_saved(paged, point),
            Job::Logged(cursor) => s.finish_recovery(paged, Some(cursor)),
            _ => return Err("文件任务与编辑会话不匹配。".into()),
        }
    }
    Ok(0)
}

pub fn media(key: i32) -> Result<std::sync::Arc<stonenote_core::media::Import>, String> {
    match JOBS.lock().unwrap().jobs.get(&key) {
        Some(Job::Media(file)) => Ok(file.clone()),
        _ => Err("媒体任务已结束。".into()),
    }
}

pub fn read(path: &Path, log: i32) -> Result<i32, String> {
    if log == -2 {
        return Ok(put(Job::Media(stonenote_media::read_import(path)?.into())));
    }
    let (canvas, torn) = if log < 0 {
        (Canvas::load(path).map_err(|e| e.to_string())?, false)
    } else {
        let copy = recovery::load(path).map_err(|e| e.to_string())?;
        if copy.canvas.layout().is_paged() != (log == 1) {
            return Err("恢复记录与文档类型不匹配。".into());
        }
        (copy.canvas, copy.incomplete_tail)
    };
    Ok(put(Job::Incoming(
        Box::new(StagedDocument::new(canvas)),
        torn,
    )))
}

pub fn kind(key: i32) -> Result<i32, String> {
    let r = JOBS.lock().unwrap();
    match r.jobs.get(&key) {
        Some(Job::Media(file)) => Ok(file.pdf_pages() as i32),
        Some(Job::Incoming(c, torn)) => Ok(i32::from(c.is_paged()) | (i32::from(*torn) << 1)),
        _ => Err("文档尚未读取。".into()),
    }
}

// Return 0 if replacement needs consent. A successful swap returns a token
// so a potentially large displaced document can be freed by the I/O worker.
pub fn install(s: &mut Session, key: i32, replace: bool) -> Result<i32, String> {
    let paged = kind(key)? & 1 != 0;
    if !replace && s.document(paged).is_some_and(Canvas::is_modified) {
        return Ok(0);
    }
    let Job::Incoming(mut document, torn) = take(key)? else {
        return Err("文档未就绪。".into());
    };
    if let Err(error) = document.install(s) {
        // Incoming.close() runs on the worker even if contact blocked installation.
        JOBS.lock()
            .unwrap()
            .jobs
            .insert(key, Job::Incoming(document, torn));
        return Err(error.into());
    }
    Ok(put(Job::Displaced(document)))
}

pub fn modified(s: &Session) -> i32 {
    let dirty = |paged| i32::from(s.document(paged).is_some_and(Canvas::is_modified));
    dirty(false) | (dirty(true) << 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use stonenote_session::{Command, Phase, Pointer, PointerSample, PointerTool};

    fn note() -> Session {
        Session::new(1_000_000_000.try_into().unwrap())
    }

    fn dot(s: &mut Session, x: f64) {
        for phase in [Phase::Down, Phase::Up] {
            s.pointer(PointerSample {
                pointer: Pointer {
                    device: 1,
                    id: 2,
                    tool: PointerTool::Pen,
                },
                phase,
                time: 123,
                pos: [x, 80.],
                pressure: Some(1.1),
                tilt: None,
                in_contact: phase == Phase::Down,
                cancelled: false,
                buttons: Default::default(),
                pan: false,
            });
        }
    }

    #[test]
    fn clipboard_handle_is_single_use_and_cut_revalidates_after_publish() {
        let mut s = note();
        dot(&mut s, 42.);
        s.set_selecting(true);
        dot(&mut s, 42.);
        let dir = std::env::temp_dir().join(format!("sn-jni-clip-{}", std::process::id()));
        let base = dir.join("0123456789abcdef0123456789abcdef");
        let key = clip_begin(&mut s, 1, [200.; 2], None).unwrap();
        clip_prepare(key, &base).unwrap();
        s.selection_command(44);
        assert!(clip_commit(&mut s, key).is_err());
        assert_eq!(s.canvas().stroke_count(), 1);
        let key = clip_begin(&mut s, 2, [200.; 2], None).unwrap();
        clip_prepare(key, &base).unwrap();
        clip_commit(&mut s, key).unwrap();
        assert!(clip_commit(&mut s, key).is_err());
        assert_eq!(s.canvas().stroke_count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replaced_background_and_rejected_incoming_stay_alive_until_worker_release() {
        use stonenote_core::media::{Kind, Resource};
        let mut s = note();
        let mut canvas = Canvas::default();
        let original = Resource::new(Kind::Image, vec![9]).unwrap();
        let weak = std::sync::Arc::downgrade(&original);
        canvas
            .insert_object(0, original.source(0).unwrap(), Default::default())
            .unwrap();
        drop(original);
        s.install(&mut canvas).unwrap();
        assert!(s.command(Command::SwitchCanvas, 1, [400., 400.]));
        let key = put(Job::Incoming(Box::new(StagedDocument::new(canvas)), false));
        let displaced = install(&mut s, key, true).unwrap();
        assert!(weak.upgrade().is_some());
        release(displaced);
        assert!(weak.upgrade().is_none());

        let mut busy = Canvas::default();
        busy.contact(1, 1, [10., 10.], None, false);
        let key = put(Job::Incoming(Box::new(StagedDocument::new(busy)), false));
        assert!(install(&mut s, key, true).is_err());
        assert_eq!(kind(key), Ok(0));
        release(key);
        assert!(kind(key).is_err());
    }

    #[test]
    fn detached_media_handle_keeps_metadata_only_until_released() {
        let file = stonenote_core::media::Import {
            original: stonenote_core::media::Resource::new(
                stonenote_core::media::Kind::Pdf { pages: 2 },
                vec![1, 2, 3],
            )
            .unwrap(),
            extents: [[80., 160.], [160., 80.]].into(),
        };
        let key = put(Job::Media(file.into()));
        assert_eq!(kind(key), Ok(2));
        let staged = media(key).unwrap();
        release(key);
        assert!(media(key).is_err());
        assert_eq!(staged.original.bytes(), [1, 2, 3]);
    }

    #[test]
    fn saving_while_editing_and_switching_only_acknowledges_the_snapshot() {
        let path = std::env::temp_dir().join(format!("sn-save-{}.stonenote", std::process::id()));
        let mut s = note();
        dot(&mut s, 10.);
        let job = capture(&mut s, false, false).unwrap();
        dot(&mut s, 20.);
        s.command(Command::SwitchCanvas, 1, [400., 400.]);
        dot(&mut s, 100.);
        let ack = write(job, &path).unwrap();
        finish(&mut s, false, ack).unwrap();
        assert_eq!(modified(&s), 3);
        let staged = read(&path, -1).unwrap();
        assert_eq!(kind(staged), Ok(0));
        assert_eq!(install(&mut s, staged, false), Ok(0));
        assert_eq!(s.document(false).unwrap().stroke_count(), 2);
        release(install(&mut s, staged, true).unwrap());
        assert_eq!(s.canvas().stroke_count(), 1);
        assert_eq!(modified(&s), 2);
        assert!(!s.canvas().can_undo());
        dot(&mut s, 30.);
        let key = capture(&mut s, false, false).unwrap();
        release(write(key, &path).unwrap()); // provider write failed
        assert_eq!(modified(&s), 3);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn truncated_increment_recovers_only_the_last_complete_batch() {
        let path = std::env::temp_dir().join(format!("sn-recover-{}.snr", std::process::id()));
        let mut s = note();
        for i in 1..=3 {
            dot(&mut s, f64::from(i));
            let job = capture(&mut s, false, true).unwrap();
            finish(&mut s, false, write(job, &path).unwrap()).unwrap();
        }
        assert_eq!(capture(&mut s, false, true), Ok(0));
        assert!(read(&path, 1).is_err());
        let len = fs::metadata(&path).unwrap().len();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(len - 1)
            .unwrap();
        let key = read(&path, 0).unwrap();
        assert_eq!(kind(key), Ok(2));
        let mut dest = note();
        release(install(&mut dest, key, false).unwrap());
        assert_eq!(dest.canvas().stroke_count(), 2);
        assert_eq!(modified(&dest), 1);
        assert!(!dest.canvas().can_undo());
        fs::remove_file(path).unwrap();
    }
}
