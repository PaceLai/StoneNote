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
use stonenote_session::Session;

enum Job {
    Save(Snapshot),
    Log(Batch),
    Saved(SavePoint),
    Logged(Journal),
    Incoming(Box<Canvas>, bool),
    Displaced(Box<Canvas>),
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

pub fn read(path: &Path, log: i32) -> Result<i32, String> {
    let (canvas, torn) = if log < 0 {
        (Canvas::load(path).map_err(|e| e.to_string())?, false)
    } else {
        let copy = recovery::load(path).map_err(|e| e.to_string())?;
        if copy.canvas.layout().is_paged() != (log == 1) {
            return Err("恢复记录与文档类型不匹配。".into());
        }
        (copy.canvas, copy.incomplete_tail)
    };
    Ok(put(Job::Incoming(Box::new(canvas), torn)))
}

pub fn kind(key: i32) -> Result<i32, String> {
    let r = JOBS.lock().unwrap();
    match r.jobs.get(&key) {
        Some(Job::Incoming(c, torn)) => {
            Ok(i32::from(c.layout().is_paged()) | (i32::from(*torn) << 1))
        }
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
    let Job::Incoming(mut canvas, _) = take(key)? else {
        return Err("文档未就绪。".into());
    };
    s.install(&mut canvas)?;
    Ok(put(Job::Displaced(canvas)))
}

pub fn modified(s: &Session) -> i32 {
    let dirty = |paged| i32::from(s.document(paged).is_some_and(Canvas::is_modified));
    dirty(false) | (dirty(true) << 1)
}
