//! One open document and how it is being viewed: zoom, pages per row, which page
//! is current or selected, scroll requests, and the outline's folding and pin.
//! The window holds a list of these.
//!
//! Zoom is always the reader's. On Auto the number of pages per row follows the
//! zoom (zoom out and more pages fit a row, zoom in and fewer); with a number
//! chosen the columns stay and the pages just grow or shrink. Choosing a number
//! fits that many columns to the window once.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::Pos2;
use slater_core::doc::{Doc, OutlineItem};
use slater_core::layout::{self, Arrange, Layout};
use slater_core::outline_view;
use slater_core::prefs::Place;
use slater_core::text::PageText;
use slater_core::Rect;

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
    /// One page, or a spread, fits the window whole (width and height), as Darkline's "fit page".
    Page,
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
    /// Scroll to this offset in pixels (x, y): a zoom keeping the point under the pointer still.
    At(f32, f32),
}

/// A text selection inside one page: insertion points where the drag began and where it is.
#[derive(Clone, Copy)]
pub struct Sel {
    pub page: usize,
    pub anchor: usize,
    pub head: usize,
}

/// A search of the document: pages are searched a few per frame so the window never stalls.
#[derive(Default)]
pub struct Find {
    pub needle: String,
    /// The needle the hits belong to; a difference starts a new search.
    searched: String,
    /// (page, box in page points), in page order.
    pub hits: Vec<(usize, Rect)>,
    next_page: usize,
    pub current: Option<usize>,
    jumped: bool,
    /// Put the cursor in the box on the next frame.
    pub focus: bool,
}

