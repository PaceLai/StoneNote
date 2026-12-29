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
