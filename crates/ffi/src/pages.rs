use super::Session;
use stonenote_core::{Canvas, PageFit, PageSize, Point};
use stonenote_session::Command;

#[repr(C)]
#[derive(Default)]
pub struct PageInfo {
    index: u32,
    count: u32,
    width_mm: f64,
    height_mm: f64,
    layout: u64,
}

fn info(c: &Canvas, center: Point) -> PageInfo {
    let Some((index, size)) = c.current_page(center) else {
        return PageInfo {
            layout: c.layout().id(),
            ..Default::default()
        };
    };
    let [width_mm, height_mm] = size.mm();
    PageInfo {
        index: index as u32,
        count: c.layout().page_count() as u32,
        width_mm,
        height_mm,
        layout: c.layout().id(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn sn_page_info(s: &Session, out: &mut PageInfo) {
    let center = [s.area[2], s.area[3]].map(|n| n as f64 / (s.dpi * 2.));
    *out = info(s.edit.canvas(), center);
}

// Reject stale or invalid UI commands without failing the rendering session.
// The UI passes zero-based indices, including the destination of a move.
pub(super) fn decode(op: i32, [x, y, z]: [f64; 3]) -> Option<Command> {
    if x < 0. || x.fract() != 0. {
        return None;
    }
    let page = x as usize;
    Some(match op {
        16 => Command::ShowPage(page, PageFit::KeepZoom),
        17 | 20 => {
            let size = PageSize::from_mm([y, z])?;
            if op == 17 {
                Command::InsertPage(page, size)
            } else {
                Command::ResizePage(page, size)
            }
        }
        18 => Command::RemovePage(page),
        19 if y >= 0. && y.fract() == 0. => Command::MovePage(page, y as usize),
        21 => Command::ShowPage(page, PageFit::Width),
        22 => Command::ShowPage(page, PageFit::Whole),
        _ => return None,
    })
}

#[unsafe(no_mangle)]
extern "C" fn sn_paper(
    s: &mut Session,
    op: i32,
    scope: i32,
    fields: &mut stonenote_session::paper::Fields,
) -> i32 {
    let extent = [s.area[2], s.area[3]].map(|n| n as f64 / s.dpi);
    i32::from(s.edit.paper_panel(op, scope, fields, super::now(), extent))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_commands_use_millimeters_and_validate_before_editing() {
        let mut c = crate::EditSession::new(1.try_into().unwrap());
        c.install(&mut Canvas::paged(&[PageSize::A4]).unwrap())
            .unwrap();
        let command = |s: &mut crate::EditSession, op, args, time, extent| {
            decode(op, args).is_some_and(|cmd| s.command(cmd, time, extent))
        };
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
        assert!(!c.canvas().can_undo());
        assert!(command(&mut c, 17, [1., 297., 210.], 2, extent));
        assert!(command(&mut c, 22, [1., 0., 0.], 3, extent));
        let state = info(c.canvas(), center);
        assert_eq!((state.index, state.count), (1, 2));
        assert!((state.width_mm - 297.).abs() < 1e-9);
        assert!((state.height_mm - 210.).abs() < 1e-9);
        assert!(command(&mut c, 19, [1., 0., 0.], 4, extent));
        assert!(command(&mut c, 21, [0.; 3], 5, extent));
        assert!(
            (c.canvas().layout().page(0).unwrap().size[0] * c.canvas().view.zoom - 602.).abs()
                < 1e-9
        );
        assert!(command(&mut c, 20, [0., 215.9, 279.4], 6, extent));
        assert!(command(&mut c, 18, [1., 0., 0.], 7, extent));
        assert_eq!(c.canvas().layout().page_count(), 1);
    }
}
