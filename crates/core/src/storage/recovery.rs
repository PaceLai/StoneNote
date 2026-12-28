//! Independent crash journal. The first frame is a complete native document.
//! Later frames describe committed results, never input events or undo commands.
use super::*;
use std::{
    collections::HashMap,
    fs::OpenOptions,
    io::{Error, ErrorKind::InvalidData, Result},
};

const MAGIC: &[u8; 8] = b"SNREC\x01\r\n";
const BASE: u8 = 0;
const APPEND: u8 = 1;
const EDIT: u8 = 2;
const COMPACT_BYTES: u64 = 8 * 1024 * 1024;
const COMPACT_FRAMES: u32 = 256;
const MAX_FRAME: usize = codec::LIMIT + COMPACT_BYTES as usize + 9;
// Apart from color, only a still-growing stroke can change under the same ID.
type Key = (StrokeId, [u8; 3], usize);
fn key(piece: &Piece) -> Key {
    (piece.id, piece.style.rgb, piece.span.point_count())
}
fn invalid() -> Error {
    Error::new(InvalidData, "恢复记录损坏或版本不支持。")
}

#[derive(Default)]
pub struct Journal {
    point: Option<SavePoint>,
    revision: u64,
    live: Option<(usize, usize)>,
    keys: Vec<Vec<Key>>,
    bytes: u64,
    base_bytes: u64,
    sequence: u32,
}

pub struct Batch {
    journal: Journal,
    image: Snapshot,
    change: Change,
}
enum Change {
    Base,
    // (page, append index, number of payload pieces, prior live point count).
    Append(Vec<[usize; 4]>),
    Edit,
}

impl Journal {
    /// One outstanding batch per document. Move it to a worker and install
    /// the returned cursor on success. Failure leaves a fresh cursor, forcing
    /// atomic rebasing instead of appending after a possibly torn record.
    pub fn capture(&mut self, c: &mut Canvas) -> Option<Batch> {
        let writing = c.writing_page();
        let live = writing.map(|i| (i, c.strokes_on(i).last().unwrap().point_count()));
        let point = c.save_point();
        if self.point == Some(point) && self.live == live {
            return None;
        }

        let (image, change) = if self.point.is_none()
            || self.sequence >= COMPACT_FRAMES
            || self.bytes - self.base_bytes >= COMPACT_BYTES
        {
            (c.capture(writing), Change::Base)
        } else if self.revision != c.edit_revision() {
            (c.capture(writing), Change::Edit)
        } else {
            // No structural edit: the existing prefix is immutable except
            // for the last previously live stroke. Do not walk old ink.
            let mut pieces = Vec::new();
            let mut patches = Vec::new();
            for (page, content) in c.document.contents_mut().iter_mut().enumerate() {
                let n = content.strokes.len();
                let first = self.keys[page].len();
                let mut prefix = 0;
                if let Some((old_page, len)) = self.live
                    && old_page == page
                    && content.strokes[first - 1].point_count() != len
                {
                    let last = &content.strokes[first - 1];
                    let tail = &last.samples()[len..];
                    pieces.push(Piece {
                        id: last.id(),
                        style: last.style(),
                        hz: last.ticks_per_second(),
                        raw: Arc::new(tail.to_vec()),
                        span: Span::whole(tail),
                    });
                    prefix = len;
                }
                if first == n && prefix == 0 {
                    continue;
                }
                patches.push([page, first, n - first + usize::from(prefix > 0), prefix]);
                for (i, stroke) in content.strokes[first..].iter_mut().enumerate() {
                    pieces.push(Piece::capture(
                        stroke,
                        writing == Some(page) && first + i + 1 == n,
                    ));
                }
            }
            // A flat payload carries just the additions and current view.
            (
                Snapshot {
                    point,
                    view: c.view,
                    sizes: vec![],
                    pages: vec![pieces],
                },
                Change::Append(patches),
            )
        };
        let mut journal = std::mem::take(self);
        journal.point = Some(point);
        journal.revision = c.edit_revision();
        journal.live = live;
        Some(Batch {
            journal,
            image,
            change,
        })
    }
}

fn indices<const N: usize>(data: &mut Vec<u8>, values: [usize; N]) -> Result<()> {
    for n in values {
        data.extend(u32::try_from(n).map_err(|_| invalid())?.to_le_bytes());
    }
    Ok(())
}

