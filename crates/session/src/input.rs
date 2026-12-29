//! Normalize OS facts at the edge. Decide here which samples change the document.
use crate::Session;
use stonenote_core::{Point, StrokeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    PenOnly,
    PenAndFinger,
    /// Both ends of the pen and mouse drags use the selected canvas tool.
    PenAndMouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerTool {
    Pen,
    Mouse,
    Finger,
    Eraser,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pointer {
    pub device: u64,
    pub id: u64,
    pub tool: PointerTool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Down,
    /// Motion within an explicit gesture. Never restarts a cancelled gesture.
    Move,
    /// Independent state report. A pointer may enter the view already in contact.
    Update,
    Up,
    Hover,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tilt {
    AxesDegrees([f64; 2]),
    PolarRadians { tilt: f64, orientation: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerSample {
    pub pointer: Pointer,
    pub phase: Phase,
    pub time: u64,
    /// Canvas-local logical coordinates. No pressure-based contact inference.
    pub pos: Point,
    pub pressure: Option<f64>,
    pub tilt: Option<Tilt>,
    pub in_contact: bool,
    pub cancelled: bool,
    pub pan: bool,
}

impl Session {
    pub fn set_input_mode(&mut self, mode: InputMode) {
        if self.input_mode != mode {
            self.cancel();
            self.input_mode = mode;
        }
    }

    /// A pen owns the canvas until lift. Starting navigation ends finger ink.
    pub fn navigate(&mut self, time: u64, from: Point, to: Point, factor: f64) {
        if self
            .active_pointer
            .is_some_and(|p| p.tool != PointerTool::Finger)
            || !factor.is_finite()
            || factor <= 0.
            || !from.into_iter().chain(to).all(f64::is_finite)
        {
            return;
        }
        self.end_active();
        self.hover(None);
        if from != to || factor != 1. {
            let level = self.canvas().view.zoom * factor;
            self.current.canvas.transform_view(time, from, to, level);
            self.redraw = true;
        }
    }

    fn end_active(&mut self) {
        if let Some(old) = self.active_pointer.take() {
            self.current.canvas.end(old.id);
        }
    }

    pub fn cancel_device(&mut self, device: u64) {
        if self.active_pointer.is_some_and(|p| p.device == device) {
            self.cancel();
        }
    }

    /// One writing pointer per session. A returned ID means the sample was
    /// written, not merely observed (important for pressure diagnostics).
    pub fn pointer(&mut self, s: PointerSample) -> Option<StrokeId> {
        let p = s.pointer;
        let accepts = match p.tool {
            PointerTool::Pen => true,
            PointerTool::Mouse | PointerTool::Eraser => self.input_mode == InputMode::PenAndMouse,
            PointerTool::Finger => {
                self.input_mode == InputMode::PenAndFinger
                    && self
                        .active_pointer
                        .is_none_or(|active| active.tool == PointerTool::Finger)
            }
            PointerTool::Unknown => false,
        };
        if !accepts {
            return None;
        }
        let owns = self.active_pointer == Some(p);
        if s.cancelled || s.phase == Phase::Cancel {
            if owns {
                self.cancel();
            }
            return None;
        }
        if s.phase == Phase::Down {
            // Close stale contact even when the system has recycled its ID.
            self.end_active();
        } else if !owns && self.active_pointer.is_some() {
            return None;
        }

        if !s.in_contact || matches!(s.phase, Phase::Up | Phase::Hover) {
            // A mouse release can include the final drag segment. Only sweep
            // an already active eraser; a pen lift never extends the stroke.
            if owns
                && s.phase == Phase::Up
                && p.tool == PointerTool::Mouse
                && !s.pan
                && self.canvas().is_erasing(p.id)
            {
                self.contact(p.id, s.time, s.pos, None, false);
            } else {
                self.point_at(s.pos, !s.pan);
            }
            if owns {
                self.end_active();
            }
            return None;
        }

        if !owns && s.phase == Phase::Move {
            return None;
        }
        self.active_pointer = Some(p);
        self.contact(p.id, s.time, s.pos, s.pressure, s.pan)
    }
}
