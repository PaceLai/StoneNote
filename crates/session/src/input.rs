//! Normalize OS facts at the edge. Decide here which samples change the document.
use crate::Session;
use stonenote_core::{Point, StrokeId};

/// Normalized hardware reports, independent of the selected editor tool.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PenButtons {
    pub primary: bool,
    pub secondary: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PenBindings {
    /// Some drivers report the second switch as an eraser tip.
    pub eraser_tip_pans: bool,
    pub secondary_pans: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Selection,
    Selected,
    Erase,
    Pan,
}

#[derive(Clone, Copy)]
pub(super) struct Contact {
    pointer: Pointer,
    action: Action,
    finger_tap: Option<Point>,
}

impl Contact {
    fn owns(self, p: Pointer) -> bool {
        // Switching a stylus end must not orphan its move, cancel or lift.
        let pen = |tool| matches!(tool, PointerTool::Pen | PointerTool::Eraser);
        self.pointer.device == p.device
            && self.pointer.id == p.id
            && (self.pointer.tool == p.tool || (pen(self.pointer.tool) && pen(p.tool)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    PenOnly,
    PenAndFinger,
    /// Accept mouse drags and both pen ends. The eraser end temporarily erases
    /// unless the platform binds it to pan.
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
    pub buttons: PenButtons,
    pub pan: bool,
}

impl Session {
    pub fn set_pen_bindings(&mut self, bindings: PenBindings) {
        if self.bindings != bindings {
            self.cancel();
            self.bindings = bindings;
        }
    }

    pub(super) fn show_cursor(&self) -> bool {
        if self.paper.open() {
            return false;
        }
        !self.selecting()
            || self
                .active_pointer
                .is_some_and(|c| c.action == Action::Erase)
    }

    fn action(&self, s: &PointerSample) -> Action {
        if self.paper.open() {
            return Action::Pan;
        }
        match s.pointer.tool {
            PointerTool::Eraser if self.bindings.eraser_tip_pans => Action::Pan,
            PointerTool::Eraser => Action::Erase,
            PointerTool::Pen if self.bindings.secondary_pans && s.buttons.secondary => Action::Pan,
            PointerTool::Pen if s.buttons.primary => Action::Erase,
            _ if self.selecting() && s.pan => Action::Pan,
            PointerTool::Finger if self.selecting() && !self.finger_edits(s.pos) => Action::Pan,
            _ if self.selecting() => Action::Selection,
            _ => Action::Selected,
        }
    }

    pub(super) fn clear_override(&mut self) {
        let canvas = &mut self.current.canvas;
        self.redraw |= canvas.effective_tool() != canvas.tool();
        canvas.set_temporary_tool(None);
    }

    pub fn set_input_mode(&mut self, mode: InputMode) {
        if self.input_mode != mode {
            self.cancel();
            self.input_mode = mode;
        }
    }

    /// A pen owns the canvas until lift. Starting navigation ends finger ink.
    pub fn navigate(&mut self, time: u64, from: Point, to: Point, factor: f64) {
        if self.non_finger_active()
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

    pub(super) fn non_finger_active(&self) -> bool {
        self.active_pointer
            .is_some_and(|p| p.pointer.tool != PointerTool::Finger)
    }

    pub(super) fn end_active(&mut self) {
        if let Some(old) = self.active_pointer.take() {
            if old.action == Action::Selection {
                self.cancel_preview();
            }
            self.redraw |= self.selecting() && old.action == Action::Erase;
            self.current.canvas.end(old.pointer.id);
            self.clear_override();
        }
    }

    pub fn cancel_device(&mut self, device: u64) {
        if self.touch.as_ref().is_some_and(|g| g.device == device) {
            self.touch = None;
        }
        if self
            .active_pointer
            .is_some_and(|p| p.pointer.device == device)
        {
            self.cancel();
        }
    }

    /// One writing pointer per session. A returned ID means the sample was
    /// written, not merely observed (important for pressure diagnostics).
    pub fn pointer(&mut self, s: PointerSample) -> Option<StrokeId> {
        let p = s.pointer;
        let accepts = match p.tool {
            PointerTool::Pen => true,
            PointerTool::Mouse => self.input_mode == InputMode::PenAndMouse,
            PointerTool::Eraser => {
                self.bindings.eraser_tip_pans || self.input_mode == InputMode::PenAndMouse
            }
            PointerTool::Finger => {
                (self.input_mode == InputMode::PenAndFinger || self.selecting())
                    && !self.non_finger_active()
            }
            PointerTool::Unknown => false,
        };
        if !accepts {
            return None;
        }
        let owns = self.active_pointer.is_some_and(|active| active.owns(p));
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
            if owns
                && self
                    .active_pointer
                    .is_some_and(|a| a.action == Action::Selection)
            {
                if s.phase == Phase::Up {
                    self.update_selection(s.pos);
                    self.finish_selection();
                }
                self.end_active();
                return None;
            }
            // A tap outside the frame can select or dismiss. A drag there only pans.
            if owns
                && s.phase == Phase::Up
                && self.selecting()
                && let Some(pos) = self.active_pointer.and_then(|a| a.finger_tap)
                && (pos[0] - s.pos[0]).hypot(pos[1] - s.pos[1]) < 4.
            {
                self.end_active();
                self.begin_selection(pos);
                self.finish_selection();
                return None;
            }
            // A mouse release can include the final drag segment. Only sweep
            // an already active eraser; a pen lift never extends the stroke.
            if owns
                && s.phase == Phase::Up
                && p.tool == PointerTool::Mouse
                && !s.pan
                && self.canvas().is_erasing(p.id)
            {
                self.contact(p, s.time, s.pos, None, false);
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
        // Latch only side-button actions. Existing keyboard/mouse pan remains live.
        let starting = self.active_pointer.is_none();
        if starting && p.tool != PointerTool::Finger {
            self.touch = None;
        }
        let action = match self.active_pointer.as_mut() {
            Some(active) => {
                active.finger_tap = None;
                active.action
            }
            None => {
                let action = self.action(&s);
                if action == Action::Erase {
                    self.deselect();
                    self.current
                        .canvas
                        .set_temporary_tool(Some(self.last_eraser));
                }
                let finger_tap = (!self.paper.open()
                    && self.selecting()
                    && p.tool == PointerTool::Finger
                    && action == Action::Pan)
                    .then_some(s.pos);
                self.active_pointer = Some(Contact {
                    pointer: p,
                    action,
                    finger_tap,
                });
                action
            }
        };
        if action == Action::Selection {
            if starting {
                self.begin_selection(s.pos);
            } else {
                self.update_selection(s.pos);
            }
            return None;
        }
        self.contact(p, s.time, s.pos, s.pressure, s.pan || action == Action::Pan)
    }
}
