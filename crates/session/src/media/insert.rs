use crate::Session;
use stonenote_core::{
    PageFit, PageSize, Point,
    media::{Import, PdfSheet, Placement},
};

/// Layout and target page are captured before opening the system picker.
/// Source ranges use the one-based numbers shown in the import dialog.
pub struct Insertion<'a> {
    pub layout: u64,
    pub page: usize,
    pub pages: &'a str,
    /// None = free object, Some(false/true) = background before/after page.
    pub after: Option<bool>,
}

const INVALID: &str = "请输入有效的 PDF 页码，例如 3,1-2。每次最多插入 10000 页。";
const FAILED: &str = "无法插入，请检查文档大小和页面尺寸。";

fn numbers(text: &str, count: u32) -> Result<Vec<u32>, &'static str> {
    let number = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|v| (1..=count).contains(v))
            .ok_or(INVALID)
    };
    let mut result = Vec::new();
    for range in text.split([',', '，']) {
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        let (a, b) = (number(a)?, number(b)?);
        if b < a || b - a >= 10000 - result.len() as u32 {
            return Err(INVALID);
        }
        result.extend(a - 1..b);
    }
    Ok(result)
}

impl Session {
    pub fn import_media(
        &mut self,
        file: &Import,
        request: Insertion<'_>,
        time: u64,
        extent: Point,
    ) -> Result<(), &'static str> {
        let target = self
            .media_target(request.page)
            .filter(|t| t.layout == request.layout)
            .ok_or("目标文档或页面已改变，请重新选择插入位置。")?;
        if !self.accepts_media(target) || self.active_pointer.is_some() {
            return Err("请先结束书写或拖动，再插入。");
        }
        let pdf = file.pdf_pages();
        let pages = if pdf == 0 {
            vec![0]
        } else {
            numbers(request.pages, pdf)?
        };
        let size = |page: u32| {
            file.extents
                .get(page as usize)
                .copied()
                .and_then(PageSize::new)
                .ok_or(FAILED)
        };
        if let Some(after) = request.after {
            if pdf == 0 || !self.canvas().layout().is_paged() {
                return Err("只有分页文档能插入 PDF 背景页。");
            }
            let sheets = pages
                .into_iter()
                .map(|page| {
                    Ok(PdfSheet {
                        page,
                        size: size(page)?,
                        placement: Placement::default(),
                    })
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            return self
                .insert_pdf(target, after, &file.original, &sheets, time, extent)
                .then_some(())
                .ok_or(FAILED);
        }
        if pages.len() != 1 {
            return Err("自由对象只接受一个 PDF 页码。");
        }
        let source = file.original.source(pages[0]).ok_or(FAILED)?;
        let dimensions = size(pages[0])?.dimensions();
        let c = self.canvas();
        let paper = c.layout().page(target.page);
        let view = paper.map_or(c.view, |r| r.local_view(c.view));
        let mut lo = view.origin;
        let mut hi = view.world(extent);
        let mut reposition = false;
        if let Some(rect) = paper {
            for i in 0..2 {
                lo[i] = lo[i].max(0.);
                hi[i] = hi[i].min(rect.size[i]);
            }
            if (0..2).any(|i| hi[i] <= lo[i]) {
                lo = [0.; 2];
                hi = rect.size;
                reposition = true;
            }
        }
        let scale = (0..2)
            .map(|i| 0.75 * (hi[i] - lo[i]) / dimensions[i])
            .fold(1., f64::min);
        let placement = Placement {
            origin: std::array::from_fn(|i| lo[i] + (hi[i] - lo[i] - dimensions[i] * scale) * 0.5),
            x_axis: [scale, 0.],
            y_axis: [0., scale],
            crop: None,
        };
        let id = self
            .insert_object(target, source, placement)
            .ok_or(FAILED)?;
        if reposition {
            self.current
                .canvas
                .show_page(time, extent, target.page, PageFit::Whole);
        }
        self.set_selecting(true);
        self.select_object(target.page, id, dimensions);
        Ok(())
    }
}
