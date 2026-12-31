use super::*;
use stonenote_core::{
    PageSize, View,
    paper::{Palette, PaperColors, PaperPreset::*, PaperScope::Page, PaperStyle},
};

const MM: f64 = 96. / 25.4;
const BASE: [u8; 4] = [241, 233, 195, 255];
const LINE: [u8; 4] = [26, 74, 142, 255];
const ACCENT: [u8; 4] = [201, 46, 32, 255];

fn contrast(mut style: PaperStyle) -> PaperStyle {
    style.colors = PaperColors {
        background: BASE[..3].try_into().unwrap(),
        primary: LINE[..3].try_into().unwrap(),
        accent: ACCENT[..3].try_into().unwrap(),
        opacity: 255,
    };
    style.mark_mm = 0.5;
    style
}

// Put the page origin at a pixel center even at fractional DPI.
fn scale(c: &mut Canvas, pixels_per_mm: f64, dpi: f64) {
    c.view = View {
        origin: [-0.5 * MM / pixels_per_mm; 2],
        zoom: pixels_per_mm / (MM * dpi),
    };
}

/// Only assemble the rendered frames. No reference graphics or CPU patterns.
#[test]
#[ignore = "writes a contact sheet of eight actual GPU renders"]
fn export_paper_samples() {
    let path = std::env::var_os("STONENOTE_PAPER_PREVIEW").unwrap();
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::paged(&[PageSize::from_mm([128., 176.]).unwrap()]).unwrap();
    scale(&mut c, 2.5, 1.);
    let (w, h, gap) = (320, 440, 16);
    let (width, height) = (4 * w + 5 * gap, 2 * h + 3 * gap);
    let mut pixels = [222u8, 226, 230, 255].repeat(width * height);
    for (i, (preset, palette)) in [
        (Blank, Palette::Graphite),
        (ChineseLetter, Palette::Vermilion),
        (AmericanRuled, Palette::BlueRed),
        (Cornell, Palette::Mist),
        (WideRuled, Palette::Sage),
        (NarrowRuled, Palette::Sepia),
        (Grid, Palette::Midnight),
        (Dotted, Palette::Lavender),
    ]
    .into_iter()
    .enumerate()
    {
        let style = PaperStyle {
            colors: palette.colors(),
            ..preset.style()
        };
        c.set_paper_style(Page(0), style);
        let img = snapshot_size(&mut s, &c, None, 1., w as u32, h as u32);
        let x = gap + (i % 4) * (w + gap);
        let y = gap + (i / 4) * (h + gap);
        for (j, row) in img.chunks_exact(4 * w).enumerate() {
            let at = ((y + j) * width + x) * 4;
            pixels[at..at + 4 * w].copy_from_slice(row);
        }
    }
    let mut png = png::Encoder::new(
        std::fs::File::create(path).unwrap(),
        width as u32,
        height as u32,
    );
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

#[test]
fn paper_bounded_templates_use_page_local_mm_and_keep_margins() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::paged(&[PageSize::from_mm([180., 150.]).unwrap()]).unwrap();
    let dpi = 1.25;
    scale(&mut c, 2., dpi);
    for (preset, expected) in [
        (
            ChineseLetter,
            vec![
                (23, 40, BASE),
                (24, 40, [221, 140, 114, 255]),
                (30, 40, ACCENT),
                (30, 56, LINE),
                (30, 72, LINE),
                (30, 60, BASE),
                (30, 280, BASE),
                (337, 56, BASE),
            ],
        ),
        (
            AmericanRuled,
            vec![
                (60, 4, ACCENT),
                (60, 16, ACCENT),
                (62, 16, LINE),
                (58, 16, LINE),
                (62, 8, BASE),
            ],
        ),
        (
            Cornell,
            vec![
                (18, 44, BASE),
                (90, 44, ACCENT),
                (130, 58, ACCENT),
                (90, 60, BASE),
                (140, 60, LINE),
                (140, 190, ACCENT),
                (140, 204, BASE),
                (130, 220, BASE),
            ],
        ),
        (WideRuled, vec![(90, 18, LINE), (90, 12, BASE)]),
        (NarrowRuled, vec![(90, 12, LINE), (90, 18, BASE)]),
    ] {
        assert!(c.set_paper_style(Page(0), contrast(preset.style())));
        let image = snapshot_at(&mut s, &c, None, dpi);
        for (x, y, color) in expected {
            let actual = pixel(&image, x, y);
            assert!(
                actual.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 1),
                "{preset:?} ({x},{y}): {actual:?} vs {color:?}"
            );
        }
        if preset == ChineseLetter {
            let red = pixel(&image, 30, 38);
            assert!(red[1] < 150 && red[2] < 120);
            assert_eq!(pixel(&image, 30, 39), BASE);
        }
    }
    // Small sheets keep their dimensions. Inverted frame bounds draw no marks.
    assert!(c.resize_page(0, PageSize::from_mm([12., 8.]).unwrap()));
    for preset in [ChineseLetter, Cornell] {
        assert!(c.set_paper_style(Page(0), contrast(preset.style())));
        let img = snapshot_at(&mut s, &c, None, dpi);
        assert_eq!(pixel(&img, 10, 8), BASE);
        assert_ne!(pixel(&img, 26, 8), BASE);
    }
}

