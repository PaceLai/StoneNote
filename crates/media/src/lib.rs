//! CPU-only decoding of immutable document originals.
//! These synchronous operations belong on a worker, never in Scene::render.
mod export;
mod fonts;
pub use export::{export_png, measure};
mod import;
pub use import::{read_image, read_import};
mod pdf;
pub mod tiles;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::io::Cursor;
use stonenote_core::{
    Point,
    media::{Kind, ResourceId, Source},
};

/// Include the declaration so a valid cache entry cannot mask a bad page count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceKey(ResourceId, Kind, u32);
impl SourceKey {
    pub fn kind(self) -> Kind {
        self.1
    }
}
impl From<&Source> for SourceKey {
    fn from(s: &Source) -> Self {
        Self(s.resource().id(), s.resource().kind(), s.page())
    }
}

/// Per whole-page decode, independent of the document's storage limit.
/// Does not bound Hayro's internal allocations for page objects or fonts.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub input_bytes: usize,
    pub raster_bytes: u64,
    pub max_side: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            input_bytes: 128 << 20,
            raster_bytes: 64 << 20,
            max_side: 8192,
        }
    }
}
impl Limits {
    fn check(self, [w, h]: [u32; 2]) -> Result<(), Error> {
        if w == 0 || h == 0 {
            return Err(Error::Invalid);
        }
        if w.max(h) > self.max_side.min(8192) || u64::from(w) * u64::from(h) > self.raster_bytes / 4
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Invalid,
    PageCount,
    Limit,
}

/// Top-left origin, positive Y down. Source units are oriented image pixels
/// or 96 units/inch on the rotated, cropped PDF page. Independent of resolution.
pub struct Raster {
    key: SourceKey,
    extent: Point,
    size: [u32; 2],
    rgba: Vec<u8>,
}
impl Raster {
    pub fn key(&self) -> SourceKey {
        self.key
    }
    pub fn extent(&self) -> Point {
        self.extent
    }
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
    /// Premultiplied RGBA8 for interpolation and source-over blending.
    pub fn pixels(&self) -> &[u8] {
        &self.rgba
    }
}

/// Reference path for a complete source. Images retain native resolution.
/// For PDF, scale is physical pixels per source unit.
pub fn decode(source: &Source, pdf_scale: f64, limits: Limits) -> Result<Raster, Error> {
    let bytes = source.resource().bytes();
    if bytes.len() > limits.input_bytes {
        return Err(Error::Limit);
    }
    let key = source.into();
    match source.resource().kind() {
        Kind::Image => decode_image(key, bytes, limits),
        Kind::Pdf { pages } => pdf::decode(source, pages, pdf_scale, limits),
    }
}

fn image_error(e: image::ImageError) -> Error {
    match e {
        image::ImageError::Limits(_) => Error::Limit,
        _ => Error::Invalid,
    }
}

fn image_decoder(bytes: &[u8], limits: Limits) -> Result<impl ImageDecoder + '_, Error> {
    let format = image::guess_format(bytes).map_err(|_| Error::Unsupported)?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err(Error::Unsupported);
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut budget = image::Limits::default();
    budget.max_image_width = Some(limits.max_side);
    budget.max_image_height = Some(limits.max_side);
    budget.max_alloc = Some(limits.raster_bytes);
    reader.limits(budget);
    let decoder = reader.into_decoder().map_err(image_error)?;
    limits.check(decoder.dimensions().into())?;
    if decoder.total_bytes() > limits.raster_bytes {
        return Err(Error::Limit);
    }
    Ok(decoder)
}

// Read the header and EXIF only. Import still validates the entire image.
fn image_extent(bytes: &[u8], limits: Limits) -> Result<Point, Error> {
    use image::metadata::Orientation::*;
    let mut decoder = image_decoder(bytes, limits)?;
    let (w, h) = decoder.dimensions();
    let oriented = match decoder.orientation().map_err(image_error)? {
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH => [h, w],
        _ => [w, h],
    };
    Ok(oriented.map(f64::from))
}

fn decode_image(key: SourceKey, bytes: &[u8], limits: Limits) -> Result<Raster, Error> {
    let mut decoder = image_decoder(bytes, limits)?;
    let orientation = decoder.orientation().map_err(image_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    image.apply_orientation(orientation);
    let size = [image.width(), image.height()];
    let mut rgba = image.into_rgba8().into_raw();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    Ok(Raster {
        key,
        extent: size.map(f64::from),
        size,
        rgba,
    })
}
