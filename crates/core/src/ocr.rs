//! OCR: recognise the text in scanned pages and write it back into the PDF as an
//! invisible text layer, so search, selection and copy work on a scan, in Slater
//! and in every other reader.
//!
//! Owns: choosing which pages need OCR, mapping recognised words from image pixels
//! to PDF page points, and writing them as render-mode-3 (invisible) text. Does not
//! own: the recogniser itself. `ocr_pdf` takes it as a function from a page image to
//! words, so any engine can be plugged in; none is chosen yet (see ROADMAP.md).
//!
//! Limits: the layer is Helvetica in WinAnsi, so characters outside Latin-1 are
//! dropped from the hidden text (the page image is untouched); rotated pages are
//! skipped and counted.
//!
//! Invariant: the output is a copy; the source is never modified, and the copy is
//! written to a temporary name and renamed into place.

use std::path::Path;

use lopdf::{dictionary, Document, Object};

use crate::doc::{Doc, Image};

/// Pixels per point the pages are rendered at for recognition (2 = 144 dpi).
pub const OCR_SCALE: f32 = 2.0;

/// Page-dictionary key written on pages Slater has already read.
const MARK: &[u8] = b"SlaterOcr";

/// A page with fewer characters than this has no text layer worth keeping.
const HAS_TEXT: usize = 20;

/// One recognised word: its text and its box in image pixels (x, y, width, height).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: [f32; 4],
}

/// The words of one page and the scale of the image they were read from.
pub struct PageWords {
    pub page: usize,
    /// Image pixels per PDF point.
    pub scale: f32,
    pub words: Vec<Word>,
}

#[derive(Debug, PartialEq)]
pub struct OcrStats {
    pub pages_read: usize,
    pub pages_with_text: usize,
    pub pages_skipped: usize,
    pub words: usize,
}

/// OCR every page of `src` that has no text of its own, and write `out`.
pub fn ocr_pdf(src: &Path, out: &Path, recognize: &dyn Fn(&Image) -> crate::Result<Vec<Word>>) -> crate::Result<OcrStats> {
    let doc = Doc::open(&src.to_string_lossy())?;
    let done = marked_pages(src)?;
    let mut pages = Vec::new();
    let mut stats = OcrStats { pages_read: 0, pages_with_text: 0, pages_skipped: 0, words: 0 };
    for page in 0..doc.page_count() {
        if done.contains(&page) || doc.page_text(page)?.chars.len() >= HAS_TEXT {
            stats.pages_with_text += 1;
            continue;
        }
        let words = recognize(&doc.render(page, OCR_SCALE)?)?;
        stats.pages_read += 1;
        stats.words += words.len();
        pages.push(PageWords { page, scale: OCR_SCALE, words });
    }
    stats.pages_skipped = write_layer(src, out, &pages)?;
    Ok(stats)
}

/// 0-based pages of `src` that OCR would read: no text of their own and no Slater mark.
/// The window uses it to show which pages are scans and whether OCR is worth offering.
pub fn pages_needing_ocr(src: &Path) -> crate::Result<Vec<usize>> {
    let doc = Doc::open(&src.to_string_lossy())?;
    let done = marked_pages(src)?;
    let mut out = Vec::new();
    for page in 0..doc.page_count() {
        if !done.contains(&page) && doc.page_text(page)?.chars.len() < HAS_TEXT {
            out.push(page);
        }
    }
    Ok(out)
}

/// 0-based indices of pages that carry Slater's own OCR mark.
fn marked_pages(src: &Path) -> crate::Result<std::collections::HashSet<usize>> {
    let pdf = Document::load(src)?;
    Ok(pdf
        .get_pages()
        .into_iter()
        .filter(|(_, id)| pdf.get_object(*id).ok().and_then(|o| o.as_dict().ok()).is_some_and(|d| d.has(MARK)))
        .map(|(n, _)| n as usize - 1)
        .collect())
}

/// Add the words as invisible text over each page and save to `out`. Returns how
/// many pages were skipped because they are rotated.
pub fn write_layer(src: &Path, out: &Path, pages: &[PageWords]) -> crate::Result<usize> {
    let mut pdf = Document::load(src)?;
    let ids = pdf.get_pages();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut skipped = 0;
    for pw in pages.iter().filter(|p| !p.words.is_empty()) {
        let Some(&id) = ids.get(&(pw.page as u32 + 1)) else { continue };
        if inherited(&pdf, id, b"Rotate").and_then(|o| o.as_i64().ok()).is_some_and(|r| r % 360 != 0) {
            skipped += 1;
            continue;
        }
        let Some(top_left) = media_top_left(&pdf, id) else { continue };
        add_font(&mut pdf, id, font)?;
        // Mark the page so a second run never stacks another invisible layer on it.
        pdf.get_object_mut(id)?.as_dict_mut()?.set(MARK, Object::Boolean(true));
        pdf.add_page_contents(id, content(pw, top_left))?;
    }
    let tmp = out.with_extension("pdf.tmp");
    pdf.save(&tmp)?;
    std::fs::rename(&tmp, out)?;
    Ok(skipped)
}

