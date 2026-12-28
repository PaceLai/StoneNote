use super::Session;
use stonenote_core::{Canvas, PageFit, PageSize, Point};

const PER_MM: f64 = 96. / 25.4;

#[repr(C)]
#[derive(Default)]
pub struct PageInfo {
    index: u32,
    count: u32,
    width_mm: f64,
    height_mm: f64,
}

fn info(c: &Canvas, center: Point) -> PageInfo {
    let layout = c.layout();
    let index = layout.nearest(c.view.world(center)[1]);
    let Some(rect) = layout.page(index) else {
        return PageInfo::default();
    };
    PageInfo {
        index: index as u32,
        count: layout.page_count() as u32,
        width_mm: rect.size[0] / PER_MM,
        height_mm: rect.size[1] / PER_MM,
    }
}

#[unsafe(no_mangle)]
extern "C" fn sn_page_info(s: &Session, out: &mut PageInfo) {
    let center = [s.area[2], s.area[3]].map(|n| n as f64 / (s.dpi * 2.));
    *out = info(&s.canvas, center);
}

// Reject stale or invalid UI commands without failing the rendering session.
// The UI passes zero-based indices, including the destination of a move.
pub(super) fn command(
    c: &mut Canvas,
    op: i32,
    [x, y, z]: [f64; 3],
    time: u64,
    extent: Point,
) -> bool {
    if !c.layout().is_paged() || c.has_contact() || x < 0. || x.fract() != 0. {
        return false;
    }
    let page = x as usize;
    match op {
        16 => c.show_page(time, extent, page, PageFit::KeepZoom),
        17 | 20 => {
            if ![y, z].iter().all(|v| (1.0..=10000.0).contains(v)) {
                return false;
            }
            let Some(size) = PageSize::new([y * 96. / 25.4, z * 96. / 25.4]) else {
                return false;
            };
            if op == 17 {
                c.insert_page(page, size)
            } else {
                c.resize_page(page, size)
            }
        }
        18 => c.remove_page(page),
        19 if y >= 0. && y.fract() == 0. => c.move_page(page, y as usize),
        21 => c.show_page(time, extent, page, PageFit::Width),
        22 => c.show_page(time, extent, page, PageFit::Whole),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_commands_use_millimeters_and_validate_before_editing() {
        let mut c = Canvas::paged(&[PageSize::A4]).unwrap();
        let extent = [650., 480.];
        let center = [325., 240.];
        for args in [
            [0., -1., 10.],
            [1., f64::NAN, 12.],
            [3., 100., 200.],
            [0.2, 200., 300.],
        ] {
            assert!(!command(&mut c, 17, args, 1, extent));
        }
        assert!(!command(&mut c, 18, [0.; 3], 1, extent));
        assert!(!command(&mut c, 20, [0., 210., 297.], 1, extent));
        assert!(!c.can_undo());
        assert!(command(&mut c, 17, [1., 297., 210.], 2, extent));
        assert!(command(&mut c, 22, [1., 0., 0.], 3, extent));
        let state = info(&c, center);
        assert_eq!((state.index, state.count), (1, 2));
        assert!((state.width_mm - 297.).abs() < 1e-9);
        assert!((state.height_mm - 210.).abs() < 1e-9);
        assert!(command(&mut c, 19, [1., 0., 0.], 4, extent));
        assert!(command(&mut c, 21, [0.; 3], 5, extent));
        assert!((c.layout().page(0).unwrap().size[0] * c.view.zoom - 602.).abs() < 1e-9);
        assert!(command(&mut c, 20, [0., 215.9, 279.4], 6, extent));
        assert!(command(&mut c, 18, [1., 0., 0.], 7, extent));
        assert_eq!(c.layout().page_count(), 1);
    }
}
