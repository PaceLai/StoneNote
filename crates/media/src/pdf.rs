use super::{Error, Limits, Raster, fonts};
use hayro::{
    RenderCache,
    hayro_interpret::util::TransformExt,
    hayro_syntax::Pdf,
    kurbo::Affine,
    vello_cpu::{
        Pixmap, RenderContext, Resources, TargetInit, color::palette::css::WHITE,
        peniko::ImageAlphaType,
    },
};
use std::sync::Arc;
use stonenote_core::media::{Resource, Source};

// Hayro owns its input. Share the document attachment without copying its bytes.
struct Original(Arc<Resource>);
impl AsRef<[u8]> for Original {
    fn as_ref(&self) -> &[u8] {
        self.0.bytes()
    }
}

pub(super) fn decode(
    source: &Source,
    pages: u32,
    scale: f64,
    limits: Limits,
) -> Result<Raster, Error> {
    if !scale.is_finite() || scale <= 0. {
        return Err(Error::Invalid);
    }
    let pdf = open(source, pages)?;
    let extent = extent(&pdf, source)?;
    let size = extent.map(|n| (n * scale).ceil() as u32);
    limits.check(size)?;
    let renderer = Renderer::new(&pdf);
    Ok(Raster {
        key: source.into(),
        extent,
        size,
        rgba: renderer.region(source, size, [0, 0], size)?,
    })
}

pub(super) fn open(source: &Source, pages: u32) -> Result<Pdf, Error> {
    let original = source.resource();
    if !original.bytes().starts_with(b"%PDF-") {
        return Err(Error::Unsupported);
    }
    let pdf = Pdf::new(Arc::new(Original(original.clone()))).map_err(|_| Error::Invalid)?;
    if pdf.pages().len() != pages as usize {
        return Err(Error::PageCount);
    }
    Ok(pdf)
}

pub(super) fn extent(pdf: &Pdf, source: &Source) -> Result<[f64; 2], Error> {
    page_extent(pdf, source.page())
}

pub(super) fn page_extent(pdf: &Pdf, index: u32) -> Result<[f64; 2], Error> {
    let page = pdf.pages().get(index as usize).ok_or(Error::PageCount)?;
    let crop = page.intersected_crop_box();
    let unit = if page.raw().contains_key(b"UserUnit") {
        page.raw().get::<f32>(b"UserUnit").ok_or(Error::Invalid)? as f64
    } else {
        1.
    };
    if !(unit > 0. && unit <= 75000. && crop.width() > 0. && crop.height() > 0.) {
        return Err(Error::Invalid);
    }
    // Hayro already applies CropBox, /Rotate and the Y inversion. UserUnit
    // changes the physical extent, never the stored placement or the PDF.
    let (w, h) = page.render_dimensions();
    let base = [f64::from(w), f64::from(h)];
    let extent = base.map(|n| n * unit * (96. / 72.));
    if !extent.iter().all(|v| v.is_finite() && *v > 0.) {
        return Err(Error::Invalid);
    }
    Ok(extent)
}

// Both the parser and its borrowing, non-Send caches stay on one worker.
pub(super) struct Renderer<'a> {
    pdf: &'a Pdf,
    cache: RenderCache<'a>,
    settings: hayro::hayro_interpret::InterpreterSettings,
}
impl<'a> Renderer<'a> {
    pub fn new(pdf: &'a Pdf) -> Self {
        Self {
            pdf,
            cache: RenderCache::new(),
            settings: fonts::settings(),
        }
    }
    pub fn region(
        &self,
        source: &Source,
        full: [u32; 2],
        [x, y]: [u32; 2],
        size: [u32; 2],
    ) -> Result<Vec<u8>, Error> {
        let page = self
            .pdf
            .pages()
            .get(source.page() as usize)
            .ok_or(Error::PageCount)?;
        let (w, h) = page.render_dimensions();
        let [width, height] = size.map(|n| n as u16);
        let mut ctx = RenderContext::new(width, height);
        // Map the exact source edges to the rounded texture edges, even when
        // the two dimensions have different fractional remainders.
        let transform = Affine::translate((-(x as f64), -(y as f64)))
            * Affine::scale_non_uniform(full[0] as f64 / w as f64, full[1] as f64 / h as f64)
            * page.initial_transform(true).to_kurbo();
        hayro::render_into(
            page,
            &self.cache,
            &self.settings,
            &Default::default(),
            &mut ctx,
            transform,
        );
        ctx.flush();
        let mut pixels = Pixmap::new(width, height);
        ctx.render_with(
            &mut pixels,
            &mut Resources::default(),
            hayro::vello_cpu::RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        Ok(pixels.take_rgba8(ImageAlphaType::AlphaPremultiplied))
    }
}