#[test]
fn paper_sheets_reanchor_after_move_clip_at_gaps_and_reopen() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::paged(&[
        PageSize::new([240., 96.]).unwrap(),
        PageSize::new([160., 96.]).unwrap(),
    ])
    .unwrap();
    let mut dots = contrast(Dotted.style());
    dots.mark_mm = 1.25;
    let mut solid = Blank.style();
    solid.colors = Palette::Midnight.colors();
    assert!(c.set_paper_style(Page(0), solid));
    assert!(c.set_paper_style(Page(1), dots));
    let dpi = 1.25;
    let image = snapshot_at(&mut s, &c, None, dpi);
    let desk = pixel(&image, 490, 12);
    assert_eq!(pixel(&image, 3, 119), [19, 36, 56, 255]);
    assert_eq!(pixel(&image, 3, 120), desk);
    assert_eq!(pixel(&image, 70, 149), desk);
    assert_eq!(pixel(&image, 49, 151), desk);
    assert_eq!(pixel(&image, 51, 151), BASE);
    assert_eq!(pixel(&image, 73, 173), LINE);
    assert_eq!(pixel(&image, 73, 180), BASE);
    assert_eq!(pixel(&image, 250, 173), desk);
    assert_eq!(s.paper.uploads, 2);
    assert!(c.move_page(1, 0));
    let moved = snapshot_at(&mut s, &c, None, dpi);
    assert_eq!(pixel(&moved, 23, 23), LINE);
    assert_eq!(pixel(&moved, 42, 213), [19, 36, 56, 255]);
    let copy = Canvas::decode(&c.snapshot().unwrap().encode().unwrap()).unwrap();
    assert_eq!(snapshot_at(&mut s, &copy, None, dpi), moved);
    assert!(c.undo());
    assert_eq!(snapshot_at(&mut s, &c, None, dpi), image);
}

#[test]
fn paper_grid_coverage_fractional_scroll_extreme_zoom_and_far_world() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    let mut grid = contrast(Grid.style());
    grid.mark_mm = 0.25;
    assert!(c.set_paper_style(Page(0), grid));
    scale(&mut c, 4., 1.);
    let img = snapshot(&mut s, &c);
    assert_eq!(pixel(&img, 20, 20), LINE);
    assert_eq!(pixel(&img, 20, 21), LINE);
    assert_eq!(pixel(&img, 21, 21), BASE);
    c.view.origin = [0.; 2];
    let half = snapshot(&mut s, &c);
    let edge = pixel(&half, 20, 21);
    assert!((133..=134).contains(&edge[0]));
    assert_eq!(edge, pixel(&half, 19, 21));
    assert_eq!(edge, pixel(&half, 20, 20));
    let distance = 5. * MM * 1e9;
    c.view.origin = [distance, -distance];
    let far = snapshot(&mut s, &c);
    assert!(half.iter().zip(&far).all(|(a, b)| a.abs_diff(*b) <= 1));
    c.view.origin[0] += 3. / c.view.zoom;
    let shift = snapshot(&mut s, &c);
    for x in 0..450 {
        assert_eq!(pixel(&shift, x, 21), pixel(&far, x + 3, 21));
    }
    scale(&mut c, 0.7, 1.);
    let fading = pixel(&snapshot(&mut s, &c), 7, 9);
    assert!((220..235).contains(&fading[0]));
    c.view.zoom = 0.05;
    assert!(
        snapshot(&mut s, &c)
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == BASE)
    );
    c.view = View {
        origin: [0.; 2],
        zoom: 64.,
    };
    let large = snapshot(&mut s, &c);
    assert_eq!(pixel(&large, 27, 70), LINE);
    assert_eq!(pixel(&large, 32, 70), BASE);
    grid.colors.opacity = 0;
    assert!(c.set_paper_style(Page(0), grid));
    assert!(
        snapshot(&mut s, &c)
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == BASE)
    );
}

