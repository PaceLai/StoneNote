use stonenote_core::{
    Canvas, Element, PageSize,
    media::{Kind, PdfSheet, Resource},
    paper::{Palette, PaperPattern, PaperPreset as Preset, PaperScope::*, PaperStyle},
};

fn encode(c: &mut Canvas) -> Vec<u8> {
    c.snapshot().unwrap().encode().unwrap()
}

#[test]
fn every_preset_and_palette_round_trips_as_concrete_parameters() {
    let mut c = Canvas::paged(&[PageSize::A4; 8]).unwrap();
    assert_eq!(Preset::ALL.len(), 8);
    assert_eq!(Palette::ALL.len(), 12);
    for &palette in Palette::ALL {
        let styles: Vec<_> = Preset::ALL
            .iter()
            .map(|preset| PaperStyle {
                colors: palette.colors(),
                ..preset.style()
            })
            .collect();
        for (i, &style) in styles.iter().enumerate() {
            c.set_paper_style(Page(i), style);
        }
        let bytes = encode(&mut c);
        let mut reopened = Canvas::decode(&bytes).unwrap();
        assert!(!reopened.is_modified() && !reopened.can_undo());
        for (i, &style) in styles.iter().enumerate() {
            assert_eq!(reopened.paper_style(i), Some(style));
        }
        assert_eq!(encode(&mut reopened), bytes);
    }
    assert_eq!(Preset::WideRuled.style().spacing_mm, 9.);
    assert_eq!(Preset::NarrowRuled.style().spacing_mm, 6.);
}

#[test]
fn batch_skips_pdf_backgrounds_and_undo_restores_distinct_styles_and_save_point() {
    let mut c = Canvas::paged(&[PageSize::A4; 2]).unwrap();
    let letter = Preset::ChineseLetter.style();
    let grid = Preset::Grid.style();
    assert!(c.set_paper_style(NewPages, letter));
    assert!(c.set_paper_style(Page(0), letter));
    let pdf = Resource::new(Kind::Pdf { pages: 1 }, vec![42]).unwrap();
    assert!(c.insert_pdf(
        1,
        &pdf,
        &[PdfSheet {
            page: 0,
            size: PageSize::A4,
            placement: Default::default()
        }]
    ));
    c.insert_object(2, pdf.source(0).unwrap(), Default::default())
        .unwrap();
    let snapshot = c.snapshot().unwrap();
    c.mark_saved(snapshot.point());
    let layout = c.layout().id();
    let rev = c.edit_revision();
    assert!(c.set_paper_style(AllOrdinary, grid));
    assert_eq!(c.edit_revision(), rev + 1);
    assert_eq!(c.layout().id(), layout);
    assert_eq!(c.paper_style(0), Some(grid));
    assert_eq!(c.paper_style(1), Some(PaperStyle::default()));
    assert_eq!(c.paper_style(2), Some(grid));
    assert_eq!(c.new_page_style(), Some(letter));
    assert!(c.is_modified() && c.undo() && !c.is_modified());
    assert_eq!(encode(&mut c), snapshot.encode().unwrap());
    assert!(!c.set_paper_style(Page(0), letter));
    assert!(c.redo());
    assert!(!c.set_paper_style(AllOrdinary, grid));
    assert!(c.undo() && !c.is_modified());
    assert!(c.set_paper_style(AllAndNew, grid));
    assert_eq!(c.new_page_style(), Some(grid));
    assert_eq!(c.paper_style(1), Some(PaperStyle::default()));
    assert_eq!(c.paper_style(2), Some(grid));
    assert!(c.undo() && !c.is_modified());
    assert_eq!(encode(&mut c), snapshot.encode().unwrap());
    assert!(c.redo() && !c.set_paper_style(AllAndNew, grid));
    assert!(c.insert_page(3, PageSize::A4));
    assert_eq!(c.paper_style(3), Some(grid));
}

