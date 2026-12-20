//! One open document and how it is being viewed: zoom, pages per row, which page
//! is current or selected, scroll requests, and the outline's folding and pin.
//! The window holds a list of these.
//!
//! Zoom is always the reader's. On Auto the number of pages per row follows the
//! zoom (zoom out and more pages fit a row, zoom in and fewer); with a number
//! chosen the columns stay and the pages just grow or shrink. Choosing a number
//! fits that many columns to the window once.

use std::path::PathBuf;

use slater_core::doc::{Doc, OutlineItem};
use slater_core::layout::{self, Arrange, Layout};
use slater_core::outline_view;

/// Room around the pages inside the scroll area, in points.
pub const PAD: f32 = 24.0;
pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 8.0;
/// Height reserved under each page of a grid for its number, in pixels.
pub const LABEL_PX: f32 = 18.0;
/// A heading jumped to lands this many pixels below the top of the view.
pub const HEADING_MARGIN_PX: f32 = 24.0;

/// What the next frame should do to the zoom.
#[derive(PartialEq, Clone, Copy)]
pub enum Fit {
    None,
    /// One page wide fills the window (first view of a file).
    Width,
    /// The current pages-per-row row fills the window (after choosing a count).
    Columns,
}

/// A request to scroll, applied by the page view next frame.
#[derive(Clone, Copy, PartialEq)]
pub enum Scroll {
    /// Put this y (points of content) at the top of the view.
    Top(f32),
    /// Put the top of this page at the top of the view (looked up after the
    /// layout is up to date, so it is right even when the layout just changed).
    Page(usize),
    /// Scroll only as far as needed to show this page's row.
    Reveal(usize),
}

pub struct Tab {
    pub id: u64,
    pub doc: Doc,
    pub path: PathBuf,
    /// Pixels per point at 100%.
    pub zoom: f32,
    /// Auto picks pages per row from the window width.
    pub auto_columns: bool,
    pub arrange: Arrange,
    pub layout: Layout,
    layout_key: (usize, usize, bool, u32),
    pub fit: Fit,
    pub scroll: Option<Scroll>,
    /// The page the view is on: the selected one while it is on screen in a
    /// grid, otherwise the first page of the row near the top of the view.
    pub current_page: usize,
    /// The page the reader clicked in a grid (stays current while on screen).
    pub selected: Option<usize>,
    pub outline: Vec<OutlineItem>,
    /// Whether each outline row's children are listed.
    pub open: Vec<bool>,
    pub filter: String,
    /// The outline row last clicked and the page it landed on; it stays the
    /// highlighted row until the view moves to another page.
    pub pin: Option<(usize, usize)>,
    pub page_box: String,
    /// The page the side panel last scrolled to, so it follows the view but not a click in itself.
    pub panel_seen: usize,
    /// Scroll offset and window height in pixels, as of the last frame.
    pub scroll_y: f32,
    pub view_h: f32,
}

