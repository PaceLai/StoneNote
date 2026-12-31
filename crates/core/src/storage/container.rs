//! V4 stores a checksummed manifest, the ink block and the
//! originals, packed in first-use order without gaps or arbitrary offsets.
//! Recovery references are private and never resolved from a native file.
use super::*;
use crate::media::{Kind, Media, Object, Placement, Resource, ResourceId};
use crate::{Element, Group, document::PageContent};
use std::collections::{HashMap, HashSet};
use std::io::{Error, ErrorKind::InvalidData, Result};

const REF_MAGIC: &[u8; 8] = b"SNREF\x04\r\n";
const ENTRY: usize = 32 + 4 + 8;
const OBJECT: usize = 4 + 4 + 48 + 1;
const BLOCK: usize = 64 * 1024;

/// Admission check for a new object or a batch of PDF sheets. Count only
/// reachable resources and intern repeated imports against their live Arc.
/// No hashing, encoding, sample copies or disk operations on the editor thread.
pub(crate) fn prepare_import(
    canvas: &mut Canvas,
    incoming: &Arc<Resource>,
    placements: impl Iterator<Item = Placement>,
    sheets: usize,
) -> Option<Arc<Resource>> {
    import_with_limit(canvas, incoming, placements, sheets, LIMIT as u64)?;
    Some(canvas.document.originals.intern(incoming))
}
fn import_with_limit(
    canvas: &Canvas,
    incoming: &Arc<Resource>,
    placements: impl Iterator<Item = Placement>,
    sheets: usize,
    limit: u64,
) -> Option<()> {
    let added = placements.map(object_cost).sum::<u64>()
        + (16 + 8 + 9 + codec::PAPER_BYTES as u64) * sheets as u64;
    fits([canvas], Some(incoming), added, limit)
}

fn object_cost(p: Placement) -> u64 {
    OBJECT as u64 + if p.crop.is_some() { 32 } else { 0 }
}

pub(crate) fn can_append(canvas: &Canvas, fragment: &Canvas) -> bool {
    // The fragment has one infinite surface. Exclude its header, empty index
    // and ink envelope. Separate support groups are a safe upper bound.
    fits(
        [canvas, fragment],
        None,
        0,
        LIMIT as u64 + 24 + 4 + 9 + 50 + 8 + codec::PAPER_BYTES as u64,
    )
    .is_some()
}

fn fits<'a>(
    canvases: impl IntoIterator<Item = &'a Canvas>,
    incoming: Option<&Arc<Resource>>,
    mut total: u64,
    limit: u64,
) -> Option<()> {
    let mut seen = HashMap::new();
    for canvas in canvases {
        total += 24
            + 4
            + 9 * canvas.document.contents.len() as u64
            + canvas
                .document
                .contents
                .iter()
                .flat_map(|p| p.groups.iter())
                .map(|g| 12 + 5 * g.members().len() as u64)
                .sum::<u64>()
            + codec::ink_bytes(canvas);
        for object in canvas
            .document
            .contents
            .iter()
            .flat_map(|page| page.media.all())
        {
            let resource = object.source().resource();
            match seen.insert(resource.id(), resource.kind()) {
                None => total += ENTRY as u64 + resource.bytes().len() as u64,
                Some(kind) if kind != resource.kind() => return None,
                _ => {}
            }
            total += object_cost(object.placement());
        }
    }
    if let Some(r) = incoming {
        match seen.get(&r.id()) {
            None => total += ENTRY as u64 + r.bytes().len() as u64,
            Some(kind) if *kind != r.kind() => return None,
            _ => {}
        }
    }
    (total <= limit).then_some(())
}

fn invalid() -> Error {
    Error::new(InvalidData, "媒体资源或引用损坏，文档无法读取。")
}
fn check(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid()) }
}
fn size(n: u64) -> Result<usize> {
    if n > LIMIT as u64 {
        return Err(Error::new(InvalidData, "文档超过 1 GiB。"));
    }
    Ok(n as usize)
}

