use crate::{Canvas, Tool};
use stonenote_ink::Brush;

/// Read-only logical sizes after view zoom, before display scaling or cursor styling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerAppearance {
    Default,
    Pan,
    Eraser {
        tool: Tool,
        erasing: bool,
    },
    Pen {
        min_dip: f64,
        max_dip: f64,
        /// None while hovering. A zero-pressure contact still has a width.
        writing_dip: Option<f64>,
        rgb: [u8; 3],
        opacity: u8,
    },
}

impl Canvas {
    pub fn pointer_appearance(&self) -> PointerAppearance {
        if self.pan.is_some() {
            return PointerAppearance::Pan;
        }
        let tool = self.effective_tool();
        if tool != Tool::Pen {
            return PointerAppearance::Eraser {
                tool,
                erasing: self.last_erase.is_some(),
            };
        }
        // Keep the latched style until lift even if the next pen preset changes.
        let stroke = self
            .writing_page()
            .and_then(|page| self.strokes_on(page).last());
        let style = self
            .pen
            .as_ref()
            .map_or_else(|| self.pen_style(), |p| p.style);
        let (min, max) = match style.brush {
            Brush::Fixed { width } => (width, width),
            Brush::PressurePen { min, max } => (min, max),
        };
        let zoom = self.view.zoom;
        let writing_dip = stroke.and_then(|s| {
            let pressure = s.samples().last()?.pressure;
            Some(f64::from(s.pipeline(self.pressure()).width(pressure)) * zoom)
        });
        PointerAppearance::Pen {
            min_dip: min * zoom,
            max_dip: max * zoom,
            writing_dip,
            rgb: style.rgb,
            opacity: style.opacity,
        }
    }
}