#[test]
fn paper_dot_coverage_survives_fractional_motion_and_fades_before_aliasing() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    let mut dots = contrast(Dotted.style());
    dots.mark_mm = 0.2;
    assert!(c.set_paper_style(Page(0), dots));
    scale(&mut c, 4., 1.);
    // Integrate the tint over one small dot. A half-pixel pan divides
    // coverage between pixels without changing the total printed area.
    let tint = |image: &[u8]| -> i32 {
        let mut sum = 0;
        for y in 18..=22 {
            for x in 18..=22 {
                sum += i32::from(BASE[0]) - i32::from(pixel(image, x, y)[0]);
            }
        }
        sum
    };
    let centered = snapshot(&mut s, &c);
    let area = tint(&centered);
    assert!((105..=110).contains(&area));
    c.view.origin = [0.; 2];
    let shifted = snapshot(&mut s, &c);
    assert!((area - tint(&shifted)).abs() <= 2);
    assert_eq!(pixel(&shifted, 19, 19), pixel(&shifted, 20, 20));
    scale(&mut c, 0.4, 1.);
    assert!(
        snapshot(&mut s, &c)
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == BASE)
    );
}

#[test]
fn paper_colored_clear_history_multiply_and_live_cache() {
    let mut s = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    let mut style = Blank.style();
    style.colors = Palette::Charcoal.colors();
    assert!(c.set_paper_style(Page(0), style));
    stroke(&mut c, MARKER, &[[20., 50.], [140., 50.]]);
    let solid = snapshot(&mut s, &c);
    assert_eq!(pixel(&solid, 40, 10), [37, 41, 48, 255]);
    let tinted = pixel(&solid, 60, 50);
    assert_eq!(tinted[0], 37);
    assert!((37..=38).contains(&tinted[1]));
    assert!((16..=17).contains(&tinted[2]));
    assert_eq!(s.paper.draws, 0);
    let mut grid = Grid.style();
    grid.colors = style.colors;
    assert!(c.set_paper_style(Page(0), grid));
    let base = snapshot(&mut s, &c);
    assert_eq!(s.updated, 0);
    assert_ne!(base, solid);
    let uploads = s.paper.uploads;
    let draws = s.paper.draws;
    assert_eq!(draws, 1);
    c.set_pen_style(GLASS);
    for i in 0..24 {
        c.contact(1, i + 10, [20. + i as f64, 40.], None, false);
        snapshot(&mut s, &c);
        assert_eq!(s.updated, 1);
        assert_eq!(s.plan.draws.len(), 1);
        assert_eq!(s.plan.draws[0].first_segment, i as u32);
    }
    c.end(1);
    let finished = snapshot(&mut s, &c);
    assert_eq!((s.paper.uploads, s.paper.draws), (uploads, draws));
    s.clear();
    assert_eq!(snapshot(&mut s, &c), finished);
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), base);
    assert!(c.undo());
    assert_eq!(snapshot(&mut s, &c), solid);
}

#[test]
fn paper_preview_invalidates_cached_background_without_document_edits() {
    let mut scene = scene(TextureFormat::Rgba8Unorm);
    let mut c = Canvas::default();
    stroke(&mut c, MARKER, &[[20., 50.], [140., 50.]]);
    let original = snapshot(&mut scene, &c);
    let state = (c.content_state(), c.edit_revision());
    let mut style = Grid.style();
    style.colors = Palette::Midnight.colors();
    c.preview_paper(Some((Page(0), style)));
    let preview = snapshot(&mut scene, &c);
    assert!(preview != original);
    c.preview_paper(None);
    assert!(snapshot(&mut scene, &c) == original);
    assert_eq!((c.content_state(), c.edit_revision()), state);
    assert!(c.set_paper_style(Page(0), style));
    assert!(snapshot(&mut scene, &c) == preview);
}
