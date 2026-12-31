//! Immutable originals and document-space placements. Import workers supply
//! decoded metadata. No file handles, decoders or renderer state live here.
use crate::{Canvas, PageSize, Point, document::PageContent, pages::PageEdit};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{
    Arc, OnceLock, Weak,
    atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Image,
    Pdf { pages: u32 },
}

pub type ResourceId = [u8; 32];

/// Construct once on a worker. Copies, history and snapshots clone the Arc.
pub struct Resource {
    id: ResourceId,
    kind: Kind,
    bytes: Vec<u8>,
    // Optional metadata from the import worker. Never encoded in V4.
    extents: OnceLock<Arc<[Point]>>,
}
impl Resource {
    pub fn new(kind: Kind, bytes: Vec<u8>) -> Option<Arc<Self>> {
        if bytes.is_empty()
            || bytes.len() >= crate::storage::LIMIT
            || kind == (Kind::Pdf { pages: 0 })
        {
            return None;
        }
        let id = Sha256::digest(&bytes).into();
        Some(Arc::new(Self {
            id,
            kind,
            bytes,
            extents: OnceLock::new(),
        }))
    }
    pub fn id(&self) -> ResourceId {
        self.id
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn source(self: &Arc<Self>, page: u32) -> Option<Source> {
        let count = match self.kind {
            Kind::Image => 1,
            Kind::Pdf { pages } => pages,
        };
        (page < count).then(|| Source {
            resource: self.clone(),
            page,
        })
    }
}

/// The history and snapshots own their originals. This per-document index
/// also finds them when no placement remains in the current revision.
#[derive(Default)]
pub(super) struct Originals {
    entries: HashMap<(ResourceId, Kind), Weak<Resource>>,
    next_sweep: usize,
}

impl Originals {
    pub(super) fn intern(&mut self, incoming: &Arc<Resource>) -> Arc<Resource> {
        let key = (incoming.id(), incoming.kind());
        if let Some(original) = self.entries.get(&key).and_then(Weak::upgrade) {
            // A V4 or recovered original may lack the new import's dimensions.
            if let Some(extents) = incoming.extents.get() {
                original.extents.get_or_init(|| extents.clone());
            }
            return original;
        }
        if self.entries.len() >= self.next_sweep {
            self.entries.retain(|_, r| r.strong_count() != 0);
            self.next_sweep = (self.entries.len() * 2).max(64);
        }
        self.entries.insert(key, Arc::downgrade(incoming));
        incoming.clone()
    }
}

/// Immutable result of probing a file on a worker. Extents are in oriented
/// source coordinates. Only the original goes into document storage.
pub struct Import {
    pub original: Arc<Resource>,
    pub extents: Arc<[Point]>,
}

impl Import {
    pub fn new(original: Arc<Resource>, extents: Vec<Point>) -> Self {
        let extents: Arc<[Point]> = extents.into();
        original.extents.get_or_init(|| extents.clone());
        Self { original, extents }
    }

    pub fn pdf_pages(&self) -> u32 {
        match self.original.kind() {
            Kind::Image => 0,
            Kind::Pdf { pages } => pages,
        }
    }
}

#[derive(Clone)]
pub struct Source {
    resource: Arc<Resource>,
    page: u32,
}
impl Source {
    pub fn known_extent(&self) -> Option<Point> {
        self.resource
            .extents
            .get()?
            .get(self.page as usize)
            .copied()
            .filter(|size| size.iter().all(|v| v.is_finite() && *v > 0.))
    }
    pub fn resource(&self) -> &Arc<Resource> {
        &self.resource
    }
    pub fn page(&self) -> u32 {
        self.page
    }
}

/// Source coordinates to local page (or infinite canvas) coordinates.
/// Crop bounds, if any, are min/max in source space before the transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x_axis: Point,
    pub y_axis: Point,
    pub origin: Point,
    pub crop: Option<[Point; 2]>,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            x_axis: [1., 0.],
            y_axis: [0., 1.],
            origin: [0.; 2],
            crop: None,
        }
    }
}
impl Placement {
    pub fn map(&self, [x, y]: Point) -> Point {
        std::array::from_fn(|i| self.origin[i] + x * self.x_axis[i] + y * self.y_axis[i])
    }
    fn det(&self) -> f64 {
        self.x_axis[0] * self.y_axis[1] - self.x_axis[1] * self.y_axis[0]
    }
    pub fn unmap(&self, [x, y]: Point) -> Option<Point> {
        if !self.valid() {
            return None;
        }
        let (x, y) = (x - self.origin[0], y - self.origin[1]);
        let det = self.det();
        let p = [
            (x * self.y_axis[1] - y * self.y_axis[0]) / det,
            (y * self.x_axis[0] - x * self.x_axis[1]) / det,
        ];
        p.iter().all(|v| v.is_finite()).then_some(p)
    }
    pub fn valid(&self) -> bool {
        let valid = |p: Point| p.iter().all(|v| v.abs() <= 1e30);
        valid(self.origin)
            && valid(self.x_axis)
            && valid(self.y_axis)
            && self.det().abs() >= f64::MIN_POSITIVE
            && self
                .crop
                .is_none_or(|[a, b]| valid(a) && valid(b) && a[0] < b[0] && a[1] < b[1])
    }
}

/// Runtime identity survives moves and undo, like StrokeId.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectId(u64);

