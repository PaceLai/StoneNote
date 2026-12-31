//! Independent crash journal. Media frames reference immutable private originals.
//! Later frames describe committed results, never input events or undo commands.
use super::*;
use crate::media::{Resource, ResourceId};
use std::{
    collections::HashMap,
    fs::OpenOptions,
    io::{Error, ErrorKind::InvalidData, Result},
};
use std::{collections::HashSet, path::PathBuf, sync::Weak};

const MAGIC: &[u8; 8] = b"SNREC\x04\r\n";
const BASE: u8 = 0;
const APPEND: u8 = 1;
const EDIT: u8 = 2;
const COMPACT_BYTES: u64 = 8 * 1024 * 1024;
const COMPACT_FRAMES: u32 = 256;
const MAX_FRAME: usize = codec::LIMIT + COMPACT_BYTES as usize + 9;
// A stroke may keep its ID while changing geometry, width or color.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    id: StrokeId,
    style: StrokeStyle,
    transform: crate::Transform,
    count: usize,
}
fn key(piece: &Piece) -> Key {
    Key {
        id: piece.id,
        style: piece.style,
        transform: piece.transform,
        count: piece.span.point_count(),
    }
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
    // Includes old frames even when their placements have since been deleted.
    assets: HashSet<ResourceId>,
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
                let n = content.ink.strokes.len();
                let first = self.keys[page].len();
                let mut prefix = 0;
                if let Some((old_page, len)) = self.live
                    && old_page == page
                    && content.ink.strokes[first - 1].point_count() != len
                {
                    let last = &content.ink.strokes[first - 1];
                    let tail = &last.samples()[len..];
                    pieces.push(Piece {
                        id: last.id(),
                        transform: last.transform(),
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
                for (i, stroke) in content.ink.strokes[first..].iter_mut().enumerate() {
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
                    default_paper: None,
                    papers: vec![Default::default()],
                    pages: vec![pieces],
                    media: vec![],
                    groups: Default::default(),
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
        let append = matches!(self.change, Change::Append(_));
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
                        j.keys[page][start - 1].count += tail.span.point_count();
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
                        old.insert(k.id, (k, page, i));
                    }
                }
                let prior = |k: &Key| {
                    old.get(&k.id)
                        .filter(|(prev, _, _)| prev == k)
                        .map(|&(_, page, i)| (page, i))
                };
                j.keys.clear();
                for (page, pieces) in self.image.pages.iter_mut().enumerate() {
                    let keys: Vec<_> = pieces.iter().map(key).collect();
                    let mut i = 0;
                    while i < keys.len() {
                        if let Some((from, at)) = prior(&keys[i]) {
                            let mut len = 1;
                            while i + len < keys.len()
                                && prior(&keys[i + len]) == Some((from, at + len))
                            {
                                len += 1;
                            }
                            indices(&mut frame, [page, i, from, at, len])?;
                            i += len;
                        } else {
                            i += 1;
                        }
                    }
                    pieces.retain(|p| prior(&key(p)).is_none());
                    j.keys.push(keys);
                }
            }
        }
        let patch_size = u32::try_from(frame.len() - 17).map_err(|_| invalid())?;
        frame[13..17].copy_from_slice(&patch_size.to_le_bytes());
        // Keep the payload separate: a checkpoint may be hundreds of MiB.
        let dir = asset_dir(path);
        let mut pending = PendingAssets::default();
        let data = if append {
            codec::encode(&self.image)?
        } else {
            // A fresh cursor may be rebasing a log from another process.
            // In that case we cannot prove which missing blobs it references.
            let known = j.bytes != 0
                || match metadata(path)? {
                    None => true,
                    Some(m) if m.is_file() => false,
                    Some(_) => return Err(invalid()),
                };
            if self.image.media.iter().any(|m| !m.is_empty()) {
                fs::create_dir_all(&dir)?;
                if !metadata(&dir)?.is_some_and(|m| m.is_dir()) {
                    return Err(invalid());
                }
            }

            let mut data = Vec::new();
            container::encode(
                &self.image,
                &mut data,
                Some(&mut |resource| {
                    let dest = dir.join(name(resource.id()));
                    // A fresh cursor may inherit files left by a previous process.
                    // Validate before reusing them in a replacement checkpoint.
                    let prior = metadata(&dest)?;
                    if let Some(m) = &prior {
                        if !m.is_file() {
                            return Err(invalid());
                        }
                        if m.len() == resource.bytes().len() as u64
                            && (!base || matches_original(&dest, resource)?)
                        {
                            return Ok(());
                        }
                    }
                    replace(&dest, |f| container::write_bytes(f, resource.bytes()))?;
                    if known && prior.is_none() && !j.assets.contains(&resource.id()) {
                        pending.created.push(dest);
                    }
                    Ok(())
                }),
            )?;
            data
        };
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
            pending.commit();
            j.bytes = (MAGIC.len() + bytes) as u64;
            j.base_bytes = j.bytes;
            j.assets.clear();
        } else {
            let mut f = OpenOptions::new().append(true).open(path)?;
            if f.metadata()?.len() != j.bytes {
                return Err(invalid());
            }
            write(&mut f)?;
            // A complete frame can be readable even if sync_all fails.
            pending.commit();
            f.sync_all()?;
            j.bytes += bytes as u64;
        }
        j.assets.extend(
            self.image
                .media
                .iter()
                .flat_map(|m| m.all())
                .map(|o| o.source().resource().id()),
        );
        if base {
            // Only the new base is reachable now. A cleanup failure cannot
            // undo a successful publication.
            let _ = prune(&dir, &j.assets);
        }
        Ok(self.journal)
    }
}