impl Batch {
    pub fn write(mut self, path: &Path) -> Result<Journal> {
        let j = &mut self.journal;
        let base = matches!(self.change, Change::Base);
        j.sequence = if base { 0 } else { j.sequence + 1 };
        // Frame = payload length, CRC(length + payload), sequence, kind,
        // patch byte count, patches, native document payload.
        let mut frame = vec![0; 8];
        frame.extend(j.sequence.to_le_bytes());
        frame.push(match self.change {
            Change::Base => BASE,
            Change::Append(_) => APPEND,
            Change::Edit => EDIT,
        });
        frame.extend(0u32.to_le_bytes());
        match self.change {
            Change::Base => {
                j.keys = self
                    .image
                    .pages
                    .iter()
                    .map(|p| p.iter().map(key).collect())
                    .collect();
            }
            Change::Append(patches) => {
                let mut pieces = self.image.pages[0].iter();
                for patch @ [page, start, count, prefix] in patches {
                    indices(&mut frame, patch)?;
                    let mut chunk = pieces.by_ref().take(count);
                    if prefix > 0 {
                        let tail = chunk.next().ok_or_else(invalid)?;
                        j.keys[page][start - 1].2 += tail.span.point_count();
                    }
                    j.keys[page].extend(chunk.map(key));
                }
            }
            Change::Edit => {
                // Coalesce runs of unchanged strokes across page moves,
                // deletion, undo and redo. Only new/changed ink is encoded.
                let mut old = HashMap::new();
                for (page, keys) in j.keys.iter().enumerate() {
                    for (i, &k) in keys.iter().enumerate() {
                        old.insert(k, (page, i));
                    }
                }
                j.keys.clear();
                for (page, pieces) in self.image.pages.iter_mut().enumerate() {
                    let keys: Vec<_> = pieces.iter().map(key).collect();
                    let mut i = 0;
                    while i < keys.len() {
                        if let Some(&(from, at)) = old.get(&keys[i]) {
                            let mut len = 1;
                            while i + len < keys.len()
                                && old.get(&keys[i + len]) == Some(&(from, at + len))
                            {
                                len += 1;
                            }
                            indices(&mut frame, [page, i, from, at, len])?;
                            i += len;
                        } else {
                            i += 1;
                        }
                    }
                    pieces.retain(|p| !old.contains_key(&key(p)));
                    j.keys.push(keys);
                }
            }
        }
        let patch_size = u32::try_from(frame.len() - 17).map_err(|_| invalid())?;
        frame[13..17].copy_from_slice(&patch_size.to_le_bytes());
        // Keep the payload separate: a checkpoint may be hundreds of MiB.
        let data = self.image.encode()?;
        let bytes = frame.len() + data.len();
        let len = u32::try_from(bytes - 8).map_err(|_| invalid())?;
        if len as usize > MAX_FRAME {
            return Err(invalid());
        }
        frame[..4].copy_from_slice(&len.to_le_bytes());
        let crc = checksum(&frame[..4], &frame[8..], &data);
        frame[4..8].copy_from_slice(&crc.to_le_bytes());
        let write = |file: &mut File| {
            file.write_all(&frame)?;
            file.write_all(&data)
        };
        if base {
            replace(path, |file| {
                file.write_all(MAGIC)?;
                write(file)
            })?;
            j.bytes = (MAGIC.len() + bytes) as u64;
            j.base_bytes = j.bytes;
        } else {
            let mut f = OpenOptions::new().append(true).open(path)?;
            if f.metadata()?.len() != j.bytes {
                return Err(invalid());
            }
            write(&mut f)?;
            f.sync_all()?;
            j.bytes += bytes as u64;
        }
        Ok(self.journal)
    }
}
fn checksum(length: &[u8], header: &[u8], data: &[u8]) -> u32 {
    let mut crc = crc32fast::Hasher::new();
    crc.update(length);
    crc.update(header);
    crc.update(data);
    crc.finalize()
}

pub struct Recovered {
    pub canvas: Canvas,
    pub incomplete_tail: bool,
    pub records: u32,
}
fn number(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize
}

