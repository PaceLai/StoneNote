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
}

fn info(c: &Canvas, center: Point) -> PageInfo {
    let Some((index, size)) = c.current_page(center) else {
        return PageInfo::default();
    };
    let [width_mm, height_mm] = size.mm();
    PageInfo {
        index: index as u32,
        count: c.layout().page_count() as u32,
        width_mm,
        height_mm,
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