pub(super) fn read_bytes(input: &mut impl Read, n: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(n).map_err(|_| invalid())?;
    input.take(n as u64).read_to_end(&mut data)?;
    check(data.len() == n)?;
    Ok(data)
}
pub(super) fn write_bytes(out: &mut impl Write, data: &[u8]) -> Result<()> {
    for chunk in data.chunks(BLOCK) {
        out.write_all(chunk)?;
    }
    Ok(())
}

fn count(out: &mut Vec<u8>, n: usize) -> Result<()> {
    out.extend(u32::try_from(n).map_err(|_| invalid())?.to_le_bytes());
    Ok(())
}
// Runtime IDs never leave the process. Indices refer to the complete
// page, even in a sparse journal frame, so install after patch replay.
struct StoredGroup {
    angle: f64,
    members: Vec<(bool, usize)>,
}
#[derive(Default)]
pub(super) struct GroupTable(Vec<Vec<StoredGroup>>);
impl GroupTable {
    pub fn capture(pages: &[PageContent]) -> Self {
        Self(
            pages
                .iter()
                .map(|p| {
                    if p.groups.is_empty() {
                        return vec![];
                    }
                    let mut indices = HashMap::new();
                    for (i, s) in p.ink.strokes().iter().enumerate() {
                        indices.insert(Element::Ink(s.id()), (false, i));
                    }
                    for (i, o) in p.media.objects().iter().enumerate() {
                        indices.insert(Element::Object(o.id()), (true, i));
                    }
                    p.groups
                        .iter()
                        .map(|g| StoredGroup {
                            angle: g.angle(),
                            members: g.members().iter().map(|e| indices[e]).collect(),
                        })
                        .collect()
                })
                .collect(),
        )
    }
    fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        for groups in &self.0 {
            count(out, groups.len())?;
            for g in groups {
                out.extend(g.angle.to_le_bytes());
                count(out, g.members.len())?;
                for &(object, i) in &g.members {
                    out.push(u8::from(object));
                    count(out, i)?;
                }
            }
        }
        Ok(())
    }
    fn read(index: &mut Index<'_>, pages: usize) -> Result<Self> {
        let mut table = Vec::new();
        for _ in 0..pages {
            let n = index.number()?;
            check(n <= index.0.len() / 22)?;
            let mut groups = Vec::new();
            let mut used = HashSet::new();
            for _ in 0..n {
                let angle = f64::from_le_bytes(index.bytes()?);
                check(angle.is_finite() && (0.0..=std::f64::consts::TAU).contains(&angle))?;
                let len = index.number()?;
                check(len >= 2 && len <= index.0.len() / 5)?;
                let mut members = Vec::new();
                for _ in 0..len {
                    let member = (index.flag()?, index.number()?);
                    check(used.insert(member))?;
                    members.push(member);
                }
                groups.push(StoredGroup { angle, members });
            }
            table.push(groups);
        }
        Ok(Self(table))
    }
    pub fn install(self, c: &mut Canvas) -> Result<()> {
        for (page, groups) in c.document.contents_mut().iter_mut().zip(self.0) {
            for g in groups {
                let mut members = Vec::new();
                for (object, i) in g.members {
                    members.push(if object {
                        Element::Object(page.media.objects().get(i).ok_or_else(invalid)?.id())
                    } else {
                        Element::Ink(page.ink.strokes().get(i).ok_or_else(invalid)?.id())
                    });
                }
                Arc::make_mut(&mut page.groups).push(Group::new(members, g.angle));
            }
        }
        Ok(())
    }
}
fn manifest(
    doc: &Snapshot,
    resources: &[&Resource],
    slots: &HashMap<ResourceId, usize>,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    count(&mut out, resources.len())?;
    for resource in resources {
        out.extend(resource.id());
        let pages = match resource.kind() {
            Kind::Image => 0,
            Kind::Pdf { pages } => pages,
        };
        out.extend(pages.to_le_bytes());
        out.extend((resource.bytes().len() as u64).to_le_bytes());
    }
    for page in &doc.media {
        out.push(u8::from(page.background.is_some()));
        count(&mut out, page.objects.len())?;
        for object in page.all() {
            let source = object.source();
            count(&mut out, slots[&source.resource().id()])?;
            out.extend(source.page().to_le_bytes());
            let p = object.placement();
            for value in p.x_axis.into_iter().chain(p.y_axis).chain(p.origin) {
                out.extend(value.to_le_bytes());
            }
            out.push(u8::from(p.crop.is_some()));
            if let Some(bounds) = p.crop {
                for value in bounds.into_iter().flatten() {
                    out.extend(value.to_le_bytes());
                }
            }
        }
    }
    doc.groups.write(&mut out)?;
    Ok(out)
}

