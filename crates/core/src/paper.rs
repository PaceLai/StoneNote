//! Paper belongs to the writing surface. Presets are constructors only:
//! editing a palette later must never change an existing notebook.
use crate::{Canvas, document::PageContent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaperColors {
    pub background: [u8; 3],
    pub primary: [u8; 3],
    pub accent: [u8; 3],
    /// Linear coverage of the printed marks (0..=255). Paper is opaque.
    pub opacity: u8,
}

const fn rgb(hex: u32) -> [u8; 3] {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    BlueRed,
    Graphite,
    Vermilion,
    Sepia,
    Sage,
    Mist,
    Rose,
    Lavender,
    Sand,
    Charcoal,
    Midnight,
    Black,
}

impl Palette {
    pub const ALL: &'static [Self] = &[
        Self::BlueRed,
        Self::Graphite,
        Self::Vermilion,
        Self::Sepia,
        Self::Sage,
        Self::Mist,
        Self::Rose,
        Self::Lavender,
        Self::Sand,
        Self::Charcoal,
        Self::Midnight,
        Self::Black,
    ];

    pub const fn colors(self) -> PaperColors {
        let (background, primary, accent, opacity) = match self {
            Self::BlueRed => (0xffffff, 0x557ba3, 0xcd4856, 106),
            Self::Graphite => (0xffffff, 0x677480, 0x34495e, 95),
            Self::Vermilion => (0xfffaeb, 0xc64239, 0xa92426, 122),
            Self::Sepia => (0xfffaeb, 0x946b43, 0x864632, 101),
            Self::Sage => (0xe7f3e9, 0x43826b, 0x265e54, 108),
            Self::Mist => (0xeaf4fc, 0x507bab, 0x455395, 108),
            Self::Rose => (0xffeff0, 0xad6679, 0x884669, 101),
            Self::Lavender => (0xf4effc, 0x7967a5, 0x574489, 103),
            Self::Sand => (0xf4e5cd, 0x996e4b, 0x794439, 107),
            Self::Charcoal => (0x252930, 0xb9c4d2, 0xffbc94, 85),
            Self::Midnight => (0x132438, 0x93bbda, 0x86e0cd, 91),
            Self::Black => (0x000000, 0xffffff, 0x96bcff, 68),
        };
        PaperColors {
            background: rgb(background),
            primary: rgb(primary),
            accent: rgb(accent),
            opacity,
        }
    }
}