#[derive(Clone)]
pub struct Object {
    id: ObjectId,
    source: Source,
    placement: Placement,
}
impl Object {
    pub(crate) fn new(source: Source, placement: Placement) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        placement.valid().then(|| Self {
            id: ObjectId(NEXT.fetch_add(1, Ordering::Relaxed)),
            source,
            placement,
        })
    }
    pub fn id(&self) -> ObjectId {
        self.id
    }
    pub fn source(&self) -> &Source {
        &self.source
    }
    pub fn placement(&self) -> Placement {
        self.placement
    }
}

#[derive(Default, Clone)]
pub struct Media {
    pub(crate) background: Option<Box<Object>>,
    pub(crate) objects: Vec<Object>,
}
impl Media {
    pub fn background(&self) -> Option<&Object> {
        self.background.as_deref()
    }
    /// Back to front. All objects are below all ink.
    pub fn objects(&self) -> &[Object] {
        &self.objects
    }
    pub fn is_empty(&self) -> bool {
        self.background.is_none() && self.objects.is_empty()
    }
    pub(crate) fn all(&self) -> impl Iterator<Item = &Object> {
        self.background().into_iter().chain(&self.objects)
    }
}

pub(super) enum Edit {
    Insert(usize, Object),
    Remove(usize),
    Move(usize, usize),
    Place(usize, Placement),
}
impl Edit {
    pub fn object(&self, media: &Media) -> ObjectId {
        match self {
            Self::Insert(_, obj) => obj.id,
            Self::Remove(i) | Self::Move(i, _) | Self::Place(i, _) => media.objects[*i].id,
        }
    }

    pub fn apply(self, media: &mut Media) -> Self {
        let objects = &mut media.objects;
        match self {
            Self::Insert(i, obj) => {
                objects.insert(i, obj);
                Self::Remove(i)
            }
            Self::Remove(i) => Self::Insert(i, objects.remove(i)),
            Self::Move(i, j) => {
                let obj = objects.remove(i);
                objects.insert(j, obj);
                Self::Move(j, i)
            }
            Self::Place(i, p) => Self::Place(i, std::mem::replace(&mut objects[i].placement, p)),
        }
    }
}

/// Validated by core as one batch before any layout or history mutation.
pub struct PdfSheet {
    pub page: u32,
    pub size: PageSize,
    pub placement: Placement,
}

impl Canvas {
    pub fn media(&self, page: usize) -> Option<&Media> {
        self.document.contents.get(page).map(|p| &p.media)
    }
    pub fn insert_object(
        &mut self,
        page: usize,
        source: Source,
        placement: Placement,
    ) -> Option<ObjectId> {
        if self.has_contact() {
            return None;
        }
        let index = self.media(page)?.objects.len();
        let resource =
            crate::storage::prepare_import(self, &source.resource, [placement].into_iter(), 0)?;
        let object = Object::new(Source { resource, ..source }, placement)?;
        let id = object.id;
        self.document.edit_media(page, Edit::Insert(index, object));
        Some(id)
    }
    fn edit_object(
        &mut self,
        page: usize,
        id: ObjectId,
        edit: impl FnOnce(usize, &[Object]) -> Option<Edit>,
    ) -> bool {
        if self.has_contact() {
            return false;
        }
        if self.group_of(page, crate::Element::Object(id)).is_some() {
            return false;
        }
        let Some(objects) = self.media(page).map(Media::objects) else {
            return false;
        };
        let Some(change) = objects
            .iter()
            .position(|o| o.id == id)
            .and_then(|i| edit(i, objects))
        else {
            return false;
        };
        self.document.edit_media(page, change);
        true
    }
    pub fn place_object(&mut self, page: usize, id: ObjectId, placement: Placement) -> bool {
        self.edit_object(page, id, |i, objects| {
            (placement.valid() && objects[i].placement != placement)
                .then_some(Edit::Place(i, placement))
        })
    }
    pub fn remove_object(&mut self, page: usize, id: ObjectId) -> bool {
        if self.group_of(page, crate::Element::Object(id)).is_some() {
            return self.edit_elements(
                page,
                &[crate::Element::Object(id)],
                crate::ElementEdit::Delete,
            );
        }
        self.edit_object(page, id, |i, _| Some(Edit::Remove(i)))
    }
    pub fn reorder_object(&mut self, page: usize, id: ObjectId, to: usize) -> bool {
        self.edit_object(page, id, |i, objects| {
            (i != to && to < objects.len()).then_some(Edit::Move(i, to))
        })
    }
    pub fn insert_pdf(&mut self, at: usize, pdf: &Arc<Resource>, sheets: &[PdfSheet]) -> bool {
        if self.has_contact()
            || !self.layout().is_paged()
            || at > self.layout().page_count()
            || !matches!(pdf.kind(), Kind::Pdf { .. })
            || sheets.is_empty()
        {
            return false;
        }
        let Some(pdf) = crate::storage::prepare_import(
            self,
            pdf,
            sheets.iter().map(|s| s.placement),
            sheets.len(),
        ) else {
            return false;
        };
        let mut pages = Vec::with_capacity(sheets.len());
        for sheet in sheets {
            if !sheet.size.dimensions().into_iter().all(|n| n <= 1e30) {
                return false;
            }
            let Some(bg) = pdf
                .source(sheet.page)
                .and_then(|src| Object::new(src, sheet.placement))
            else {
                return false;
            };
            let mut page = PageContent::default();
            page.media.background = Some(Box::new(bg));
            pages.push((sheet.size, page));
        }
        self.change_pages(PageEdit::Insert(at, pages))
    }
}
