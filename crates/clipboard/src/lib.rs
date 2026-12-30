//! A job crosses the editor / IO boundary twice. Only begin and commit touch
//! the session. Platform hosts own system clipboard access and UUID generation.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use stonenote_core::{
    Canvas, Fragment, Point,
    media::{Kind, Placement},
};
use stonenote_media::{export_png, measure, read_image};
use stonenote_session::{
    Session,
    media::{CutGuard, Destination},
};

type Entry = (PathBuf, Arc<Fragment>);
static LAST: Mutex<Option<Entry>> = Mutex::new(None);
pub const FALLBACK: i32 = 1;
pub const PDF: i32 = 2;
pub const NEED_IMAGE: i32 = 4;
const EXPIRED: &str = "文档、选区或操作状态已变化，请重试。";
const INVALID: &str = "剪贴板数据无效。";

enum Action {
    Copy(Box<Fragment>, Option<CutGuard>),
    Paste(Destination, bool),
    Ready(Option<CutGuard>),
    Insert(Destination, String, Arc<Fragment>),
    Done,
}
pub struct Job(Action);
impl Job {
    pub fn begin(
        s: &mut Session,
        mode: i32,
        extent: Point,
        at: Option<Point>,
    ) -> Result<Self, String> {
        Ok(Self(match mode {
            0 | 1 => {
                let (clip, guard) = s.copy_selection().ok_or("请先选中内容并结束拖动。")?;
                Action::Copy(Box::new(clip), (mode == 1).then_some(guard))
            }
            2 | 3 => Action::Paste(
                s.paste_target(extent, at)
                    .ok_or("请先结束当前操作并选择纸张内的位置。")?,
                mode == 3,
            ),
            _ => return Err(INVALID.into()),
        }))
    }
    /// Base is a private directory joined to a 32-hex UUID, never a path
    /// supplied by an external clipboard. External images use a .input file.
    pub fn prepare(&mut self, base: &Path) -> Result<i32, String> {
        let root = base.parent().ok_or(INVALID)?;
        let key = base
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| token(s))
            .ok_or(INVALID)?;
        let data = root.join(format!("{key}.clip"));
        let png = root.join("png").join(format!("{key}.png"));
        let input = base.extension().is_some_and(|e| e == "input");
        match &mut self.0 {
            Action::Copy(f, guard) => {
                if input || data.exists() {
                    return Err(INVALID.into());
                }
                fs::create_dir_all(root.join("png")).map_err(|e| e.to_string())?;
                cleanup(root);
                cleanup(&root.join("png"));
                export_png(f, &png)?;
                f.snapshot()
                    .and_then(|s| s.save(&data))
                    .map_err(|e| e.to_string())?;
                let cut = guard.take();
                let Action::Copy(f, _) = std::mem::replace(&mut self.0, Action::Ready(cut)) else {
                    unreachable!()
                };
                *LAST.lock().unwrap() = Some((data, Arc::from(f)));
                Ok(0)
            }
            Action::Paste(dest, flat) => {
                let mut flags = 0;
                let clip = if input { None } else { lookup(&data) };
                if !input && clip.is_none() && !*flat {
                    flags |= FALLBACK;
                }
                let f = if let Some(f) = clip.as_ref().filter(|_| !*flat) {
                    if f.canvas()
                        .media(0)
                        .unwrap()
                        .objects()
                        .iter()
                        .any(|o| matches!(o.source().resource().kind(), Kind::Pdf { .. }))
                    {
                        flags |= PDF;
                    }
                    f.clone()
                } else {
                    if !input && !png.is_file() {
                        return Ok(NEED_IMAGE);
                    }
                    let file = read_image(if input { base } else { &png })?;
                    let [w, h] = file.extents[0];
                    let [x, y] = clip
                        .as_ref()
                        .and_then(|f| f.bounds(f.canvas().pressure()))
                        .map_or([1., 1.], |[a, b]| [(b[0] - a[0]) / w, (b[1] - a[1]) / h]);
                    let p = Placement {
                        x_axis: [x, 0.],
                        y_axis: [0., y],
                        ..Default::default()
                    };
                    Arc::new(
                        Fragment::image(file.original.source(0).ok_or(INVALID)?, p)
                            .ok_or(INVALID)?,
                    )
                };
                let identity = if input {
                    format!(
                        "{:?}",
                        f.canvas().media(0).unwrap().objects()[0]
                            .source()
                            .resource()
                            .id()
                    )
                } else {
                    format!("{key}-{flat}")
                };
                self.0 = Action::Insert(*dest, identity, f);
                Ok(flags)
            }
            _ => Err(INVALID.into()),
        }
    }
    pub fn commit(&mut self, s: &mut Session) -> Result<i32, String> {
        match std::mem::replace(&mut self.0, Action::Done) {
            Action::Ready(None) => Ok(0),
            Action::Ready(Some(g)) if s.finish_cut(&g) => Ok(1),
            Action::Ready(Some(_)) => Err("已复制，原选区发生变化，未剪切。".into()),
            Action::Insert(d, key, f) if s.paste(d, &key, &f) => Ok(1),
            _ => Err(EXPIRED.into()),
        }
    }
}

fn token(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn lookup(path: &Path) -> Option<Arc<Fragment>> {
    if let Some((_, f)) = LAST.lock().unwrap().as_ref().filter(|(p, _)| p == path) {
        return Some(f.clone());
    }
    let f = Fragment::loaded(Canvas::load(path).ok()?)?;
    measure(&f).ok()?;
    let f = Arc::new(f);
    *LAST.lock().unwrap() = Some((path.to_owned(), f.clone()));
    Some(f)
}
fn cleanup(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.file_stem().and_then(|s| s.to_str()).is_some_and(token)
            && matches!(
                p.extension().and_then(|s| s.to_str()),
                Some("png" | "clip" | "input")
            )
            && e.file_type().is_ok_and(|t| t.is_file())
            && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
                t.elapsed()
                    .is_ok_and(|age| age > Duration::from_secs(86400))
            })
        {
            let _ = fs::remove_file(p);
        }
    }
}
