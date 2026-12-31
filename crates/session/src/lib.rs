//! Single-owner editing session. Hosts order samples and commands, supply
//! logical coordinates and one monotonic time base, and present the result.
//! A surface may be replaced without replacing the session.
mod documents;
mod input;
pub mod media;
pub mod paper;
mod touch;
use documents::Document;
pub use documents::StagedDocument;
pub use input::{
    InputMode, PenBindings, PenButtons, Phase, Pointer, PointerSample, PointerTool, Tilt,
};
use std::num::NonZeroU64;
pub use stonenote_core::PointerAppearance;
use stonenote_core::paper::{PaperScope, PaperStyle};
use stonenote_core::{Canvas, PageFit, PageSize, Point, StrokeId, StrokeStyle, Tool};
use stonenote_ink::{Geometry, Pressure, PressureFilter};
pub use touch::TouchFrame;

/// Captured before opening a native picker. Never redirect a pending
/// selection to another sheet after a layout change or document switch.
#[derive(Clone, Copy)]
pub struct PaperTarget {
    layout: u64,
    scope: PaperScope,
}

/// Commands that may need to reposition the view. Indices are zero-based.
pub enum Command {
    Clear,
    Undo,
    Redo,
    SwitchCanvas,
    ShowPage(usize, PageFit),
    InsertPage(usize, PageSize),
    RemovePage(usize),
    MovePage(usize, usize),
    ResizePage(usize, PageSize),
}

pub struct Session {
    clock: NonZeroU64,
    current: Document,
    other: Option<Document>,
    anchor: Option<Point>,
    cursor: Option<Point>,
    active_pointer: Option<input::Contact>,
    touch: Option<touch::Gesture>,
    bindings: PenBindings,
    last_eraser: Tool,
    input_mode: InputMode,
    pressure_filter: PressureFilter,
    redraw: bool,
    selection: media::Selection,
    paper: paper::Picker,
    preview: Option<media::Preview>,
}

impl Session {
    pub fn new(clock: NonZeroU64) -> Self {
        Self::with_input(clock, InputMode::PenAndMouse)
    }

    pub fn with_input(clock: NonZeroU64, input_mode: InputMode) -> Self {
        let mut canvas = Canvas::default();
        canvas.set_input_clock(clock);
        Self {
            clock,
            current: Document::new(canvas),
            other: None,
            anchor: None,
            cursor: None,
            active_pointer: None,
            touch: None,
            bindings: PenBindings::default(),
            last_eraser: Tool::StrokeEraser { diameter_dip: 20 },
            input_mode,
            pressure_filter: PressureFilter::default(),
            redraw: true,
            selection: Default::default(),
            paper: Default::default(),
            preview: None,
        }
    }

    pub fn canvas(&self) -> &Canvas {
        &self.current.canvas
    }

    pub fn paper_target(&self, scope: PaperScope) -> Option<PaperTarget> {
        let canvas = self.canvas();
        match scope {
            PaperScope::Page(i) => {
                canvas.paper_style(i)?;
            }
            PaperScope::AllOrdinary | PaperScope::NewPages | PaperScope::AllAndNew => {
                canvas.new_page_style()?;
            }
        }
        Some(PaperTarget {
            layout: canvas.layout().id(),
            scope,
        })
    }

    pub fn set_paper_style(&mut self, target: PaperTarget, style: PaperStyle) -> bool {
        if self.paper.open()
            || self.active_pointer.is_some()
            || self.transforming()
            || self.canvas().layout().id() != target.layout
        {
            return false;
        }
        let changed = self.current.canvas.set_paper_style(target.scope, style);
        self.redraw |= changed;
        changed
    }

    /// Resolve session overrides before exposing canvas-local pointer state.
    pub fn pointer_appearance(&self) -> PointerAppearance {
        match self.canvas().pointer_appearance() {
            PointerAppearance::Pan => PointerAppearance::Pan,
            appearance if self.show_cursor() => appearance,
            _ => PointerAppearance::Default,
        }
    }

    pub fn cursor(&self) -> Option<Point> {
        self.cursor.filter(|_| self.show_cursor())
    }

    pub fn needs_redraw(&self) -> bool {
        self.redraw
    }

    /// Also used when a host resizes or recreates its surface.
    pub fn request_redraw(&mut self) {
        self.redraw = true;
    }

    /// Only acknowledge a successful presentation. A skipped frame stays pending.
    pub fn presented(&mut self) {
        self.redraw = false;
    }