/// Dimensions are in millimetres. Bounded patterns keep their original
/// measurements when paper is resized. Clip them to the available sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaperPattern {
    Blank,
    Ruled,
    Grid,
    Dotted,
    ChineseLetter {
        margin_mm: f32,
        header_mm: f32,
    },
    AmericanRuled {
        margin_mm: f32,
    },
    Cornell {
        margin_mm: f32,
        header_mm: f32,
        cue_mm: f32,
        summary_mm: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperStyle {
    pub pattern: PaperPattern,
    pub colors: PaperColors,
    pub spacing_mm: f32,
    /// Line thickness, or dot diameter for dotted paper.
    pub mark_mm: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperPreset {
    Blank,
    ChineseLetter,
    AmericanRuled,
    WideRuled,
    NarrowRuled,
    Grid,
    Dotted,
    Cornell,
}

impl PaperPreset {
    pub const ALL: &'static [Self] = &[
        Self::Blank,
        Self::ChineseLetter,
        Self::AmericanRuled,
        Self::WideRuled,
        Self::NarrowRuled,
        Self::Grid,
        Self::Dotted,
        Self::Cornell,
    ];

    pub const fn style(self) -> PaperStyle {
        use PaperPattern as P;
        let (pattern, spacing_mm, mark_mm, palette) = match self {
            Self::Blank => (P::Blank, 8., 0.2, Palette::Graphite),
            Self::ChineseLetter => (
                P::ChineseLetter {
                    margin_mm: 12.,
                    header_mm: 20.,
                },
                8.,
                0.22,
                Palette::Vermilion,
            ),
            Self::AmericanRuled => (
                P::AmericanRuled { margin_mm: 30. },
                8.,
                0.2,
                Palette::BlueRed,
            ),
            Self::WideRuled => (P::Ruled, 9., 0.2, Palette::BlueRed),
            Self::NarrowRuled => (P::Ruled, 6., 0.2, Palette::BlueRed),
            Self::Grid => (P::Grid, 5., 0.18, Palette::Graphite),
            Self::Dotted => (P::Dotted, 5., 0.65, Palette::Graphite),
            Self::Cornell => (
                P::Cornell {
                    margin_mm: 10.,
                    header_mm: 22.,
                    cue_mm: 55.,
                    summary_mm: 45.,
                },
                8.,
                0.2,
                Palette::Mist,
            ),
        };
        PaperStyle {
            pattern,
            colors: palette.colors(),
            spacing_mm,
            mark_mm,
        }
    }
}

impl Default for PaperStyle {
    fn default() -> Self {
        PaperPreset::Blank.style()
    }
}

impl PaperStyle {
    pub fn valid_for(self, paged: bool) -> bool {
        use PaperPattern::*;
        if !(0.5..=1000.).contains(&self.spacing_mm)
            || !(0.01..=100.).contains(&self.mark_mm)
            || self.mark_mm >= self.spacing_mm
        {
            return false;
        }
        let margin = |v: f32| (0.0..=10000.).contains(&v);
        let section = |v: f32| (0.1..=10000.).contains(&v);
        match self.pattern {
            Blank | Ruled | Grid | Dotted => true,
            ChineseLetter {
                margin_mm,
                header_mm,
            } => paged && margin(margin_mm) && section(header_mm),
            AmericanRuled { margin_mm } => paged && section(margin_mm),
            Cornell {
                margin_mm,
                header_mm,
                cue_mm,
                summary_mm,
            } => {
                paged
                    && margin(margin_mm)
                    && [header_mm, cue_mm, summary_mm].into_iter().all(section)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperScope {
    /// Zero-based. An infinite canvas has a single surface at index 0.
    Page(usize),
    /// Existing sheets, excluding PDF backgrounds.
    AllOrdinary,
    /// Future non-PDF insertions in this document only.
    NewPages,
    AllAndNew,
}

pub(super) struct PaperEdit {
    pages: Vec<(usize, PaperStyle)>,
    default: Option<PaperStyle>,
}

impl PaperEdit {
    pub fn swap(&mut self, pages: &mut [PageContent], default: &mut PaperStyle) {
        if let Some(style) = &mut self.default {
            std::mem::swap(default, style);
        }
        for (index, style) in &mut self.pages {
            std::mem::swap(&mut pages[*index].paper, style);
        }
    }
}

impl Canvas {
    /// Application defaults apply only at construction. Keep the initial save point clean.
    pub fn from_paper(size: Option<crate::PageSize>, style: PaperStyle) -> Option<Self> {
        if !style.valid_for(size.is_some()) {
            return None;
        }
        let mut canvas = match size {
            Some(size) => Self::paged(&[size])?,
            None => Self::default(),
        };
        canvas.document.contents[0].paper = style;
        if size.is_some() {
            canvas.document.default_paper = style;
        }
        Some(canvas)
    }

    /// Display override only. Snapshots, journal and clipboard use the document.
    pub fn preview_paper(&mut self, draft: Option<(PaperScope, PaperStyle)>) {
        if draft.is_some_and(|(_, style)| !style.valid_for(self.layout().is_paged())) {
            return;
        }
        if self.paper_draft != draft {
            self.paper_draft = draft;
            self.paper_revision = self.paper_revision.wrapping_add(1);
        }
    }

    pub fn paper_revision(&self) -> u64 {
        self.paper_revision
    }

    pub fn displayed_paper(&self, index: usize) -> Option<PaperStyle> {
        let page = self.document.contents.get(index)?;
        if let Some((scope, style)) = self.paper_draft
            && (scope == PaperScope::Page(index)
                || (scope == PaperScope::AllOrdinary && page.media.background().is_none()))
        {
            return Some(style);
        }
        Some(page.paper)
    }

    pub fn paper_style(&self, index: usize) -> Option<PaperStyle> {
        Some(self.document.contents.get(index)?.paper)
    }

    pub fn new_page_style(&self) -> Option<PaperStyle> {
        self.layout()
            .is_paged()
            .then_some(self.document.default_paper)
    }

    pub fn set_paper_style(&mut self, scope: PaperScope, style: PaperStyle) -> bool {
        let paged = self.layout().is_paged();
        if self.has_contact() || !style.valid_for(paged) {
            return false;
        }
        let doc = &mut self.document;
        use PaperScope::*;
        let pages = match scope {
            Page(i) if doc.contents.get(i).is_some_and(|p| p.paper != style) => vec![(i, style)],
            AllOrdinary | AllAndNew if paged => doc
                .contents
                .iter()
                .enumerate()
                .filter(|(_, p)| p.media.background().is_none() && p.paper != style)
                .map(|(i, _)| (i, style))
                .collect(),
            NewPages if paged => Vec::new(),
            _ => return false,
        };
        let default =
            (matches!(scope, NewPages | AllAndNew) && doc.default_paper != style).then_some(style);
        if pages.is_empty() && default.is_none() {
            return false;
        }
        let mut edit = PaperEdit { pages, default };
        edit.swap(&mut doc.contents, &mut doc.default_paper);
        doc.history.paper_changed(edit);
        true
    }
}
