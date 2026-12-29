//! Android page controls. A delayed dialog must never edit a different sheet.
use stonenote_core::{Canvas, PageFit, PageSize, Point};
use stonenote_session::{Command, Session};

pub const INFO_BYTES: usize = 32;

// Native endian, shared with PenRenderer.publishPages. Zero pages = infinite canvas.
pub fn info(canvas: &Canvas, extent: Point) -> [u8; INFO_BYTES] {
    let mut bytes = [0; INFO_BYTES];
    if let Some((index, size)) = canvas.current_page(extent.map(|x| x * 0.5)) {
        let [width, height] = size.mm();
        bytes[..8].copy_from_slice(&canvas.layout().id().to_ne_bytes());
        bytes[8..12].copy_from_slice(&(index as i32).to_ne_bytes());
        bytes[12..16].copy_from_slice(&(canvas.layout().page_count() as i32).to_ne_bytes());
        bytes[16..24].copy_from_slice(&width.to_ne_bytes());
        bytes[24..].copy_from_slice(&height.to_ne_bytes());
    }
    bytes
}

pub struct Request {
    pub op: i32,
    pub layout: u64,
    pub index: i32,
    pub destination: i32,
    pub mm: Point,
}

impl Request {
    fn decode(&self, c: &Canvas, extent: Point) -> Option<Command> {
        if c.has_contact() {
            return None;
        }
        let current = c.current_page(extent.map(|x| x * 0.5));
        if self.op == 15 {
            return (self.layout
                == if current.is_some() {
                    c.layout().id()
                } else {
                    0
                })
            .then_some(Command::SwitchCanvas);
        }
        let (index, paper) = current?;
        if self.layout != c.layout().id() || self.index != index as i32 {
            return None;
        }
        let target = || usize::try_from(self.destination).ok();
        Some(match self.op {
            16 => Command::ShowPage(target()?, PageFit::KeepZoom),
            17 => Command::InsertPage(index, PageSize::from_mm(self.mm)?),
            18 => Command::RemovePage(index),
            19 => Command::MovePage(index, target()?),
            20 => Command::ResizePage(index, PageSize::from_mm(self.mm)?),
            21 => Command::ShowPage(index, PageFit::Width),
            22 => Command::ShowPage(index, PageFit::Whole),
            23 => Command::InsertPage(index + 1, PageSize::from_mm(self.mm)?),
            24 => Command::InsertPage(index + 1, paper),
            25 => Command::Clear,
            _ => return None,
        })
    }

    pub fn apply(&self, session: &mut Session, time: u64, extent: Point) -> bool {
        self.decode(session.canvas(), extent)
            .is_some_and(|cmd| session.command(cmd, time, extent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXTENT: Point = [960., 600.];

    fn request(s: &Session, op: i32) -> Request {
        let raw = info(s.canvas(), EXTENT);
        Request {
            op,
            layout: u64::from_ne_bytes(raw[..8].try_into().unwrap()),
            index: i32::from_ne_bytes(raw[8..12].try_into().unwrap()),
            destination: 0,
            mm: [297., 210.],
        }
    }

    #[test]
    fn page_protocol_preserves_paper_and_rejects_stale_edits() {
        let mut s = Session::new(1.try_into().unwrap());
        assert_eq!(info(s.canvas(), EXTENT), [0; INFO_BYTES]);
        let switch = request(&s, 15);
        assert!(switch.apply(&mut s, 1, EXTENT));
        assert!(!switch.apply(&mut s, 2, EXTENT));
        let raw = info(s.canvas(), EXTENT);
        assert_eq!(i32::from_ne_bytes(raw[12..16].try_into().unwrap()), 1);
        assert!((f64::from_ne_bytes(raw[16..24].try_into().unwrap()) - 210.).abs() < 1e-8);
        assert!(!request(&s, 18).apply(&mut s, 3, EXTENT));
        assert!(request(&s, 23).apply(&mut s, 4, EXTENT));
        let delete = request(&s, 18);
        assert_eq!(delete.index, 1);
        assert!(request(&s, 16).apply(&mut s, 5, EXTENT));
        assert!(!delete.apply(&mut s, 6, EXTENT));
        let stale = request(&s, 18);
        assert!(request(&s, 17).apply(&mut s, 7, EXTENT));
        assert!(!stale.apply(&mut s, 8, EXTENT));
        assert!(request(&s, 24).apply(&mut s, 9, EXTENT));
        assert_eq!(
            s.canvas().layout().page(1).unwrap().size,
            s.canvas().layout().page(0).unwrap().size
        );
        assert!(request(&s, 19).apply(&mut s, 10, EXTENT));
        assert!(request(&s, 18).apply(&mut s, 11, EXTENT));
        assert_eq!(s.canvas().layout().page_count(), 3);
        assert!(request(&s, 15).apply(&mut s, 12, EXTENT));
        assert!(!s.canvas().can_undo());
    }

    #[test]
    fn invalid_size_and_move_leave_redo_intact() {
        let mut s = Session::new(1.try_into().unwrap());
        assert!(request(&s, 15).apply(&mut s, 1, EXTENT));
        assert!(request(&s, 20).apply(&mut s, 2, EXTENT));
        assert!(s.command(Command::Undo, 3, EXTENT));
        for mm in [[0., 1.], [1., 10001.], [f64::NAN, 210.]] {
            assert!(
                !Request {
                    mm,
                    ..request(&s, 20)
                }
                .apply(&mut s, 4, EXTENT)
            );
        }
        assert!(
            !Request {
                destination: -1,
                ..request(&s, 19)
            }
            .apply(&mut s, 5, EXTENT)
        );
        assert!(s.canvas().can_redo());
        assert!(request(&s, 21).apply(&mut s, 6, EXTENT));
        let width = s.canvas().view.zoom * PageSize::A4.dimensions()[0];
        assert!((width - (EXTENT[0] - 48.)).abs() < 1e-8);
        assert!(request(&s, 22).apply(&mut s, 7, EXTENT));
        assert!(s.canvas().can_redo());
    }
}