pub(super) fn write(doc: &Snapshot, out: &mut impl Write) -> Result<()> {
    encode(doc, out, None)
}
type Store<'a> = &'a mut dyn FnMut(&Resource) -> Result<()>;
pub(super) fn encode(
    doc: &Snapshot,
    out: &mut impl Write,
    mut store: Option<Store<'_>>,
) -> Result<()> {
    let ink = codec::encode(doc)?;
    let mut resources: Vec<&Resource> = Vec::new();
    let mut slots = HashMap::new();
    let mut total = ink.len();
    for object in doc.media.iter().flat_map(Media::all) {
        let r = object.source().resource();
        let i = *slots.entry(r.id()).or_insert(resources.len());
        if i == resources.len() {
            total = size(total as u64 + r.bytes().len() as u64)?;
            resources.push(r);
        } else {
            check(resources[i].kind() == r.kind())?;
        }
    }
    let index = manifest(doc, &resources, &slots)?;
    size((total + 24 + index.len()) as u64)?;
    out.write_all(if store.is_some() {
        REF_MAGIC
    } else {
        DOCUMENT_FORMAT.magic
    })?;
    out.write_all(&DOCUMENT_FORMAT.version.to_le_bytes())?;
    out.write_all(&(index.len() as u32).to_le_bytes())?;
    out.write_all(&(ink.len() as u32).to_le_bytes())?;
    out.write_all(&crc32fast::hash(&index).to_le_bytes())?;
    write_bytes(out, &index)?;
    write_bytes(out, &ink)?;
    for resource in resources {
        if let Some(f) = &mut store {
            f(resource)?;
        } else {
            write_bytes(out, resource.bytes())?;
        }
    }
    Ok(())
}

struct Index<'a>(&'a [u8]);
impl Index<'_> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (bytes, rest) = self.0.split_at_checked(N).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(bytes.try_into().unwrap())
    }
    fn number(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.bytes()?) as usize)
    }
    fn flag(&mut self) -> Result<bool> {
        match self.bytes()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(invalid()),
        }
    }
    fn point(&mut self) -> Result<[f64; 2]> {
        Ok([
            f64::from_le_bytes(self.bytes()?),
            f64::from_le_bytes(self.bytes()?),
        ])
    }
    fn object(&mut self, resources: &[Arc<Resource>], used: &mut [bool]) -> Result<Object> {
        let i = self.number()?;
        let resource = resources.get(i).ok_or_else(invalid)?;
        used[i] = true;
        let source = resource.source(self.number()? as u32).ok_or_else(invalid)?;
        let placement = Placement {
            x_axis: self.point()?,
            y_axis: self.point()?,
            origin: self.point()?,
            crop: if self.flag()? {
                Some([self.point()?, self.point()?])
            } else {
                None
            },
        };
        Object::new(source, placement).ok_or_else(invalid)
    }
}