    pub fn hover(&mut self, pos: Option<Point>) {
        self.redraw |=
            self.cursor != pos && self.canvas().effective_tool() != Tool::Pen && self.show_cursor();
        self.cursor = pos;
    }

    /// Track a pointer even when it is up or its preview is hidden.
    fn point_at(&mut self, pos: Point, preview: bool) {
        self.anchor = Some(pos);
        self.hover(preview.then_some(pos));
    }

    /// Global input preference. Hosts send zero when disabled. The canvas
    /// latches this at contact start, independently of document appearance.
    pub fn set_pressure_filter(&mut self, per_mille: u32, remap: bool) -> bool {
        let Some(filter) = PressureFilter::new(per_mille, remap) else {
            return false;
        };
        self.pressure_filter = filter;
        true
    }

    /// Low-level contact for already classified samples. Hosts use pointer().
    fn contact(
        &mut self,
        pointer: Pointer,
        time: u64,
        pos: Point,
        pressure: Option<f64>,
        pan: bool,
    ) -> Option<StrokeId> {
        if self.preview.is_some() {
            self.cancel_preview();
        }
        self.point_at(pos, !pan);
        self.redraw = true;
        let filter = if pointer.tool == PointerTool::Pen {
            self.pressure_filter
        } else {
            PressureFilter::default()
        };
        self.current
            .canvas
            .contact_with_filter(pointer.id, time, pos, pressure, pan, filter)
    }

    pub fn cancel(&mut self) {
        self.touch = None;
        self.cancel_preview();
        self.hover(None);
        self.active_pointer = None;
        self.clear_override();
        self.current.canvas.cancel();
    }

    pub fn zoom(&mut self, time: u64, anchor: Point, level: f64) {
        self.cancel_preview();
        self.anchor = Some(anchor);
        self.current.canvas.zoom(time, anchor, level);
        self.redraw = true;
    }

    pub fn zoom_at_pointer(&mut self, time: u64, fallback: Point, level: f64) {
        self.cancel_preview();
        self.current
            .canvas
            .zoom(time, self.anchor.unwrap_or(fallback), level);
        self.redraw = true;
    }

    /// Initialize the host's eraser preset without changing the selection.
    pub fn set_eraser_preset(&mut self, tool: Tool) {
        if tool != Tool::Pen {
            self.last_eraser = tool;
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.set_selecting(false);
        self.set_eraser_preset(tool);
        let old = self.canvas().tool();
        if old != tool {
            self.cancel_preview();
            if old == Tool::Pen || tool == Tool::Pen {
                self.cursor = None;
            }
            self.current.canvas.set_tool(tool);
            self.redraw = true;
        }
    }

    /// Stroke style is latched at pen down. Existing ink needs no redraw.
    pub fn set_pen_style(&mut self, style: StrokeStyle) {
        self.current.canvas.set_pen_style(style);
    }

    pub fn set_appearance(&mut self, pressure: Pressure, geometry: Geometry, gamma: f64) {
        let c = &mut self.current.canvas;
        self.redraw |= (c.pressure(), c.geometry()) != (pressure, geometry);
        c.set_algorithms(pressure, geometry);
        // Keep the configured exponent even in linear mode.
        if pressure == Pressure::Linear {
            c.set_gamma(gamma);
        }
    }

    /// Keep the edited page visible after structural edits, including history
    /// replay. Switching documents instead restores the destination's own view.
    pub fn command(&mut self, command: Command, time: u64, extent: Point) -> bool {
        if self.paper.open() {
            return false;
        }
        use Command::*;
        self.deselect();
        let c = &mut self.current.canvas;
        let layout = c.layout().id();
        let changed = match command {
            Clear => c.clear_at(extent.map(|x| x * 0.5)),
            Undo => c.undo(),
            Redo => c.redo(),
            ShowPage(index, fit) => c.show_page(time, extent, index, fit),
            InsertPage(index, size) => c.insert_page(index, size),
            RemovePage(index) => c.remove_page(index),
            MovePage(from, to) => c.move_page(from, to),
            ResizePage(index, size) => c.resize_page(index, size),
            SwitchCanvas => return self.switch_canvas(time, extent),
        };
        if layout != c.layout().id() {
            c.show_page(time, extent, c.target_page(), PageFit::KeepZoom);
            self.anchor = None;
        } else if changed && matches!(command, ShowPage(..)) {
            self.anchor = None;
        }
        self.redraw |= changed;
        changed
    }
}
