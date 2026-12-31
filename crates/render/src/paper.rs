//! One instance per visible sheet. Media repairs reuse the same physical
//! coordinates and GPU rows as the original pass, changing only the scissor.
use crate::plan::{Rect, Sheet, intersect};
use stonenote_core::{Canvas, paper::PaperPattern};
use wgpu::{Buffer, Color, Device, Queue, RenderPass, RenderPipeline};

type Row = [[f32; 4]; 6];
pub(super) const STRIDE: u64 = std::mem::size_of::<Row>() as u64;
const UNIT_PER_MM: f64 = 96. / 25.4;
const DESK: Color = Color {
    r: 0.89,
    g: 0.91,
    b: 0.92,
    a: 1.,
};

pub(super) struct Paper {
    buffer: Buffer,
    pub clear: Color,
    pub draw_on_rebuild: bool,
    #[cfg(test)]
    pub uploads: usize,
    #[cfg(test)]
    pub draws: usize,
}

impl Paper {
    pub fn new(device: &Device) -> Self {
        Self {
            buffer: crate::vertex_buffer(device, STRIDE * 4),
            clear: DESK,
            draw_on_rebuild: true,
            #[cfg(test)]
            uploads: 0,
            #[cfg(test)]
            draws: 0,
        }
    }

    pub fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        c: &Canvas,
        sheets: &[Sheet],
        dpi: f64,
    ) {
        let rows: Vec<_> = sheets.iter().map(|s| row(c, s, dpi)).collect();
        self.clear = DESK;
        self.draw_on_rebuild = true;
        if !c.layout().is_paged() {
            let [r, g, b, kind] = rows[0][0];
            self.clear = Color {
                r: r.into(),
                g: g.into(),
                b: b.into(),
                a: 1.,
            };
            // Solid infinite paper can clear directly in the first ink pass.
            // Its instance still serves later partial media repairs.
            self.draw_on_rebuild = kind != 0.;
        }
        crate::upload(device, queue, &mut self.buffer, bytemuck::cast_slice(&rows));
        #[cfg(test)]
        {
            self.uploads += rows.len();
        }
    }

    pub fn paint(
        &mut self,
        pass: &mut RenderPass<'_>,
        pipeline: &RenderPipeline,
        sheets: &[Sheet],
        damage: &[Rect],
    ) {
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        for (i, sheet) in sheets.iter().enumerate() {
            let mut draw = |[l, t, r, b]: Rect| {
                pass.set_scissor_rect(l, t, r - l, b - t);
                pass.draw(0..3, i as u32..i as u32 + 1);
                #[cfg(test)]
                {
                    self.draws += 1;
                }
            };
            if damage.is_empty() {
                draw(sheet.clip);
            } else {
                for &area in damage {
                    if let Some(clip) = intersect(sheet.clip, area) {
                        draw(clip);
                    }
                }
            }
        }
    }
}

fn row(c: &Canvas, sheet: &Sheet, dpi: f64) -> Row {
    use PaperPattern::*;
    let style = c.displayed_paper(sheet.page).unwrap();
    let colors = style.colors;
    let scale = sheet.view.zoom * dpi;
    let mm = |v: f32| f64::from(v) * UNIT_PER_MM;
    let period = mm(style.spacing_mm);
    let width = mm(style.mark_mm);
    let origin = sheet.view.origin;
    let size = c.layout().page(sheet.page).map(|p| p.size);
    let [w, h] = size.unwrap_or([0.; 2]);
    let x = |u: f64| ((u - origin[0]) * scale) as f32;
    let y = |v: f64| ((v - origin[1]) * scale) as f32;
    let mut bounds = [0., 0., x(w), y(h)];
    let mut details = [0.; 4];
    let mut start = 0.;
    let mut kind = match style.pattern {
        Blank => 0.,
        Ruled => {
            if size.is_some() {
                bounds[1] = y(period * 0.5);
            }
            1.
        }
        Grid => 2.,
        Dotted => {
            // Paged paper starts one interval in. Do not split a dot at
            // either paper edge. Infinite paper has no bounds.
            if size.is_some() {
                let radius = width * 0.5;
                bounds = [x(radius), y(radius), x(w - radius), y(h - radius)];
            } else {
                bounds = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];
            }
            3.
        }
        ChineseLetter {
            margin_mm,
            header_mm,
        } => {
            let m = mm(margin_mm);
            start = mm(header_mm);
            // Include the last whole rule when its center lands on the margin.
            let last = start + ((h - m - start) / period + 1e-9).floor() * period;
            bounds = [x(m), y(start), x(w - m), y(last + period * 0.5)];
            details[2] = (scale * (period * 0.15).min(mm(1.2))) as f32;
            4.
        }
        AmericanRuled { margin_mm } => {
            bounds[1] = y(period * 0.5);
            details[0] = x(mm(margin_mm));
            5.
        }
        Cornell {
            margin_mm,
            header_mm,
            cue_mm,
            summary_mm,
        } => {
            let m = mm(margin_mm);
            start = mm(header_mm);
            bounds = [x(m), y(start), x(w - m), y(h - m)];
            details[0] = x(m + mm(cue_mm));
            details[1] = y((h - m - mm(summary_mm)).max(start));
            6.
        }
    };
    // Reduce in f64 before conversion. Even far out on an infinite canvas,
    // the shader only adds a single period to the screen-space pixel center.
    let phase = |u: f64| ((u % period) * scale) as f32;
    let spacing = (period * scale) as f32;
    let t = ((spacing - 2.) / 3.).clamp(0., 1.);
    details[3] = t * t * (3. - 2. * t);
    if colors.opacity == 0 || (kind <= 3. && details[3] == 0.) {
        kind = 0.;
    }
    let rgb = |color: [u8; 3], extra| {
        let [r, g, b] = color.map(|v| f32::from(v) / 255.);
        [r, g, b, extra]
    };
    [
        rgb(colors.background, kind),
        rgb(colors.primary, f32::from(colors.opacity) / 255.),
        rgb(colors.accent, (width * scale) as f32),
        [
            phase(origin[0]),
            phase(origin[1] - start),
            spacing,
            1. / spacing,
        ],
        bounds,
        details,
    ]
}