#[test]
fn default_is_document_local_undoable_and_survives_reopening() {
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let mut style = Preset::Cornell.style();
    style.mark_mm = 0.357;
    style.spacing_mm = 8.75;
    style.colors.primary = [1, 2, 3];
    style.colors.accent = [4, 5, 6];
    style.colors.opacity = 0;
    assert!(c.set_paper_style(NewPages, style));
    assert!(c.undo() && !c.is_modified());
    assert_eq!(c.new_page_style(), Some(PaperStyle::default()));
    assert!(c.redo());
    let mut c = Canvas::decode(&encode(&mut c)).unwrap();
    assert_eq!(c.new_page_style(), Some(style));
    assert_eq!(c.paper_style(0), Some(PaperStyle::default()));
    assert!(c.insert_page(1, PageSize::A4));
    assert!(c.move_page(1, 0));
    assert!(c.resize_page(0, PageSize::from_mm([10., 12.]).unwrap()));
    assert_eq!(c.paper_style(0), Some(style));
    assert!(c.remove_page(0));
    assert_eq!(c.paper_style(0), Some(PaperStyle::default()));
    assert!(c.undo() && c.undo() && c.undo());
    assert_eq!(c.paper_style(1), Some(style));
    assert!(c.undo() && !c.is_modified() && c.redo());
    assert_eq!(c.paper_style(1), Some(style));
}

#[test]
fn infinite_canvas_rejects_bounded_patterns_and_keeps_ink_independent() {
    let mut c = Canvas::default();
    let dots = Preset::Dotted.style();
    assert_eq!(c.new_page_style(), None);
    assert!(!c.set_paper_style(NewPages, dots));
    assert!(!c.set_paper_style(AllOrdinary, dots));
    for preset in [
        Preset::ChineseLetter,
        Preset::AmericanRuled,
        Preset::Cornell,
    ] {
        assert!(!c.set_paper_style(Page(0), preset.style()));
    }
    c.contact(1, 1, [12., 15.], Some(0.7), false);
    assert!(!c.set_paper_style(Page(0), dots));
    c.end(1);
    let id = c.strokes()[0].id();
    let samples = c.strokes()[0].samples().to_vec();
    assert!(c.set_paper_style(Page(0), dots));
    assert_eq!(c.strokes()[0].samples(), samples);
    assert_eq!(c.strokes()[0].id(), id);
    let fragment = c.copy_elements(0, &[Element::Ink(id)]).unwrap();
    assert_eq!(
        fragment.canvas().paper_style(0),
        Some(PaperStyle::default())
    );
    assert!(c.clear_at([50., 50.]));
    assert_eq!(c.stroke_count(), 0);
    assert_eq!(
        Canvas::decode(&encode(&mut c)).unwrap().paper_style(0),
        Some(dots)
    );
    assert!(c.undo() && c.undo());
    assert_eq!(c.paper_style(0), Some(PaperStyle::default()));
    assert_eq!(c.strokes()[0].samples(), samples);
}

#[test]
fn invalid_parameters_do_not_dirty_or_discard_redo() {
    let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
    let grid = Preset::Grid.style();
    assert!(c.set_paper_style(Page(0), grid) && c.undo());
    let revision = c.edit_revision();
    assert!(!c.set_paper_style(Page(1), grid));
    for bad in [
        PaperStyle {
            spacing_mm: f32::NAN,
            ..grid
        },
        PaperStyle {
            mark_mm: f32::INFINITY,
            ..grid
        },
        PaperStyle {
            mark_mm: grid.spacing_mm,
            ..grid
        },
        PaperStyle {
            pattern: PaperPattern::ChineseLetter {
                margin_mm: -1.,
                header_mm: 15.,
            },
            ..grid
        },
        PaperStyle {
            pattern: PaperPattern::Cornell {
                margin_mm: 3.,
                header_mm: 5.,
                cue_mm: 0.,
                summary_mm: 15.,
            },
            ..grid
        },
    ] {
        assert!(!c.set_paper_style(AllOrdinary, bad));
        assert!(!c.set_paper_style(NewPages, bad));
    }
    assert_eq!(c.edit_revision(), revision);
    assert!(!c.is_modified() && c.redo());
}

#[test]
fn v4_checks_paper_fields_even_with_a_valid_checksum() {
    let mut c = Canvas::default();
    assert!(c.set_paper_style(Page(0), Preset::Grid.style()));
    let data = encode(&mut c);
    let ink = 24 + u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let start = ink + 8 + 38;
    assert_eq!(data[start], 2);
    let end = data.len() - 4;
    for (offset, value) in [
        (0, 255),
        (0, 4),
        (11, 0),
        (15, f32::NAN.to_bits()),
        (19, 1f32.to_bits()),
    ] {
        let mut bad = data.clone();
        let at = start + offset;
        if offset == 0 {
            bad[at] = value as u8;
        } else {
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let crc = crc32fast::hash(&bad[ink..end]);
        bad[end..].copy_from_slice(&crc.to_le_bytes());
        assert!(Canvas::decode(&bad).is_err());
    }
}