/// The page's MediaBox left edge and top edge (PDF user space, y up).
fn media_top_left(pdf: &Document, id: lopdf::ObjectId) -> Option<(f32, f32)> {
    let b = inherited(pdf, id, b"MediaBox")?;
    let n: Vec<f32> = b.as_array().ok()?.iter().filter_map(|o| o.as_float().ok()).collect();
    let [x0, y0, x1, y1] = n[..] else { return None };
    Some((x0.min(x1), y0.max(y1)))
}

/// A page attribute, looked up the page tree if the page itself has none.
fn inherited(pdf: &Document, mut id: lopdf::ObjectId, key: &[u8]) -> Option<Object> {
    for _ in 0..16 {
        let d = pdf.get_object(id).ok()?.as_dict().ok()?;
        if let Ok(o) = d.get(key) {
            return Some(match o {
                Object::Reference(r) => pdf.get_object(*r).ok()?.clone(),
                o => o.clone(),
            });
        }
        id = d.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

/// Make font `/SlOcr` available to the page.
fn add_font(pdf: &mut Document, page: lopdf::ObjectId, font: lopdf::ObjectId) -> crate::Result<()> {
    let via = {
        let res = pdf.get_or_create_resources(page)?.as_dict_mut()?;
        match res.get(b"Font") {
            Ok(Object::Reference(r)) => Some(*r),
            Ok(_) => None,
            Err(_) => {
                res.set("Font", lopdf::Dictionary::new());
                None
            }
        }
    };
    match via {
        Some(r) => pdf.get_object_mut(r)?.as_dict_mut()?.set("SlOcr", Object::Reference(font)),
        None => pdf.get_or_create_resources(page)?.as_dict_mut()?.get_mut(b"Font")?.as_dict_mut()?.set("SlOcr", Object::Reference(font)),
    }
    Ok(())
}

/// The content stream for one page: each word as invisible text on its box.
fn content(pw: &PageWords, (left, top): (f32, f32)) -> Vec<u8> {
    let mut out = b"q\nBT\n3 Tr\n".to_vec();
    for w in &pw.words {
        let bytes: Vec<u8> = w.text.chars().filter_map(winansi).collect();
        if bytes.is_empty() {
            continue;
        }
        let [x, y, wd, h] = w.rect.map(|v| v / pw.scale);
        // Letters sit on the baseline, about 80% of the box down; the size is a little under the box height.
        let size = (h * 0.9).max(1.0);
        let natural: f32 = bytes.iter().map(|&b| width(b)).sum::<f32>() * size / 1000.0;
        let tz = if natural > 0.0 { (wd / natural * 100.0).clamp(10.0, 1000.0) } else { 100.0 };
        let (px, py) = (left + x, top - (y + h * 0.8));
        out.extend_from_slice(format!("/SlOcr {size:.2} Tf {tz:.1} Tz 1 0 0 1 {px:.2} {py:.2} Tm (").as_bytes());
        for b in bytes {
            if matches!(b, b'(' | b')' | b'\\') {
                out.push(b'\\');
            }
            out.push(b);
        }
        out.extend_from_slice(b") Tj\n");
    }
    out.extend_from_slice(b"ET\nQ\n");
    out
}

/// A character as a WinAnsi byte, or none when the font cannot show it.
fn winansi(c: char) -> Option<u8> {
    match c as u32 {
        0x20..=0x7e | 0xa0..=0xff => Some(c as u32 as u8),
        0x2019 => Some(0x92),
        0x2018 => Some(0x91),
        0x201c => Some(0x93),
        0x201d => Some(0x94),
        0x2013 => Some(0x96),
        0x2014 => Some(0x97),
        _ => None,
    }
}

/// Helvetica advance widths for 0x20..=0x7e, in thousandths of the font size.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584,
    584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667,
    611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500,
    722, 500, 500, 500, 334, 260, 334, 584,
];

fn width(b: u8) -> f32 {
    match b {
        0x20..=0x7e => HELVETICA[(b - 0x20) as usize] as f32,
        _ => 556.0,
    }
}
