//! The verification half of redaction: reads a saved file and reports where
//! marked text is still present. Kept apart from `redact` so the readers can be
//! swapped or extended without touching the redact/save/replace sequence.
//!
//! Reader 1 is MuPDF text extraction under each redacted region. Reader 2 is a
//! raw sweep with lopdf over every object except page content streams: Info,
//! XMP, outline titles, annotation text, form values, embedded files. lopdf
//! shares no code with MuPDF, so a MuPDF parsing mistake cannot hide in both.

use std::collections::HashSet;
use std::path::Path;

use lopdf::{Document, Object};
use mupdf::pdf::PdfDocument;

use crate::redact::{text_in, Region};

/// Shortest token of a marked string that counts as its own needle.
const MIN_TOKEN: usize = 4;
/// Streams larger than this are not scanned, matching Slate's gate.
const MAX_STREAM: usize = 8_000_000;

/// Failure messages for `path`; empty means it passes.
pub fn verify_output(path: &Path, regions: &[Region], texts: &[String]) -> crate::Result<Vec<String>> {
    let mut failures = Vec::new();

    let doc = PdfDocument::open(path.to_str().ok_or("path is not valid UTF-8")?)?;
    for r in regions {
        if !text_in(&doc, r.page, r.rect)?.trim().is_empty() {
            failures.push(format!("page {}: text still inside a redacted area", r.page + 1));
        }
    }

    let needles = needles(texts);
    failures.extend(hidden_surface_hits(path, &needles)?);

    // Reader 3: hayro, a separate interpreter. Unreadable file = failure.
    let bytes = std::fs::read(path)?;
    let list: Vec<String> = needles.iter().cloned().collect();
    failures.extend(crate::redact_glyphs::verify_glyphs(bytes, regions, &list));
    Ok(failures)
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Each marked string whole, plus its tokens of `MIN_TOKEN` or more characters.
fn needles(texts: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    for t in texts {
        let n = norm(t);
        if n.chars().count() >= 3 {
            out.insert(n.clone());
        }
        out.extend(n.split(' ').filter(|w| w.chars().count() >= MIN_TOKEN).map(String::from));
    }
    out
}

/// A byte string as both Latin-1 and, when it carries a BOM, UTF-16BE.
fn decode(raw: &[u8]) -> Vec<String> {
    let mut out = vec![raw.iter().map(|&b| b as char).collect::<String>()];
    if raw.starts_with(&[0xfe, 0xff]) {
        let units: Vec<u16> = raw[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        out.push(String::from_utf16_lossy(&units));
    }
    out
}

fn hidden_surface_hits(path: &Path, needles: &HashSet<String>) -> crate::Result<Vec<String>> {
    let mut hits = Vec::new();
    if needles.is_empty() {
        return Ok(hits);
    }
    let pdf = Document::load(path)?;
    let content = content_stream_ids(&pdf);
    let mut check = |label: String, text: &str| {
        let low = text.to_lowercase();
        if needles.iter().any(|n| low.contains(n.as_str())) {
            hits.push(format!("marked text found in {label}"));
            return true;
        }
        false
    };

    for (id, obj) in pdf.objects.iter() {
        match obj {
            Object::Stream(s) => {
                if content.contains(id) {
                    continue;
                }
                let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
                if data.len() > MAX_STREAM {
                    continue;
                }
                let is_xmp = s.dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok()) == Some(b"XML".as_slice());
                let label = if is_xmp { "XMP metadata".to_string() } else { format!("stream {}", id.0) };
                check(label, &decode(&data).join("\n"));
                scan_dict(&s.dict, id.0, &mut check);
            }
            Object::Dictionary(d) => scan_dict(d, id.0, &mut check),
            _ => {}
        }
    }
    Ok(hits)
}

fn scan_dict(d: &lopdf::Dictionary, num: u32, check: &mut impl FnMut(String, &str) -> bool) {
    for (key, val) in d.iter() {
        if let Object::String(bytes, _) = val {
            for t in decode(bytes) {
                if check(format!("/{} (object {num})", String::from_utf8_lossy(key)), &t) {
                    break;
                }
            }
        }
    }
}

/// Object ids of every page content stream; those are checked by reader 1.
fn content_stream_ids(pdf: &Document) -> HashSet<lopdf::ObjectId> {
    let mut ids = HashSet::new();
    for page_id in pdf.get_pages().values() {
        let Ok(page) = pdf.get_dictionary(*page_id) else { continue };
        match page.get(b"Contents") {
            Ok(Object::Reference(r)) => {
                match pdf.get_object(*r) {
                    Ok(Object::Array(a)) => ids.extend(a.iter().filter_map(|o| o.as_reference().ok())),
                    _ => {
                        ids.insert(*r);
                    }
                }
            }
            Ok(Object::Array(a)) => ids.extend(a.iter().filter_map(|o| o.as_reference().ok())),
            _ => {}
        }
    }
    ids
}
