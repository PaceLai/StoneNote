//! Platform-neutral document snapshots. A worker owns the snapshot while
//! the caller continues editing. Only acknowledge it after successful I/O.
mod codec;
mod container;
pub(crate) use codec::LIMIT;
pub(crate) use container::{can_append, prepare_import};
pub mod recovery;
use crate::{Appearance, Canvas, PageSize, RawSample, Stroke, StrokeId, StrokeStyle, View};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use stonenote_ink::Span;

/// Native document identity. Pickers add the dot and localize their labels.
/// Only the magic bytes and little-endian version are part of the file header.
pub struct DocumentFormat {
    pub name: &'static str,
    pub extension: &'static str,
    pub mime_type: &'static str,
    pub magic: &'static [u8; 8],
    /// The sole accepted version, including ink-only documents.
    pub version: u32,
}

pub const DOCUMENT_FORMAT: DocumentFormat = DocumentFormat {
    name: "StoneNote",
    extension: "stonenote",
    mime_type: "application/vnd.stonenote",
    magic: b"SNINK\x1a\r\n",
    version: 4,
};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct SavePoint {
    state: u64,
    appearance: Appearance,
}

struct Piece {
    id: StrokeId,
    transform: crate::Transform,
    style: StrokeStyle,
    hz: u64,
    raw: Arc<Vec<RawSample>>,
    span: Span,
}
impl Piece {
    fn capture(stroke: &mut Stroke, live: bool) -> Self {
        // Only the current stroke must remain a writable Vec after capture.
        let (raw, span) = if live {
            let raw = stroke.samples();
            (Arc::new(raw.to_vec()), Span::whole(raw))
        } else {
            stroke.share()
        };
        Self {
            id: stroke.id(),
            transform: stroke.transform(),
            raw,
            span,
            style: stroke.style(),
            hz: stroke.ticks_per_second(),
        }
    }
}

pub struct Snapshot {
    point: SavePoint,
    view: View,
    sizes: Vec<PageSize>,
    default_paper: Option<crate::paper::PaperStyle>,
    papers: Vec<crate::paper::PaperStyle>,
    pages: Vec<Vec<Piece>>,
    media: Vec<crate::media::Media>,
    groups: container::GroupTable,
}

impl Canvas {
    /// Identifies the current undo position, including uncommitted eraser edits.
    /// Local to this document, independent of view and appearance.
    pub fn content_state(&self) -> u64 {
        self.document.state()
    }

    fn save_point(&self) -> SavePoint {
        SavePoint {
            state: self.content_state(),
            appearance: self.appearance,
        }
    }

    /// Navigation alone does not prompt on close. Explicit saves include the view.
    pub fn is_modified(&self) -> bool {
        self.unfiled_recovery || self.save_point() != self.saved
    }

    pub fn mark_saved(&mut self, point: SavePoint) {
        self.saved = point;
        self.unfiled_recovery = false;
    }

    pub fn snapshot(&mut self) -> io::Result<Snapshot> {
        if self.has_contact() {
            return Err(io::Error::other("请先抬笔或结束拖动，再保存文档。"));
        }
        Ok(self.capture(None))
    }

    fn capture(&mut self, live: Option<usize>) -> Snapshot {
        let pages = self
            .document
            .contents_mut()
            .iter_mut()
            .enumerate()
            .map(|(page, content)| {
                let n = content.ink.strokes.len();
                content
                    .ink
                    .strokes
                    .iter_mut()
                    .enumerate()
                    .map(|(i, stroke)| Piece::capture(stroke, live == Some(page) && i + 1 == n))
                    .collect()
            })
            .collect();
        Snapshot {
            point: self.save_point(),
            view: self.view,
            sizes: self.layout().sizes().collect(),
            default_paper: self.new_page_style(),
            papers: self.document.contents.iter().map(|c| c.paper).collect(),
            pages,
            groups: container::GroupTable::capture(&self.document.contents),
            media: self
                .document
                .contents
                .iter()
                .map(|c| c.media.clone())
                .collect(),
        }
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        container::read(&mut &bytes[..], bytes.len() as u64)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        container::read(&mut file, len)
    }
}

impl Snapshot {
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        container::write(self, &mut out)?;
        Ok(out)
    }
    pub fn point(&self) -> SavePoint {
        self.point
    }

    pub fn save(&self, path: &Path) -> io::Result<SavePoint> {
        replace(path, |file| container::write(self, file))?;
        Ok(self.point)
    }
}

// Same directory keeps rename on one filesystem. No delete-then-rename fallback.
fn replace(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let (temp, mut file) = loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(".stonenote-{}-{id}.tmp", std::process::id()));
        match File::create_new(&temp) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => break (temp, result?),
        }
    };
    let result = write(&mut file).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_write_keeps_the_previous_file() {
        let dir = std::env::temp_dir().join(format!("stonenote-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("测试 手写.stonenote");
        let mut c = Canvas::default();
        c.snapshot().unwrap().save(&path).unwrap();
        let old = fs::read(&path).unwrap();
        assert!(
            replace(&path, |file| {
                file.write_all(b"partial")?;
                Err(io::Error::other("simulated disk error"))
            })
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), old);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        c.contact(1, 1, [0.; 2], None, false);
        c.end(1);
        c.snapshot().unwrap().save(&path).unwrap();
        assert_eq!(Canvas::load(&path).unwrap().stroke_count(), 1);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
