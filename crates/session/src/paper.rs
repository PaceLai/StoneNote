//! Fixed native panel exchange. Only the first 13 doubles belong to a local
//! template: pattern, three RGB24 colors, opacity, six mm fields, width, height.
//! The remaining slots report page number (0 = infinite), contrast and picker ID.
use crate::Session;
use stonenote_core::{
    BlendMode, Canvas, PageFit, PageSize, Point, StrokeStyle,
    paper::{Palette, PaperColors, PaperPattern::*, PaperPreset, PaperScope, PaperStyle},
};

pub type Fields = [f64; 16];

#[derive(Default)]
pub(super) struct Picker {
    pub default_page: Option<(PageSize, PaperStyle)>,
    target: Option<(u64, usize)>,
    serial: u32,
    pub(super) initialized: bool,
}
impl Picker {
    pub fn open(&self) -> bool {
        self.target.is_some()
    }
}

fn colors(v: &mut Fields, c: PaperColors) {
    for (slot, [r, g, b]) in v[1..4].iter_mut().zip([c.background, c.primary, c.accent]) {
        *slot = u32::from_be_bytes([0, r, g, b]) as f64;
    }
    v[4] = c.opacity.into();
}
fn encode(v: &mut Fields, style: PaperStyle) {
    colors(v, style.colors);
    v[5] = style.spacing_mm.into();
    v[6] = style.mark_mm.into();
    v[7..11].fill(0.);
    v[0] = match style.pattern {
        Blank => 0.,
        Ruled => 1.,
        Grid => 2.,
        Dotted => 3.,
        ChineseLetter {
            margin_mm,
            header_mm,
        } => {
            v[7] = margin_mm.into();
            v[8] = header_mm.into();
            4.
        }
        AmericanRuled { margin_mm } => {
            v[7] = margin_mm.into();
            5.
        }
        Cornell {
            margin_mm,
            header_mm,
            cue_mm,
            summary_mm,
        } => {
            v[7..11].copy_from_slice(&[margin_mm, header_mm, cue_mm, summary_mm].map(f64::from));
            6.
        }
    };
}
fn decode(v: &Fields, paged: bool) -> Option<PaperStyle> {
    if v[..5]
        .iter()
        .any(|x| x.fract() != 0. || !(0.0..=16777215.).contains(x))
        || v[4] > 255.
    {
        return None;
    }
    let rgb = |i: usize| {
        let [_, r, g, b] = (v[i] as u32).to_be_bytes();
        [r, g, b]
    };
    let [
        spacing_mm,
        mark_mm,
        margin_mm,
        header_mm,
        cue_mm,
        summary_mm,
    ] = std::array::from_fn(|i| v[5 + i] as f32);
    let style = PaperStyle {
        pattern: match v[0] as i32 {
            0 => Blank,
            1 => Ruled,
            2 => Grid,
            3 => Dotted,
            4 => ChineseLetter {
                margin_mm,
                header_mm,
            },
            5 => AmericanRuled { margin_mm },
            6 => Cornell {
                margin_mm,
                header_mm,
                cue_mm,
                summary_mm,
            },
            _ => return None,
        },
        colors: PaperColors {
            background: rgb(1),
            primary: rgb(2),
            accent: rgb(3),
            opacity: v[4] as u8,
        },
        spacing_mm,
        mark_mm,
    };
    style.valid_for(paged).then_some(style)
}