impl Tab {
    pub fn open(id: u64, path: PathBuf, per_row: Option<usize>) -> slater_core::Result<Tab> {
        let doc = Doc::open(&path.to_string_lossy())?;
        let outline = doc.outline();
        let mut arrange = Arrange::default();
        if let Some(n) = per_row {
            arrange.per_row = n;
        }
        let open = vec![true; outline.len()];
        Ok(Tab {
            id,
            layout: layout::layout(doc.page_sizes(), arrange),
            layout_key: key(doc.page_count(), &arrange),
            doc,
            path,
            zoom: 1.0,
            auto_columns: per_row.is_none(),
            arrange,
            fit: if per_row.is_some() { Fit::Columns } else { Fit::Width },
            scroll: Some(Scroll::Top(0.0)),
            current_page: 0,
            selected: None,
            outline,
            open,
            filter: String::new(),
            pin: None,
            page_box: "1".into(),
            panel_seen: usize::MAX,
            scroll_y: 0.0,
            view_h: 0.0,
        })
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn is_grid(&self) -> bool {
        self.arrange.per_row >= 4
    }

    pub fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Choose a fixed pages-per-row count; the pages shrink to fit the window.
    pub fn set_per_row(&mut self, n: usize) {
        self.auto_columns = false;
        self.arrange.per_row = n;
        self.fit = Fit::Columns;
        self.scroll = Some(Scroll::Page(self.current_page));
    }

    /// Go to a page: a plain scroll in a column, select and reveal in a grid.
    pub fn go_to_page(&mut self, page: usize) {
        let page = page.min(self.doc.page_count().saturating_sub(1));
        if self.is_grid() {
            self.selected = Some(page);
            self.scroll = Some(Scroll::Reveal(page));
        } else {
            self.scroll = Some(Scroll::Page(page));
        }
        self.current_page = page;
    }

    /// Click an outline row: go to its page (and heading), and pin the row.
    pub fn go_to_outline(&mut self, row: usize) {
        let Some(item) = self.outline.get(row) else { return };
        let Some(page) = item.page else { return };
        if self.is_grid() {
            self.go_to_page(page);
        } else if let Some(p) = self.layout.pages.get(page) {
            let margin = HEADING_MARGIN_PX / self.zoom.max(MIN_ZOOM);
            let y = match item.top {
                Some(t) => (p.y + t - margin).max(p.y - layout::GAP),
                None => p.y,
            };
            self.scroll = Some(Scroll::Top(y));
            self.current_page = page;
        }
        self.pin = Some((row, page));
    }

    /// The one outline row to highlight: the clicked row while still on its
    /// page, otherwise the entry the current page falls under.
    pub fn outline_row(&self) -> Option<usize> {
        match self.pin {
            Some((row, page)) if page == self.current_page && row < self.outline.len() => Some(row),
            _ => outline_view::current_row(&self.outline, self.current_page),
        }
    }

    /// Recompute pages per row, the grid zoom and the page rectangles, then apply
    /// a pending fit. `avail` is the width of the page area in pixels.
    pub fn update_layout(&mut self, avail: f32) {
        let inner = (avail - 2.0 * PAD).max(1.0);
        if self.auto_columns {
            let before = self.arrange.per_row;
            self.arrange.per_row = layout::auto_per_row(self.doc.page_sizes(), inner, self.zoom);
            if before != self.arrange.per_row && self.scroll.is_none() {
                // Rows re-flow; keep the page you were on in view.
                self.scroll = Some(Scroll::Page(self.current_page));
            }
        }
        self.arrange.label = if self.is_grid() { LABEL_PX / self.zoom } else { 0.0 };
        self.relayout();
        // A chosen count is fitted once: the width of the columns does not depend on the room for numbers.
        match std::mem::replace(&mut self.fit, Fit::None) {
            Fit::None => {}
            Fit::Width => {
                let widest = self.doc.page_sizes().iter().map(|s| s.0).fold(0.0, f32::max);
                if widest > 0.0 {
                    self.set_zoom(inner / widest);
                }
            }
            Fit::Columns => {
                if self.layout.width > 0.0 {
                    self.set_zoom(inner / self.layout.width);
                }
            }
        }
    }

    fn relayout(&mut self) {
        let k = key(self.doc.page_count(), &self.arrange);
        if k != self.layout_key {
            self.layout = layout::layout(self.doc.page_sizes(), self.arrange);
            self.layout_key = k;
        }
    }

    /// Which page the view is on, from where it is scrolled (`scroll_y` pixels).
    /// Called by the page view after it has drawn.
    pub fn update_current(&mut self) {
        let z = self.zoom.max(MIN_ZOOM);
        let top = ((self.scroll_y - PAD) / z).max(0.0);
        let bottom = (self.scroll_y + self.view_h - PAD) / z;
        if self.is_grid() {
            if let Some(s) = self.selected.filter(|&s| self.row_overlaps(s, top, bottom)) {
                self.current_page = s;
                return;
            }
        }
        // Probe a little below the top edge, but no deeper than half a row.
        let first = layout::page_at(&self.layout, top);
        let row_h = self.layout.pages.get(first).map_or(0.0, |p| p.h);
        let probe = top + (self.view_h * 0.3 / z).min(row_h * 0.5);
        self.current_page = layout::page_at(&self.layout, probe);
    }

    fn row_overlaps(&self, page: usize, top: f32, bottom: f32) -> bool {
        self.layout.pages.get(page).is_some_and(|p| p.y + p.h > top && p.y < bottom)
    }
}

fn key(count: usize, a: &Arrange) -> (usize, usize, bool, u32) {
    (count, a.per_row, a.cover_alone, a.label.to_bits())
}
