//! An open document for viewing: page sizes and page images. Wraps MuPDF so the
//! window crate never touches it, and so a later reader (EPUB reflow, OCR text)
//! slots in behind the same calls.
//!
//! Owns: opening any MuPDF format (PDF, EPUB, XPS, CBZ, images) and rendering.
//! Does not own: caching rendered pages or deciding which ones to render.
//!
//! Reflowable formats (EPUB, MOBI, FB2) are laid out to a fixed page size on
//! open; changing that size later needs a re-layout, which is not done yet.

use mupdf::destination::DestinationKind;
use mupdf::{Colorspace, Document, Matrix};

/// Page size used to lay out reflowable books, in points (A5-ish, readable).
const BOOK_PAGE: (f32, f32) = (420.0, 595.0);
const BOOK_EM: f32 = 11.0;

pub struct Doc {
    inner: Document,
    sizes: Vec<(f32, f32)>,
    /// Top left of each page box, so text points line up with the rendered image.
    origins: Vec<(f32, f32)>,
}

/// One line of the table of contents: nesting depth (0 = top), title, the
/// 0-based page it points at (none when it points nowhere), and how far down
/// that page, in points, the heading sits (none when the file does not say).
#[derive(Debug, PartialEq)]
pub struct OutlineItem {
    pub level: usize,
    pub title: String,
    pub page: Option<usize>,
    pub top: Option<f32>,
}

/// An RGBA image, row-major, 4 bytes a pixel.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Doc {
    pub fn open(path: &str) -> crate::Result<Doc> {
        let mut inner = Document::open(path)?;
        if inner.is_reflowable()? {
            inner.layout(BOOK_PAGE.0, BOOK_PAGE.1, BOOK_EM)?;
        }
        let mut sizes = Vec::new();
        let mut origins = Vec::new();
        for i in 0..inner.page_count()? {
            let b = inner.load_page(i)?.bounds()?;
            sizes.push((b.x1 - b.x0, b.y1 - b.y0));
            origins.push((b.x0, b.y0));
        }
        Ok(Doc { inner, sizes, origins })
    }

    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    /// (width, height) of every page in points at zoom 1.0.
    pub fn page_sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }

    /// The table of contents (PDF bookmarks, EPUB navigation), flattened in
    /// reading order. An entry that points nowhere keeps `page: None`, so it is
    /// never mistaken for page 1.
    pub fn outline(&self) -> Vec<OutlineItem> {
        fn walk(doc: &Doc, items: &[mupdf::outline::Outline], level: usize, out: &mut Vec<OutlineItem>) {
            for o in items {
                let dest = o.dest.or_else(|| o.uri.as_deref().and_then(|u| doc.inner.resolve_link(u).ok().flatten()));
                let page = dest.map(|d| (d.loc.page_number as usize).min(doc.page_count().saturating_sub(1)));
                let top = dest.and_then(|d| match d.kind {
                    DestinationKind::XYZ { top, .. } | DestinationKind::FitH { top } | DestinationKind::FitBH { top } => top,
                    DestinationKind::FitR { top, .. } => Some(top),
                    _ => None,
                });
                out.push(OutlineItem { level, title: o.title.trim().to_string(), page, top });
                walk(doc, &o.down, level + 1, out);
            }
        }
        let mut out = Vec::new();
        if let Ok(items) = self.inner.outlines() {
            walk(self, &items, 0, &mut out);
        }
        out
    }

    /// Boxes (page points, origin top left) where `needle` occurs on `page`.
    /// Case-insensitive; a match that wraps onto a second line gives two boxes.
    pub fn search_page(&self, page: usize, needle: &str) -> crate::Result<Vec<mupdf::Rect>> {
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let tp = self.inner.load_page(page as i32)?.to_text_page(mupdf::text_page::TextPageFlags::empty())?;
        let (ox, oy) = self.origins[page];
        Ok(tp
            .search(needle)?
            .into_iter()
            .map(|q| {
                let r = mupdf::Rect::from(q);
                mupdf::Rect { x0: r.x0 - ox, y0: r.y0 - oy, x1: r.x1 - ox, y1: r.y1 - oy }
            })
            .collect())
    }

    /// The characters of a page with their boxes, for selecting and copying.
    pub fn page_text(&self, page: usize) -> crate::Result<crate::text::PageText> {
        crate::text::build(&self.inner, page, self.origins[page])
    }

    /// Render page `page` (0-based) at `scale` pixels per point.
    pub fn render(&self, page: usize, scale: f32) -> crate::Result<Image> {
        let p = self.inner.load_page(page as i32)?;
        let pix = p.to_pixmap(&Matrix::new_scale(scale, scale), &Colorspace::device_rgb(), false, false)?;
        let (width, height, n) = (pix.width() as usize, pix.height() as usize, pix.n() as usize);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for px in pix.samples().chunks_exact(n) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        Ok(Image { width, height, rgba })
    }
}

/// Recolour a page for dark mode: black pixels become `black_to`, white pixels
/// become `white_to`, greys in between mix the two. Colour is flattened to this
/// duotone on purpose; it matches Slate's "colorize pages" and keeps text crisp.
pub fn recolor(img: &mut Image, black_to: [u8; 3], white_to: [u8; 3]) {
    for px in img.rgba.chunks_exact_mut(4) {
        // Rec. 601 luma, integer.
        let l = (px[0] as u32 * 299 + px[1] as u32 * 587 + px[2] as u32 * 114) / 1000;
        for c in 0..3 {
            let (b, w) = (black_to[c] as u32, white_to[c] as u32);
            px[c] = ((b * (255 - l) + w * l) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recolor_maps_black_and_white_to_the_given_colours() {
        let mut img = Image { width: 2, height: 1, rgba: vec![0, 0, 0, 255, 255, 255, 255, 255] };
        recolor(&mut img, [200, 210, 220], [10, 20, 30]);
        assert_eq!(&img.rgba[0..3], &[200, 210, 220]); // black pixel
        assert_eq!(&img.rgba[4..7], &[10, 20, 30]); // white pixel
        assert_eq!(img.rgba[3], 255);
    }
}
