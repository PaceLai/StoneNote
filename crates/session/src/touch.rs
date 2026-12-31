//! Ordered touch frames share the same owner as tool commands and pen samples.
use crate::{InputMode, Phase, Pointer, PointerSample, PointerTool, Session};
use stonenote_core::Point;

/// One finger event. Positions and thresholds use the same logical units as
/// PointerSample. Supply the changed finger (first finger on move) and the
/// ordered positions still down *after* the event, excluding a lifted finger.
pub struct TouchFrame<'a> {
    pub sample: PointerSample,
    /// Earlier moves of the same finger in this batch, oldest first.
    pub history: &'a [PointerSample],
    pub contacts: &'a [Point],
    /// System drag threshold, read on first down.
    pub slop: f64,
    /// One physical pixel in logical units. Ignore unstable subpixel spans.
    pub pixel: f64,
}

pub(super) struct Gesture {
    pub device: u64,
    state: State,
}

enum State {
    Pending { down: PointerSample, slop: f64 },
    Editing(Pointer),
    Navigating { center: Point, span: f64 },
}

fn geometry(contacts: &[Point]) -> (Point, f64) {
    let [x, y] = contacts[0];
    let [bx, by] = contacts.get(1).copied().unwrap_or([x, y]);
    ([(x + bx) / 2., (y + by) / 2.], (bx - x).hypot(by - y))
}

impl Session {
    /// Feed finger events here instead of pointer(). A pen taking over
    /// invalidates the whole gesture, including any uncommitted first tap.
    pub fn touch(&mut self, frame: TouchFrame<'_>) {
        let TouchFrame {
            sample: s,
            history,
            contacts,
            slop,
            pixel,
        } = frame;
        let device = s.pointer.device;
        if s.pointer.tool != PointerTool::Finger || self.non_finger_active() {
            return;
        }
        if s.cancelled || s.phase == Phase::Cancel {
            if self.touch.as_ref().is_some_and(|g| g.device == device) {
                self.cancel_device(device);
            }
            return;
        }
        if s.phase == Phase::Down && contacts.len() == 1 {
            self.end_active();
            let state = if self.input_mode == InputMode::PenAndFinger || self.selecting() {
                State::Pending { down: s, slop }
            } else {
                State::Navigating {
                    center: s.pos,
                    span: 0.,
                }
            };
            self.touch = Some(Gesture { device, state });
            return;
        }
        let Some(gesture) = self.touch.as_mut().filter(|g| g.device == device) else {
            return;
        };
        if matches!(s.phase, Phase::Hover | Phase::Update) {
            return;
        }
        let last_up = s.phase == Phase::Up && contacts.is_empty();
        if last_up && matches!(gesture.state, State::Navigating { .. }) {
            self.touch = None;
            return;
        }
        if last_up
            || (s.phase == Phase::Move
                && contacts.len() == 1
                && !matches!(gesture.state, State::Navigating { .. }))
        {
            match gesture.state {
                State::Pending { down, slop } => {
                    if down.pointer != s.pointer
                        || (!last_up
                            && (s.pos[0] - down.pos[0]).hypot(s.pos[1] - down.pos[1]) < slop)
                    {
                        return;
                    }
                    self.pointer(down);
                }
                State::Editing(pointer) if pointer != s.pointer => return,
                _ => {}
            }
            self.touch = (!last_up).then_some(Gesture {
                device,
                state: State::Editing(s.pointer),
            });
            for &point in history {
                self.pointer(point);
            }
            self.pointer(s);
            if last_up {
                self.hover(None);
            }
            return;
        }
        if contacts.is_empty() {
            return;
        }
        let (center, span) = geometry(contacts);
        let previous = std::mem::replace(&mut gesture.state, State::Navigating { center, span });
        match previous {
            State::Navigating {
                center: from,
                span: old,
            } if s.phase == Phase::Move => {
                let factor = if old > pixel && span > pixel {
                    span / old
                } else {
                    1.
                };
                self.navigate(s.time, from, center, factor);
            }
            // Preserve completed ink but abandon an uncommitted selection drag.
            State::Editing(_) => self.navigate(s.time, center, center, 1.),
            // Adding/removing fingers only rebases the centroid. Never resume
            // drawing with a remaining finger, even with writing enabled.
            _ => {}
        }
    }
}