/// Pages searched per frame.
const FIND_BATCH: usize = 8;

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
    /// Characters of the pages looked at, read on first use.
    texts: HashMap<usize, PageText>,
    pub sel: Option<Sel>,
    pub find: Option<Find>,
    /// Pages with no text, which OCR would read.
    pub scans: crate::ocr_job::Scans,
    /// The page the side panel last scrolled to, so it follows the view but not a click in itself.
    pub panel_seen: usize,
    /// Scroll offset, size and screen position of the page area in pixels, as of the last frame.
    pub scroll_y: f32,
    pub scroll_x: f32,
    pub view_h: f32,
    pub view_w: f32,
    pub view_origin: Pos2,
    /// When the layout last changed by zooming (seconds), so a run of wheel notches steps once each pause.
    last_step: f64,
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
            path: path.clone(),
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
            texts: HashMap::new(),
            sel: None,
            find: None,
            scans: crate::ocr_job::Scans::start(&path),
            panel_seen: usize::MAX,
            scroll_y: 0.0,
            scroll_x: 0.0,
            view_h: 0.0,
            view_w: 0.0,
            view_origin: Pos2::ZERO,
            last_step: -1.0,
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
        self.fit = match n {
            1 => Fit::Width,
            2 => Fit::Page,
            _ => Fit::Columns,
        };
        self.scroll = Some(Scroll::Page(self.current_page));
    }

    /// The characters of `page`, read from the file the first time they are needed.
    pub fn text(&mut self, page: usize) -> &PageText {
        let doc = &self.doc;
        self.texts.entry(page).or_insert_with(|| doc.page_text(page).unwrap_or_default())
    }

    /// Boxes (page points) to highlight on `page` for the current selection.
    pub fn selection_rects(&mut self, page: usize) -> Vec<Rect> {
        match self.sel.filter(|s| s.page == page) {
            Some(s) => self.text(page).rects(PageText::range(s.anchor, s.head)),
            None => Vec::new(),
        }
    }

    /// The selected text, if any.
    pub fn selected_text(&mut self) -> Option<String> {
        let s = self.sel.filter(|s| s.anchor != s.head)?;
        Some(self.text(s.page).text(PageText::range(s.anchor, s.head)))
    }

    /// Where this file was left, to resume there next time.
    pub fn place(&self) -> Place {
        Place { path: self.path.to_string_lossy().into_owned(), page: self.current_page, zoom: self.zoom, per_row: self.arrange.per_row, auto: self.auto_columns }
    }

    /// Resume at a remembered place.
    pub fn restore(&mut self, p: &Place) {
        self.arrange.per_row = p.per_row;
        self.auto_columns = p.auto;
        self.zoom = p.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.fit = Fit::None;
        self.current_page = p.page.min(self.doc.page_count().saturating_sub(1));
        self.scroll = Some(Scroll::Page(self.current_page));
    }

    /// Open the find bar (or put the cursor back in it).
    /// Whether the search has gone through every page.
    pub fn find_done(&self) -> bool {
        self.find.as_ref().is_some_and(|f| f.next_page >= self.doc.page_count())
    }

    pub fn find_open(&mut self) {
        self.find.get_or_insert_with(Find::default).focus = true;
    }

    /// Search a few more pages, and jump to the first hit once there is one.
    /// True while there is more to do (the caller asks for another frame).
    pub fn find_step(&mut self) -> bool {
        let Some(f) = self.find.as_mut() else { return false };
        if f.needle != f.searched {
            f.searched = f.needle.clone();
            f.hits.clear();
            (f.next_page, f.current, f.jumped) = (0, None, false);
        }
        let count = self.doc.page_count();
        if f.searched.is_empty() {
            return false;
        }
        let end = (f.next_page + FIND_BATCH).min(count);
        for page in f.next_page..end {
            for r in self.doc.search_page(page, &f.searched).unwrap_or_default() {
                f.hits.push((page, r));
            }
        }
        f.next_page = end;
        if !f.jumped && !f.hits.is_empty() {
            f.jumped = true;
            // The first hit on or after the page being read, else the first of all.
            let at = f.hits.iter().position(|h| h.0 >= self.current_page).unwrap_or(0);
            self.find_go(at);
        }
        self.find.as_ref().is_some_and(|f| f.next_page < count)
    }

    /// Make hit `i` the current one and bring it into view.
    pub fn find_go(&mut self, i: usize) {
        let Some(f) = self.find.as_mut() else { return };
        let Some(&(page, r)) = f.hits.get(i) else { return };
        f.current = Some(i);
        if self.is_grid() {
            self.go_to_page(page);
        } else if let Some(p) = self.layout.pages.get(page) {
            // A little above the hit, so it is not pinned to the very top.
            self.scroll = Some(Scroll::Top(p.y + (r.y0 - 80.0 / self.zoom.max(MIN_ZOOM)).max(0.0)));
            self.current_page = page;
        }
    }

    /// Step to the next or previous hit, wrapping round.
    pub fn find_move(&mut self, forward: bool) {
        let Some(f) = self.find.as_ref() else { return };
        let n = f.hits.len();
        if n == 0 {
            return;
        }
        let cur = f.current.unwrap_or(if forward { n - 1 } else { 0 });
        self.find_go(if forward { (cur + 1) % n } else { (cur + n - 1) % n });
    }

    /// Boxes to highlight on `page`, and whether each is the current hit.
    pub fn find_rects(&self, page: usize) -> Vec<(Rect, bool)> {
        let Some(f) = self.find.as_ref() else { return Vec::new() };
        let from = f.hits.partition_point(|h| h.0 < page);
        f.hits[from..].iter().enumerate().take_while(|(_, h)| h.0 == page).map(|(k, h)| (h.1, f.current == Some(from + k))).collect()
    }

    /// Double-click on a page of a multi-page view: that page alone at 100%.
    pub fn open_single(&mut self, page: usize) {
        self.arrange.per_row = 1;
        self.fit = Fit::None;
        self.zoom = 1.0;
        self.selected = None;
        self.sel = None;
        self.current_page = page;
        self.scroll = Some(Scroll::Page(page));
    }

    /// Page Down / Page Up. A page that fits the window moves to the next row of
    /// pages; a taller one (or a grid) scrolls by nine tenths of the window.
    pub fn page_step(&mut self, forward: bool) {
        let n = self.arrange.per_row.max(1);
        let cur = self.current_page;
        let row_h = self.layout.pages.get(cur).map_or(0.0, |p| p.h) * self.zoom;
        if !self.is_grid() && row_h <= self.view_h {
            let to = if forward { cur + n } else { cur.saturating_sub(n) };
            self.go_to_page(to);
        } else {
            let d = self.view_h * 0.9;
            let y = if forward { self.scroll_y + d } else { (self.scroll_y - d).max(0.0) };
            self.scroll = Some(Scroll::At(self.scroll_x, y));
        }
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
            Fit::Page => {
                let z = self.fit_page(self.arrange.per_row);
                self.set_zoom(z);
            }
        }
    }

    /// The zoom at which `n` pages per row fill the window: a column or a spread
    /// whole (width and height of the current page), a grid by its width.
    fn fit_page(&self, n: usize) -> f32 {
        let sizes = self.doc.page_sizes();
        let col_w = sizes.iter().map(|s| s.0).fold(1.0, f32::max);
        let width = n as f32 * col_w + (n - 1) as f32 * layout::GAP;
        let zw = (self.view_w - 2.0 * PAD).max(1.0) / width;
        if n >= 4 {
            return zw;
        }
        // The row holding the current page: its tallest page decides the height.
        let first = self.current_page / n * n;
        let h = sizes.get(first..(first + n).min(sizes.len())).unwrap_or_default().iter().map(|s| s.1).fold(1.0, f32::max);
        zw.min((self.view_h - 2.0 * PAD).max(1.0) / h)
    }

    /// Zoom by factor `f` about `anchor` (a point in the page area, or its middle).
    ///
    /// Auto moves along a ladder as Darkline's does: a column zooms freely down to
    /// its fit-page size, below that it becomes a spread, then 4, 8 and 16 per row,
    /// each fitted to the window, so no gap is left at the edges; zooming in climbs
    /// back. With a count chosen the columns stay and only the zoom changes.
    pub fn zoom_by(&mut self, f: f32, anchor: Option<Pos2>, now: f64) {
        let (z, n, up) = (self.zoom, self.arrange.per_row, f > 1.0);
        let free = |me: &mut Tab, nz: f32| me.free_zoom(nz, anchor);
        if !self.auto_columns || self.view_w <= 0.0 {
            return free(self, z * f);
        }
        let can_step = now - self.last_step > 0.2;
        match n {
            1 => {
                let single = self.fit_page(1);
                if up {
                    free(self, z * f);
                } else if z > single * 1.01 {
                    free(self, (z * f).max(single));
                } else if can_step {
                    self.rearrange(2, now);
                }
            }
            2 => {
                let spread = self.fit_page(2);
                if z > spread * 1.01 {
                    free(self, if up { z * f } else { (z * f).max(spread) });
                } else if can_step {
                    self.rearrange(if up { 1 } else { 4 }, now);
                }
            }
            _ => {
                let to = if up { n / 2 } else { (n * 2).min(16) };
                if to != n && can_step {
                    self.rearrange(to, now);
                }
            }
        }
    }

    /// Show `n` pages per row fitted to the window, keeping the current page in view.
    fn rearrange(&mut self, n: usize, now: f64) {
        self.arrange.per_row = n;
        self.fit = if n >= 4 { Fit::Columns } else { Fit::Page };
        self.scroll = Some(Scroll::Page(self.current_page));
        self.last_step = now;
    }

    /// Set the zoom, keeping the content under `anchor` where it is on screen.
    fn free_zoom(&mut self, nz: f32, anchor: Option<Pos2>) {
        let old = self.zoom.max(MIN_ZOOM);
        self.set_zoom(nz);
        if (self.zoom - old).abs() < f32::EPSILON {
            return;
        }
        let p = anchor.map_or((self.view_w / 2.0, self.view_h / 2.0), |a| (a.x - self.view_origin.x, a.y - self.view_origin.y));
        let (cx, cy) = ((self.scroll_x + p.0 - PAD) / old, (self.scroll_y + p.1 - PAD) / old);
        self.scroll = Some(Scroll::At((cx * self.zoom + PAD - p.0).max(0.0), (cy * self.zoom + PAD - p.1).max(0.0)));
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
