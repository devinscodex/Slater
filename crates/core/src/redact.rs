//! Trusted redaction: redact a copy, verify the result with a second reader, and
//! only then move it into place.
//!
//! Owns: the redact -> save -> verify -> replace sequence, and the rule that a
//! failure writes nothing. Does not own: opening files for the UI or choosing
//! regions.
//!
//! Invariant: nothing reaches `out_path` unless `verify` found no marked text.
//! The temp file lives next to the target so the final rename stays on one
//! filesystem and is atomic.
//!
//! Readers (see `verify`): MuPDF text extraction under each region, then a raw
//! sweep of every non-page-content object with lopdf, an unrelated parser. The
//! sweep is not a full text reader (it cannot decode fonts without a ToUnicode
//! map), so a third, independent text reader is still to be added.

use std::fmt;
use std::path::{Path, PathBuf};

use mupdf::pdf::{PdfAnnotationType, PdfDocument, PdfRedactImageMethod, PdfRedactLineArtMethod, PdfRedactOptions, PdfRedactTextMethod, PdfWriteOptions};
use mupdf::{Rect, TextPageFlags};

pub use crate::redact_glyphs::verify_glyphs;
pub use crate::redact_verify::verify_output;

/// A page (0-based) and the area on it to remove, in page points, top-left origin.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub page: i32,
    pub rect: Rect,
}

/// Verification failed. Nothing was written to the target path.
#[derive(Debug)]
pub struct VerifyError(pub Vec<String>);

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "redaction verification failed: {}", self.0.join("; "))
    }
}

impl std::error::Error for VerifyError {}

/// Remove everything: whole images (not just pixels) and all touched vector art.
/// Pixel-only removal was measured in Slate to leave the marked pixels in the
/// image data, so it is not offered.
const FULL_REDACT: PdfRedactOptions = PdfRedactOptions {
    black_boxes: true,
    image_method: PdfRedactImageMethod::Remove,
    line_art: PdfRedactLineArtMethod::RemoveIfTouched,
    text: PdfRedactTextMethod::Remove,
};

/// Redact `regions` of `src` into `out`. Redact annotations already in the file
/// are dropped unless `include_foreign` is set. Returns the checks that passed.
pub fn redact_and_save(
    src: &Path,
    regions: &[Region],
    out: &Path,
    include_foreign: bool,
) -> crate::Result<Vec<&'static str>> {
    if out.exists() && same_file(src, out) {
        return Err("output path is the source file; choose a new name".into());
    }
    let src_str = src.to_str().ok_or("source path is not valid UTF-8")?;

    // Text the user marked: the verifier looks for it anywhere outside page content.
    let mut texts = Vec::new();
    let mut work = PdfDocument::open(src_str)?;
    for r in regions {
        texts.push(text_in(&work, r.page, r.rect)?);
    }
    if include_foreign {
        for (page, rect) in foreign_redactions(&work)? {
            texts.push(text_in(&work, page, rect)?);
        }
    } else {
        drop_foreign(&mut work)?;
    }

    for r in regions {
        let mut page = work.load_pdf_page(r.page)?;
        page.add_redact_annotation(r.rect)?;
    }
    for i in 0..work.page_count()? {
        let mut page = work.load_pdf_page(i)?;
        page.apply_redactions_with_options(FULL_REDACT)?;
    }
    strip_metadata(&mut work)?;

    let tmp = temp_beside(out);
    let result = save_and_verify(&mut work, &tmp, regions, &texts).and_then(|checks| {
        std::fs::rename(&tmp, out)?;
        Ok(checks)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn save_and_verify(
    work: &mut PdfDocument,
    tmp: &Path,
    regions: &[Region],
    texts: &[String],
) -> crate::Result<Vec<&'static str>> {
    let mut opts = PdfWriteOptions::default();
    opts.set_garbage(true).set_compress(true).set_incremental(false);
    work.save_with_options(tmp.to_str().ok_or("temp path is not valid UTF-8")?, opts)?;
    let failures = verify_output(tmp, regions, texts)?;
    if !failures.is_empty() {
        return Err(Box::new(VerifyError(failures)));
    }
    Ok(vec![
        "no text left inside the redacted areas",
        "document info and XMP cleared",
        "no marked text in bookmarks, forms, annotations or attachments",
    ])
}

/// Text of every character on `page` whose centre lies inside `rect`.
pub(crate) fn text_in(doc: &PdfDocument, page: i32, rect: Rect) -> crate::Result<String> {
    let page = doc.load_page(page)?;
    let tp = page.to_text_page(TextPageFlags::empty())?;
    let mut out = String::new();
    for block in tp.blocks() {
        for line in block.lines() {
            for ch in line.chars() {
                let q = ch.quad();
                let (cx, cy) = ((q.ul.x + q.lr.x) / 2.0, (q.ul.y + q.lr.y) / 2.0);
                if cx >= rect.x0 && cx <= rect.x1 && cy >= rect.y0 && cy <= rect.y1 {
                    out.extend(ch.char());
                }
            }
        }
        out.push('\n');
    }
    Ok(out)
}

/// (page, rect) of every Redact annotation already in the file.
pub fn foreign_redactions(doc: &PdfDocument) -> crate::Result<Vec<(i32, Rect)>> {
    let mut found = Vec::new();
    for i in 0..doc.page_count()? {
        let page = doc.load_pdf_page(i)?;
        for a in page.annotations() {
            if a.r#type()? == PdfAnnotationType::Redact {
                found.push((i, a.rect()?));
            }
        }
    }
    Ok(found)
}

fn drop_foreign(doc: &mut PdfDocument) -> crate::Result<()> {
    for i in 0..doc.page_count()? {
        let mut page = doc.load_pdf_page(i)?;
        let redacts: Vec<_> = page
            .annotations()
            .filter(|a| matches!(a.r#type(), Ok(PdfAnnotationType::Redact)))
            .collect();
        for a in redacts {
            page.delete_annotation(a)?;
        }
    }
    Ok(())
}

/// Drop the Info dictionary and XMP: metadata is where content survives a
/// content-stream-only redaction.
fn strip_metadata(doc: &mut PdfDocument) -> crate::Result<()> {
    doc.trailer()?.dict_delete("Info")?;
    doc.catalog()?.dict_delete("Metadata")?;
    Ok(())
}

fn temp_beside(out: &Path) -> PathBuf {
    let mut name = out.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".slater-tmp");
    out.with_file_name(name)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}
