//! Where each page sits in the scrolling view. Pure arithmetic: no UI, no PDF.
//!
//! Owns: turning page sizes plus a pages-per-row choice into page rectangles, and
//! picking the pages-per-row count for Auto. Does not own: drawing or scrolling.
//!
//! Units are points at zoom 1.0; multiply by the zoom to get screen pixels.
//! Rows are as tall as their tallest page, columns as wide as the widest page, so
//! a mixed-size document stays on a grid. `cover_alone` puts page 1 by itself on
//! the right of the first row, as a book's cover sits; it only matters with more
//! than one page per row.

/// The choices in the Pages per row panel besides Auto.
pub const PER_ROW_CHOICES: [usize; 5] = [1, 2, 4, 8, 16];

/// Gap between pages and rows, in points.
pub const GAP: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrange {
    /// Pages per row; 1 means a single column.
    pub per_row: usize,
    pub cover_alone: bool,
    /// Room under every page, in points, for its number (the app sets this in
    /// grid views, where pages are numbered; 0 elsewhere).
    pub label: f32,
}

impl Default for Arrange {
    fn default() -> Self {
        Arrange { per_row: 1, cover_alone: false, label: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, PartialEq)]
pub struct Layout {
    pub pages: Vec<PageRect>,
    pub width: f32,
    pub height: f32,
}

/// (row, column) of every page.
fn slots(count: usize, a: Arrange) -> Vec<(usize, usize)> {
    let cols = a.per_row.max(1);
    let cover = a.cover_alone && cols > 1;
    (0..count)
        .map(|i| {
            match (cover, i) {
                (true, 0) => (0, cols - 1),
                (true, _) => ((i - 1) / cols + 1, (i - 1) % cols),
                (false, _) => (i / cols, i % cols),
            }
        })
        .collect()
}

/// Lay out pages of `sizes` (width, height in points) at zoom 1.0.
pub fn layout(sizes: &[(f32, f32)], a: Arrange) -> Layout {
    let cols = a.per_row.max(1);
    let slots = slots(sizes.len(), a);
    let rows = slots.iter().map(|s| s.0 + 1).max().unwrap_or(0);
    let col_w = sizes.iter().map(|s| s.0).fold(0.0, f32::max);
    let mut row_h = vec![0.0f32; rows];
    for (&(row, _), &(_, h)) in slots.iter().zip(sizes) {
        row_h[row] = row_h[row].max(h);
    }
    let mut tops = Vec::with_capacity(rows);
    let mut y = 0.0;
    for h in &row_h {
        tops.push(y);
        y += h + a.label + GAP;
    }
    let pages = slots
        .iter()
        .zip(sizes)
        .map(|(&(row, col), &(w, h))| PageRect {
            // Centre a narrow page in its column.
            x: col as f32 * (col_w + GAP) + (col_w - w) / 2.0,
            y: tops[row] + (row_h[row] - h) / 2.0,
            w,
            h,
        })
        .collect();
    Layout {
        pages,
        width: cols as f32 * col_w + (cols - 1) as f32 * GAP,
        height: (y - GAP).max(0.0),
    }
}

/// Auto: the most pages per row, from the allowed choices, that still fit
/// `avail_width` pixels at `zoom` without overflowing sideways. Never below 1.
pub fn auto_per_row(sizes: &[(f32, f32)], avail_width: f32, zoom: f32) -> usize {
    let col_w = sizes.iter().map(|s| s.0).fold(0.0, f32::max) * zoom;
    if col_w <= 0.0 {
        return 1;
    }
    PER_ROW_CHOICES
        .iter()
        .copied()
        .filter(|&n| n as f32 * col_w + (n - 1) as f32 * GAP * zoom <= avail_width)
        .max()
        .unwrap_or(1)
}

/// The first page of the row that contains content y (points). Above the
/// first row it is page 0; below the last, the first page of the last row.
pub fn page_at(l: &Layout, y: f32) -> usize {
    let mut best: Option<(f32, usize)> = None;
    for (i, p) in l.pages.iter().enumerate() {
        if p.y <= y && best.is_none_or(|(by, _)| p.y > by) {
            best = Some((p.y, i));
        }
    }
    best.map_or(0, |(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: (f32, f32) = (595.0, 842.0);

    #[test]
    fn one_column_stacks_pages() {
        let l = layout(&[A4, A4, A4], Arrange::default());
        assert_eq!(l.pages[0].y, 0.0);
        assert_eq!(l.pages[1].y, 842.0 + GAP);
        assert_eq!(l.width, 595.0);
        assert_eq!(l.height, 3.0 * 842.0 + 2.0 * GAP);
    }

    #[test]
    fn two_per_row_fills_left_to_right() {
        let a = Arrange { per_row: 2, ..Arrange::default() };
        let l = layout(&[A4; 3], a);
        assert_eq!(l.pages[0].x, 0.0);
        assert_eq!(l.pages[1].x, 595.0 + GAP);
        assert_eq!((l.pages[2].x, l.pages[2].y), (0.0, 842.0 + GAP));
    }

    #[test]
    fn label_room_is_added_under_every_row() {
        let a = Arrange { per_row: 2, label: 10.0, ..Arrange::default() };
        let l = layout(&[A4; 4], a);
        assert_eq!(l.pages[2].y, 842.0 + 10.0 + GAP);
        assert_eq!(l.height, 2.0 * 842.0 + 2.0 * 10.0 + GAP);
    }

    #[test]
    fn cover_alone_sits_on_the_right_of_row_one() {
        let a = Arrange { per_row: 2, cover_alone: true, ..Arrange::default() };
        let l = layout(&[A4; 4], a);
        assert_eq!(l.pages[0].x, 595.0 + GAP); // right
        assert_eq!(l.pages[0].y, 0.0);
        assert_eq!((l.pages[1].x, l.pages[1].y), (0.0, 842.0 + GAP)); // row 2, left
        assert_eq!(l.pages[2].x, 595.0 + GAP);
    }

    #[test]
    fn cover_does_nothing_with_one_per_row() {
        let a = Arrange { per_row: 1, cover_alone: true, ..Arrange::default() };
        assert_eq!(layout(&[A4; 3], a), layout(&[A4; 3], Arrange::default()));
    }

    #[test]
    fn narrow_pages_centre_in_their_column() {
        let l = layout(&[(600.0, 800.0), (400.0, 500.0)], Arrange::default());
        assert_eq!(l.pages[1].x, 100.0);
        let a = Arrange { per_row: 2, ..Arrange::default() };
        let l = layout(&[(600.0, 800.0), (400.0, 500.0)], a);
        assert_eq!(l.pages[1].y, 150.0); // centred on the taller page's row
    }

    #[test]
    fn auto_picks_the_most_that_fit() {
        // 595 wide at 0.5 zoom is ~298 px a page (plus 6 px gaps).
        assert_eq!(auto_per_row(&[A4], 1000.0, 0.5), 2); // 2 fit (601 px), 4 do not (1202)
        assert_eq!(auto_per_row(&[A4], 3000.0, 0.5), 8); // 8 fit (2422), 16 do not (4850)
        assert_eq!(auto_per_row(&[A4], 5000.0, 0.5), 16);
        assert_eq!(auto_per_row(&[A4], 100.0, 1.0), 1); // never below one
        assert_eq!(auto_per_row(&[], 800.0, 1.0), 1);
    }

    #[test]
    fn empty_document_has_no_size() {
        let l = layout(&[], Arrange::default());
        assert!(l.pages.is_empty());
        assert_eq!((l.width, l.height), (0.0, 0.0));
    }

    #[test]
    fn page_at_finds_the_row() {
        let l = layout(&[A4; 3], Arrange::default());
        assert_eq!(page_at(&l, -50.0), 0);
        assert_eq!(page_at(&l, 900.0), 1);
        assert_eq!(page_at(&l, 99999.0), 2);
    }
}
