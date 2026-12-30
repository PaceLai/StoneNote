use hayro::{
    RenderCache,
    hayro_interpret::{
        InterpreterSettings,
        font::{FontData, FontQuery},
        hayro_cmap::CidFamily,
        util::TransformExt,
    },
    hayro_syntax::page::Page,
    kurbo::Affine,
    vello_cpu::{Pixmap, RenderContext, Resources, TargetInit, color::palette::css::WHITE},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub const TILE: usize = 512;
pub const EDGE: usize = 2048;

// Test the same missing-font document with and without an explicit substitute.
pub fn settings() -> std::io::Result<InterpreterSettings> {
    let mut settings = InterpreterSettings::default();
    let substitute: Option<FontData> =
        if let Some(path) = std::env::var_os("STONENOTE_BENCH_ZH_FONT") {
            Some(Arc::new(std::fs::read(path)?))
        } else {
            None
        };
    let default = settings.font_resolver;
    settings.font_resolver = Arc::new(move |query| {
        if let FontQuery::Fallback(f) = query
            && f.character_collection
                .as_ref()
                .is_some_and(|cc| matches!(cc.family, CidFamily::AdobeGB1 | CidFamily::AdobeCNS1))
        {
            eprintln!("Chinese CID fallback, custom_font={}", substitute.is_some());
            if let Some(font) = &substitute {
                return Some((font.clone(), 0));
            }
        }
        default(query)
    });
    Ok(settings)
}

// One owner, one PDF. Hayro cache keys are document-local.
pub struct Raster<'a> {
    page: &'a Page<'a>,
    base: Affine,
    size: [usize; 2],
    cache: RenderCache<'a>,
    settings: InterpreterSettings,
    warnings: Arc<AtomicUsize>,
}

impl<'a> Raster<'a> {
    pub fn new(page: &'a Page<'a>, settings: InterpreterSettings) -> Self {
        let (w, h) = page.render_dimensions();
        let [w, h] = [w as f64, h as f64];
        assert!(
            w.is_finite() && h.is_finite() && w > 0. && h > 0.,
            "invalid page dimensions"
        );
        let scale = EDGE as f64 / w.max(h);
        let warnings = Arc::new(AtomicUsize::new(0));
        let sink = warnings.clone();
        Self {
            page,
            base: Affine::scale(scale) * page.initial_transform(true).to_kurbo(),
            size: [w, h].map(|v| (v * scale).ceil().clamp(1., EDGE as f64) as usize),
            cache: RenderCache::new(),
            settings: InterpreterSettings {
                warning_sink: Arc::new(move |w| {
                    if sink.fetch_add(1, Ordering::Relaxed) < 4 {
                        eprintln!("Hayro: {w:?}");
                    }
                }),
                ..settings
            },
            warnings,
        }
    }
    pub fn warnings(&self) -> usize {
        self.warnings.load(Ordering::Relaxed)
    }
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    // Integer translations keep all tiles on the same pixel grid. CropBox and
    // page rotation are already included in the page's initial transform.
    pub fn region(
        &self,
        zoom: usize,
        [x, y]: [usize; 2],
        [w, h]: [usize; 2],
        pad: usize,
    ) -> Pixmap {
        let width = w + 2 * pad;
        let height = h + 2 * pad;
        assert!(width <= EDGE + 4 && height <= EDGE + 4);
        let mut ctx = RenderContext::new(width as u16, height as u16);
        let matrix = Affine::translate((pad as f64 - x as f64, pad as f64 - y as f64))
            * Affine::scale(zoom as f64)
            * self.base;
        hayro::render_into(
            self.page,
            &self.cache,
            &self.settings,
            &Default::default(),
            &mut ctx,
            matrix,
        );
        ctx.flush();
        let mut pm = Pixmap::new(ctx.width(), ctx.height());
        ctx.render_with(
            &mut pm,
            &mut Resources::default(),
            hayro::vello_cpu::RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        pm
    }

    pub fn draw(&self, step: usize, out: &mut [u8]) {
        let [width, height] = self.size;
        let pad = if step == EDGE { 0 } else { 2 };
        for y in (0..height).step_by(step) {
            for x in (0..width).step_by(step) {
                let w = step.min(width - x);
                let h = step.min(height - y);
                let pm = self.region(1, [x, y], [w, h], pad);
                let bytes = pm.data_as_u8_slice();
                for row in 0..h {
                    let a = ((row + pad) * (w + 2 * pad) + pad) * 4;
                    let b = ((row + y) * width + x) * 4;
                    out[b..b + w * 4].copy_from_slice(&bytes[a..a + w * 4]);
                }
            }
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Diff {
    pub max: u8,
    pub changed: usize,
    pub over_one: usize,
    pub seam_over_one: usize,
}
pub fn compare(reference: &[u8], candidate: &[u8], [w, h]: [usize; 2], step: usize) -> Diff {
    assert_eq!(reference.len(), w * h * 4);
    assert_eq!(reference.len(), candidate.len());
    let mut diff = Diff::default();
    for (i, (a, b)) in reference
        .as_chunks::<4>()
        .0
        .iter()
        .zip(candidate.as_chunks::<4>().0)
        .enumerate()
    {
        let delta = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        diff.max = diff.max.max(delta);
        diff.changed += usize::from(delta > 0);
        if delta > 1 {
            diff.over_one += 1;
            let near = |p: usize, len: usize| {
                (p >= step && p % step < 2) || (p % step >= step - 2 && (p / step + 1) * step < len)
            };
            diff.seam_over_one += usize::from(near(i % w, w) || near(i / w, h));
        }
    }
    diff
}