#[derive(Default)]
struct PendingAssets {
    created: Vec<PathBuf>,
}
impl PendingAssets {
    fn commit(&mut self) {
        self.created.clear();
    }
}
impl Drop for PendingAssets {
    fn drop(&mut self) {
        for path in &self.created {
            let _ = fs::remove_file(path);
        }
    }
}
fn asset_dir(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".assets");
    PathBuf::from(name)
}
fn name(id: ResourceId) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
fn matches_original(path: &Path, resource: &Resource) -> Result<bool> {
    let mut f = File::open(path)?;
    let mut buf = [0; 64 * 1024];
    for chunk in resource.bytes().chunks(buf.len()) {
        f.read_exact(&mut buf[..chunk.len()])?;
        if &buf[..chunk.len()] != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}
// Only NotFound proves absence. Never follow a sidecar link or junction.
fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    // FILE_ATTRIBUTE_REPARSE_POINT
                    return Err(invalid());
                }
            }
            if m.is_symlink() {
                return Err(invalid());
            }
            Ok(Some(m))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
/// Caller owns the exclusive instance lease or serial document worker.
/// Even an unreadable or unsupported log protects its entire sidecar.
pub fn cleanup_orphans(path: &Path) -> Result<()> {
    if metadata(path)?.is_none() {
        prune(&asset_dir(path), &HashSet::new())?;
    }
    Ok(())
}

/// Explicit retirement. Reset the editor's cursor even on failure: the log
/// may have been removed before cleanup was interrupted.
pub fn retire(path: &Path) -> Result<()> {
    if let Some(m) = metadata(path)? {
        if !m.is_file() {
            return Err(invalid());
        }
        fs::remove_file(path)?;
    }
    cleanup_orphans(path)
}

fn asset_name(s: &str) -> bool {
    if s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return true;
    }
    // A crash during replace() can also leave a complete temporary original.
    s.strip_prefix(".stonenote-")
        .and_then(|s| s.strip_suffix(".tmp"))
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(pid, id)| {
            [pid, id]
                .iter()
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        })
}

fn prune(dir: &Path, live: &HashSet<ResourceId>) -> Result<()> {
    match metadata(dir)? {
        None => return Ok(()),
        Some(m) if m.is_dir() => (),
        Some(_) => return Err(invalid()),
    }
    let keep: HashSet<_> = live.iter().copied().map(name).collect();
    let mut empty = true;
    for file in fs::read_dir(dir)? {
        let file = file?;
        let Some(name) = file.file_name().to_str().map(str::to_owned) else {
            empty = false;
            continue;
        };
        if asset_name(&name)
            && !keep.contains(&name)
            && file.file_type()?.is_file()
            && metadata(&file.path())?.is_some_and(|m| m.is_file())
        {
            fs::remove_file(file.path())?;
        } else {
            empty = false;
        }
    }
    if empty {
        fs::remove_dir(dir)?;
    }
    Ok(())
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
    let mut resources: HashMap<ResourceId, Weak<Resource>> = HashMap::new();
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
        let decoded = if kind != APPEND {
            container::decode(
                &mut &doc[..],
                doc.len() as u64,
                Some(&mut |id, kind, n| {
                    if let Some(resource) = resources.get(&id).and_then(Weak::upgrade) {
                        return Ok(resource);
                    }
                    let mut f = File::open(asset_dir(path).join(name(id)))?;
                    if f.metadata()?.len() != n as u64 {
                        return Err(invalid());
                    }
                    let resource = Resource::new(kind, container::read_bytes(&mut f, n)?)
                        .ok_or_else(invalid)?;
                    resources.insert(id, Arc::downgrade(&resource));
                    Ok(resource)
                }),
            )
        } else {
            codec::decode(doc).map(|c| (c, container::GroupTable::default()))
        };
        let Ok((mut next, groups)) = decoded else {
            break;
        };
        match (kind, &mut current) {
            (BASE, None) if patches.is_empty() => {
                groups.install(&mut next)?;
                current = Some(next);
            }
            (APPEND, Some(c)) => apply_append(c, &mut next, patches)?,
            (EDIT, Some(c)) => {
                apply_edit(c, &mut next, patches)?;
                groups.install(&mut next)?;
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
    let mut added = std::mem::take(&mut next.document.contents_mut()[0].ink.strokes).into_iter();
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
            .ink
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
            std::mem::take(&mut p.ink.strokes)
                .into_iter()
                .map(Some)
                .collect()
        })
        .collect();
    let mut runs = patches.as_chunks::<20>().0.iter().peekable();
    for (page, content) in next.document.contents_mut().iter_mut().enumerate() {
        let mut added = std::mem::take(&mut content.ink.strokes).into_iter();
        let dst = &mut content.ink.strokes;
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