/// A torn or corrupt tail never hides earlier committed frames. Refuse a
/// damaged base or unsupported format instead of inventing an empty note.
pub fn load(path: &Path) -> Result<Recovered> {
    let mut f = File::open(path)?;
    let mut magic = [0; 8];
    f.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid());
    }
    let mut remaining = f.metadata()?.len().saturating_sub(8);
    let mut frames = 0;
    let mut current = None;
    while remaining >= 8 {
        let mut head = [0; 8];
        f.read_exact(&mut head)?;
        let n = number(&head);
        if n < 9 || n as u64 > remaining - 8 || n > MAX_FRAME {
            break;
        }
        let mut payload = Vec::new();
        payload.try_reserve_exact(n).map_err(|_| invalid())?;
        (&mut f).take(n as u64).read_to_end(&mut payload)?;
        if payload.len() != n
            || checksum(&head[..4], &[], &payload) as usize != number(&head[4..])
            || number(&payload) != frames
        {
            break;
        }
        let kind = payload[4];
        let Some((patches, doc)) = payload[9..].split_at_checked(number(&payload[5..])) else {
            break;
        };
        let Ok(mut next) = Canvas::decode(doc) else {
            break;
        };
        match (kind, &mut current) {
            (BASE, None) if patches.is_empty() => current = Some(next),
            (APPEND, Some(c)) => apply_append(c, &mut next, patches)?,
            (EDIT, Some(c)) => {
                apply_edit(c, &mut next, patches)?;
                current = Some(next);
            }
            _ => return Err(invalid()),
        }
        frames += 1;
        remaining -= 8 + n as u64;
    }
    let mut canvas = current.ok_or_else(invalid)?;
    canvas.unfiled_recovery = true;
    Ok(Recovered {
        canvas,
        incomplete_tail: remaining != 0,
        records: frames as u32 - 1,
    })
}

fn apply_append(c: &mut Canvas, next: &mut Canvas, patches: &[u8]) -> Result<()> {
    if next.layout().is_paged() || !patches.len().is_multiple_of(16) {
        return Err(invalid());
    }
    let mut added = std::mem::take(&mut next.document.contents_mut()[0].strokes).into_iter();
    let mut previous = None;
    for patch in patches.as_chunks::<16>().0 {
        let page = number(patch);
        let start = number(&patch[4..]);
        let count = number(&patch[8..]);
        let prefix = number(&patch[12..]);
        let dst = &mut c
            .document
            .contents_mut()
            .get_mut(page)
            .ok_or_else(invalid)?
            .strokes;
        if previous.is_some_and(|p| p >= page)
            || start != dst.len()
            || count == 0
            || count > added.len()
        {
            return Err(invalid());
        }
        previous = Some(page);
        let mut chunk = added.by_ref().take(count);
        if prefix > 0 {
            let tail = chunk.next().ok_or_else(invalid)?;
            if !dst
                .last_mut()
                .is_some_and(|s| s.extend_recovered(prefix, &tail))
            {
                return Err(invalid());
            }
        }
        dst.extend(chunk);
    }
    if added.len() != 0 {
        return Err(invalid());
    }
    c.view = next.view;
    c.views = std::mem::take(&mut next.views);
    c.appearance = next.appearance;
    Ok(())
}

fn apply_edit(c: &mut Canvas, next: &mut Canvas, patches: &[u8]) -> Result<()> {
    if c.layout().is_paged() != next.layout().is_paged() || !patches.len().is_multiple_of(20) {
        return Err(invalid());
    }
    let mut old: Vec<Vec<_>> = c
        .document
        .contents_mut()
        .iter_mut()
        .map(|p| {
            std::mem::take(&mut p.strokes)
                .into_iter()
                .map(Some)
                .collect()
        })
        .collect();
    let mut runs = patches.as_chunks::<20>().0.iter().peekable();
    for (page, content) in next.document.contents_mut().iter_mut().enumerate() {
        let mut added = std::mem::take(&mut content.strokes).into_iter();
        let dst = &mut content.strokes;
        while let Some(&run) = runs.peek() {
            if number(run) != page {
                break;
            }
            let insert = number(&run[4..])
                .checked_sub(dst.len())
                .ok_or_else(invalid)?;
            if insert > added.len() {
                return Err(invalid());
            }
            dst.extend(added.by_ref().take(insert));
            let from = number(&run[8..]);
            let start = number(&run[12..]);
            let end = start.checked_add(number(&run[16..])).ok_or_else(invalid)?;
            let source = old
                .get_mut(from)
                .and_then(|p| p.get_mut(start..end))
                .ok_or_else(invalid)?;
            for stroke in source {
                dst.push(stroke.take().ok_or_else(invalid)?);
            }
            runs.next();
        }
        dst.extend(added);
    }
    if runs.next().is_some() {
        return Err(invalid());
    }
    Ok(())
}
