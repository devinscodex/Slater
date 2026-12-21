//! Checking an assembled file against its sources, page by page, with MuPDF as the
//! independent reader: every output page must look exactly like the page it was
//! picked from (turned, if it was rotated), and every inserted blank must be white.
//!
//! This is the same idea as the redaction gate: do not trust the writer, render the
//! result and compare.

use std::path::Path;

use crate::assemble::Pick;
use crate::doc::{Doc, Image};

#[derive(Debug, Default, PartialEq)]
pub struct Verified {
    pub pages_checked: usize,
    /// 0-based output pages that do not match their source.
    pub mismatched: Vec<usize>,
}

impl Verified {
    pub fn ok(&self) -> bool {
        self.mismatched.is_empty()
    }
}

/// Turn an image clockwise by `deg` (a multiple of 90).
pub(crate) fn rotate_cw(img: &Image, deg: i64) -> Image {
    let (w, h) = (img.width, img.height);
    match deg.rem_euclid(360) {
        90 => remap(img, h, w, |x, y| (y, h - 1 - x)),
        180 => remap(img, w, h, |x, y| (w - 1 - x, h - 1 - y)),
        270 => remap(img, h, w, |x, y| (w - 1 - y, x)),
        _ => Image { width: w, height: h, rgba: img.rgba.clone() },
    }
}

/// Build an image of `nw` x `nh` where each output pixel (x, y) copies the source pixel `from(x, y)`.
fn remap(src: &Image, nw: usize, nh: usize, from: impl Fn(usize, usize) -> (usize, usize)) -> Image {
    let mut rgba = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = from(x, y);
            let i = (sy * src.width + sx) * 4;
            rgba.extend_from_slice(&src.rgba[i..i + 4]);
        }
    }
    Image { width: nw, height: nh, rgba }
}

/// At most 1% of pixels differ by more than a quarter of the range.
fn nearly(a: &Image, b: &Image) -> bool {
    let off = a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).filter(|(p, q)| (0..3).any(|c| p[c].abs_diff(q[c]) > 64)).count();
    off * 100 <= a.rgba.len() / 4
}

/// Render both and compare at 72 dpi.
pub fn verify(sources: &[&Path], picks: &[Pick], out: &Path) -> crate::Result<Verified> {
    let src_docs: Vec<Doc> = sources.iter().map(|p| Doc::open(&p.to_string_lossy())).collect::<Result<_, _>>()?;
    let out_doc = Doc::open(&out.to_string_lossy())?;
    if out_doc.page_count() != picks.len() {
        return Err(format!("output has {} pages, expected {}", out_doc.page_count(), picks.len()).into());
    }
    let mut v = Verified::default();
    for (i, pick) in picks.iter().enumerate() {
        let got = out_doc.render(i, 1.0)?;
        let same = match *pick {
            Pick::Blank => got.rgba.chunks_exact(4).all(|p| p[..3] == [255, 255, 255]),
            Pick::Page { src, page, rotate } => {
                // A page that already carried a /Rotate renders turned; the added rotation is on top of that.
                let want = rotate_cw(&src_docs[src].render(page, 1.0)?, rotate);
                let size = got.width == want.width && got.height == want.height;
                // Unturned pages must match exactly. A turned page is drawn again by MuPDF, not
                // rotated pixel by pixel, so glyph edges differ slightly: allow a hair of that.
                size && if rotate.rem_euclid(360) == 0 { got.rgba == want.rgba } else { nearly(&got, &want) }
            }
        };
        v.pages_checked += 1;
        if !same {
            v.mismatched.push(i);
        }
    }
    Ok(v)
}
