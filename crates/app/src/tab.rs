//! One open document and how it is being viewed: zoom, pages per row, scroll
//! targets, outline. The window holds a list of these.

use std::path::PathBuf;

use slater_core::doc::{Doc, OutlineItem};
use slater_core::layout::{self, Arrange, Layout};

/// Room around the pages inside the scroll area, in points.
pub const PAD: f32 = 24.0;
pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 8.0;

/// What the next frame should do to the zoom.
#[derive(PartialEq, Clone, Copy)]
pub enum Fit {
    None,
    /// One page wide fills the window (first view of a file).
    Width,
    /// The current pages-per-row grid fills the window (after choosing a count).
    Columns,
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
    layout_key: (usize, Arrange),
    pub fit: Fit,
    /// Content y (points) to scroll to next frame.
    pub jump_to: Option<f32>,
    pub current_page: usize,
    pub outline: Vec<OutlineItem>,
    pub page_box: String,
}

impl Tab {
    pub fn open(id: u64, path: PathBuf) -> slater_core::Result<Tab> {
        let doc = Doc::open(&path.to_string_lossy())?;
        let outline = doc.outline();
        let arrange = Arrange::default();
        Ok(Tab {
            id,
            layout: layout::layout(doc.page_sizes(), arrange),
            layout_key: (doc.page_count(), arrange),
            doc,
            path,
            zoom: 1.0,
            auto_columns: true,
            arrange,
            fit: Fit::Width,
            jump_to: Some(0.0),
            current_page: 0,
            outline,
            page_box: "1".into(),
        })
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Choose a fixed pages-per-row count; the pages shrink to fit the window.
    pub fn set_per_row(&mut self, n: usize) {
        self.auto_columns = false;
        self.arrange.per_row = n;
        self.fit = Fit::Columns;
    }

    /// Recompute Auto's pages per row and the page rectangles when needed, then
    /// apply a pending fit. `avail` is the width of the page area in pixels.
    pub fn update_layout(&mut self, avail: f32) {
        if self.auto_columns {
            self.arrange.per_row = layout::auto_per_row(self.doc.page_sizes(), avail - 2.0 * PAD, self.zoom);
        }
        let key = (self.doc.page_count(), self.arrange);
        if key != self.layout_key {
            self.layout = layout::layout(self.doc.page_sizes(), self.arrange);
            self.layout_key = key;
        }
        let inner = avail - 2.0 * PAD;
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
                    // Keep the same page at the top after the pages change size.
                    self.jump_to = self.layout.pages.get(self.current_page).map(|p| p.y);
                }
            }
        }
    }
}
