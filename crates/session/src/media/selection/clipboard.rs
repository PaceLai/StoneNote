use super::*;
use stonenote_core::Fragment;

pub struct CutGuard {
    layout: u64,
    state: u64,
    page: usize,
    items: Vec<Element>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Destination {
    layout: u64,
    page: usize,
    center: Point,
    zoom: f64,
    explicit: bool,
}

impl Session {
    fn clipboard_ready(&self) -> bool {
        self.active_pointer.is_none()
            && !self.canvas().has_contact()
            && !self.paper.open()
            && !self.transforming()
            && self.selection.lasso.is_none()
    }
    pub fn copy_selection(&mut self) -> Option<(Fragment, CutGuard)> {
        if !self.clipboard_ready() {
            return None;
        }
        let c = self.selection.chosen.as_ref()?;
        let guard = CutGuard {
            layout: self.canvas().layout().id(),
            state: self.canvas().content_state(),
            page: c.page,
            items: c.items.clone(),
        };
        Some((self.current.canvas.copy_elements(c.page, &c.items)?, guard))
    }
    /// Only after the OS has accepted both representations. Never delete
    /// a newly selected or changed element after a slow export.
    pub fn finish_cut(&mut self, g: &CutGuard) -> bool {
        if !self.clipboard_ready()
            || self.canvas().layout().id() != g.layout
            || self.canvas().content_state() != g.state
            || self.selected_elements() != g.items
            || !self
                .current
                .canvas
                .edit_elements(g.page, &g.items, ElementEdit::Delete)
        {
            return false;
        }
        self.deselect();
        self.request_redraw();
        true
    }
    pub fn paste_target(&self, extent: Point, at: Option<Point>) -> Option<Destination> {
        if !self.clipboard_ready() || !extent.iter().all(|v| v.is_finite() && *v > 0.) {
            return None;
        }
        let c = self.canvas();
        let layout = c.layout();
        let page = match at {
            Some(p) => layout.hit(c.view.world(p))?,
            None => layout.nearest(c.view.world(extent.map(|v| v * 0.5))[1]),
        };
        let paper = layout.page(page);
        let view = paper.map_or(c.view, |r| r.local_view(c.view));
        let center = if let Some(p) = at {
            view.world(p)
        } else {
            let mut a = view.origin;
            let mut b = view.world(extent);
            if let Some(r) = paper {
                for i in 0..2 {
                    a[i] = a[i].max(0.);
                    b[i] = b[i].min(r.size[i]);
                    if b[i] <= a[i] {
                        a[i] = 0.;
                        b[i] = r.size[i];
                    }
                }
            }
            std::array::from_fn(|i| (a[i] + b[i]) * 0.5)
        };
        Some(Destination {
            layout: layout.id(),
            page,
            center,
            zoom: view.zoom,
            explicit: at.is_some(),
        })
    }
    pub fn paste(&mut self, dest: Destination, key: &str, f: &Fragment) -> bool {
        if !self.clipboard_ready() || dest.layout != self.canvas().layout().id() {
            return false;
        }
        let Some([lo, hi]) = f.bounds(self.canvas().pressure()) else {
            return false;
        };
        let n = match &self.selection.last_paste {
            Some((k, t, n)) if k == key && *t == dest && !dest.explicit => (n + 1) % 10,
            _ => 0,
        };
        let size = sub(hi, lo);
        let mut center = dest.center.map(|x| x + 16. * f64::from(n) / dest.zoom);
        let mut scale = 1.;
        if let Some(r) = self.canvas().layout().page(dest.page) {
            let fit = (r.size[0] / size[0]).min(r.size[1] / size[1]);
            if fit < 1. {
                scale = fit * 0.95;
            }
            for i in 0..2 {
                let half = (size[i] * scale * 0.5).min(r.size[i] * 0.5);
                center[i] = center[i].max(half).min(r.size[i] - half);
            }
        }
        let pivot = std::array::from_fn(|i| lo[i] + size[i] * 0.5);
        let Some(t) = Transform::around(pivot, scale, 0., sub(center, pivot)) else {
            return false;
        };
        let Some(ids) = self.current.canvas.paste_elements(dest.page, f, t) else {
            return false;
        };
        self.set_selecting(true);
        self.selection.options.operation = Operation::Replace;
        self.selection.last_paste = Some((key.to_owned(), dest, n));
        let hit = ids.into_iter().collect();
        if !self.allowed(dest.page, &hit) {
            self.selection.options.types = 7;
        }
        self.build_selection(dest.page, hit, None);
        true
    }
}