// Contrast of a fully covered stroke, including highlighter multiply and opacity.
fn contrast(pen: StrokeStyle, bg: [u8; 3]) -> f64 {
    let lum = |rgb: [f64; 3]| {
        let [r, g, b] = rgb.map(|x| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let bg = bg.map(|x| x as f64 / 255.);
    let ink = std::array::from_fn(|i| {
        let mut c = pen.rgb[i] as f64 / 255.;
        if pen.blend == BlendMode::Multiply {
            c *= bg[i];
        }
        bg[i] + (c - bg[i]) * pen.opacity as f64 / 255.
    });
    let ratio = lum(ink) / lum(bg);
    if lum(bg) < 0.3 {
        ratio.max(1. / ratio)
    } else {
        21.
    }
}

impl Session {
    pub(super) fn close_paper(&mut self) {
        if self.paper.target.take().is_some() {
            self.current.canvas.preview_paper(None);
            self.request_redraw();
        }
    }

    /// 0 open, 1 preview, 2 apply, 3 cancel, 4 insert after, 5 initial canvas,
    /// 6 paged default, 7 reset paged default, 10..17 presets, 20..31 palettes.
    pub fn paper_panel(
        &mut self,
        op: i32,
        scope: i32,
        v: &mut Fields,
        time: u64,
        extent: Point,
    ) -> bool {
        let paged = self.canvas().layout().is_paged();
        let layout = self.canvas().layout().id();
        match op {
            0 => {
                if self.paper.open()
                    || self.active_pointer.is_some()
                    || self.transforming()
                    || self.canvas().has_contact()
                {
                    return false;
                }
                self.deselect();
                let mut index = 0;
                v.fill(0.);
                if let Some((i, size)) = self.canvas().current_page(extent.map(|x| x * 0.5)) {
                    index = i;
                    // Round only conversion noise at the inclusive 1 and 10000 mm bounds.
                    v[11..13].copy_from_slice(&size.mm().map(|mm| {
                        if (mm - mm.round()).abs() < 1e-9 {
                            mm.round()
                        } else {
                            mm
                        }
                    }));
                    v[13] = (i + 1) as f64;
                }
                encode(v, self.canvas().paper_style(index).unwrap());
                self.paper.serial = self.paper.serial.wrapping_add(1);
                v[15] = self.paper.serial as f64;
                self.paper.target = Some((layout, index));
                self.request_redraw();
                return true;
            }
            5 => {
                // Called once on the editing thread before input or recovery.
                if self.paper.initialized
                    || paged
                    || self.other.is_some()
                    || self.canvas().has_contact()
                    || self.canvas().is_modified()
                    || self.canvas().can_undo()
                    || self.canvas().can_redo()
                    || self.paper.open()
                {
                    return false;
                }
                let Some(style) = decode(v, false) else {
                    return false;
                };
                self.paper.initialized = true;
                let mut c = Canvas::from_paper(None, style).unwrap();
                c.set_input_clock(self.clock);
                self.current = crate::Document::new(c);
                self.request_redraw();
                return true;
            }
            6 => {
                let (Some(size), Some(style)) =
                    (PageSize::from_mm([v[11], v[12]]), decode(v, true))
                else {
                    return false;
                };
                self.paper.default_page = Some((size, style));
                return true;
            }
            7 => {
                self.paper.default_page = None;
                return true;
            }
            10..=17 => {
                encode(v, PaperPreset::ALL[(op - 10) as usize].style());
                return true;
            }
            20..=31 => {
                colors(v, Palette::ALL[(op - 20) as usize].colors());
                return true;
            }
            _ => {}
        }
        let Some((id, page)) = self.paper.target else {
            return false;
        };
        if v[15] != self.paper.serial as f64 {
            return false;
        }
        if op == 3 || id != layout {
            self.close_paper();
            return op == 3;
        }
        let Some(style) = decode(v, paged) else {
            return false;
        };
        use PaperScope::*;
        let scope = match scope {
            0 => Page(page),
            1 if paged => AllOrdinary,
            2 if paged => NewPages,
            3 if paged => AllAndNew,
            _ => return false,
        };
        if op == 1 {
            let visible = match scope {
                AllOrdinary | AllAndNew => AllOrdinary,
                _ => Page(page),
            };
            self.current.canvas.preview_paper(Some((visible, style)));
            v[14] = contrast(self.canvas().pen_style(), style.colors.background);
            self.request_redraw();
            return true;
        }
        if self.active_pointer.is_some() || self.canvas().has_contact() || self.transforming() {
            return false;
        }
        if op == 4 && paged {
            let Some(size) = PageSize::from_mm([v[11], v[12]]) else {
                return false;
            };
            if !self
                .current
                .canvas
                .insert_styled_page(page + 1, size, style)
            {
                return false;
            }
            self.current
                .canvas
                .show_page(time, extent, page + 1, PageFit::KeepZoom);
            self.anchor = None;
        } else if op == 2 {
            let Some(target) = self.paper_target(scope) else {
                return false;
            };
            self.close_paper();
            // Applying unchanged values is a successful dismissal.
            self.set_paper_style(target, style);
            return true;
        } else {
            return false;
        }
        self.close_paper();
        true
    }
}