pub(super) fn read(input: &mut impl Read, len: u64) -> Result<Canvas> {
    let (mut canvas, groups) = decode(input, len, None)?;
    groups.install(&mut canvas)?;
    Ok(canvas)
}
type Resolve<'a> = &'a mut dyn FnMut(ResourceId, Kind, usize) -> Result<Arc<Resource>>;
pub(super) fn decode(
    input: &mut impl Read,
    len: u64,
    mut resolve: Option<Resolve<'_>>,
) -> Result<(Canvas, GroupTable)> {
    let len = size(len)?;
    check(len >= 12)?;
    let mut head = [0; 12];
    input.read_exact(&mut head)?;
    if head[..8] != *REF_MAGIC && head[..8] != *DOCUMENT_FORMAT.magic {
        return Err(Error::new(InvalidData, "无法识别 StoneNote 文档。"));
    }
    let version = u32::from_le_bytes(head[8..].try_into().unwrap());
    if version != DOCUMENT_FORMAT.version {
        return Err(Error::new(
            InvalidData,
            format!(
                "不支持此文件版本（{version}），当前仅支持版本 {}。",
                DOCUMENT_FORMAT.version
            ),
        ));
    }
    check((head[..8] == *REF_MAGIC) == resolve.is_some())?;
    check(len >= 24)?;
    let mut fields = [0; 12];
    input.read_exact(&mut fields)?;
    let mut fields = Index(&fields);
    let index_len = fields.number()?;
    let ink_len = fields.number()?;
    let crc = fields.number()?;
    check(index_len <= len - 24 && ink_len <= len - 24 - index_len)?;
    let bytes = read_bytes(input, index_len)?;
    check(crc32fast::hash(&bytes) as usize == crc)?;
    let mut index = Index(&bytes);
    let count = index.number()?;
    check(count <= index.0.len() / (ENTRY + OBJECT))?;
    let mut canvas = codec::decode(&read_bytes(input, ink_len)?)?;
    let paged = canvas.layout().is_paged();
    let mut total = 24 + index_len + ink_len;
    let mut unique = HashSet::new();
    let mut resources = Vec::new();
    for _ in 0..count {
        let id: ResourceId = index.bytes()?;
        check(unique.insert(id))?;
        let kind = match index.number()? {
            0 => Kind::Image,
            n => Kind::Pdf { pages: n as u32 },
        };
        let n = size(u64::from_le_bytes(index.bytes()?))?;
        total = size(total as u64 + n as u64)?;
        check(n > 0)?;
        let resource = if let Some(f) = &mut resolve {
            f(id, kind, n)?
        } else {
            check(total <= len)?;
            Resource::new(kind, read_bytes(input, n)?).ok_or_else(invalid)?
        };
        check(resource.id() == id && resource.kind() == kind && resource.bytes().len() == n)?;
        resources.push(canvas.document.originals.intern(&resource));
    }
    check(if resolve.is_some() {
        24 + index_len + ink_len == len
    } else {
        total == len
    })?;
    let mut used = vec![false; count];
    for page in canvas.document.contents_mut() {
        let background = index.flag()?;
        let n = index.number()?;
        check(n <= index.0.len() / OBJECT)?;
        if background {
            let obj = index.object(&resources, &mut used)?;
            check(paged && matches!(obj.source().resource().kind(), Kind::Pdf { .. }))?;
            page.media.background = Some(Box::new(obj));
        }
        for _ in 0..n {
            page.media
                .objects
                .push(index.object(&resources, &mut used)?);
        }
    }
    let groups = GroupTable::read(&mut index, canvas.document.contents.len())?;
    check(index.0.is_empty() && used.into_iter().all(|v| v))?;
    Ok((canvas, groups))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tool, media::PdfSheet};
    #[test]
    fn import_budget_matches_the_actual_container_including_cut_support() {
        let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
        for x in [0., 100.] {
            c.contact(1, 1, [x, 30.], None, false);
        }
        c.end(1);
        c.set_tool(Tool::AreaEraser { diameter_dip: 4 });
        c.contact(2, 2, [30., 30.], None, false);
        c.end(2);
        let pdf = Resource::new(Kind::Pdf { pages: 2 }, vec![12; 42]).unwrap();
        let p = Placement {
            crop: Some([[0., 1.], [25., 35.]]),
            ..Default::default()
        };
        c.insert_object(0, pdf.source(1).unwrap(), p).unwrap();
        assert!(c.insert_pdf(
            1,
            &pdf,
            &[PdfSheet {
                page: 0,
                size: PageSize::A4,
                placement: p
            }]
        ));
        let expected = c.snapshot().unwrap().encode().unwrap().len() as u64;
        assert!(c.undo());
        assert!(import_with_limit(&c, &pdf, [p].into_iter(), 1, expected - 1).is_none());
        assert!(import_with_limit(&c, &pdf, [p].into_iter(), 1, expected).is_some());
        assert!(c.can_redo());
    }
}
