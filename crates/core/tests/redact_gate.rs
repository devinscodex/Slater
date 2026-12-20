//! The redaction gate, ported from Slate's tests/test_redact_gate.py. Fixture
//! PDFs are built here with lopdf so the tests need no files and the gate's
//! two readers stay independent of the code that made the input.

use std::path::{Path, PathBuf};

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream, StringFormat};
use mupdf::Rect;
use slater_core::redact::{redact_and_save, Region, VerifyError};

const CANARY: &str = "SLATE-CANARY-9z7q";
/// Page is 612 x 792 points; Slate placed the canary at top-left (72, 90).
const REGION: Rect = Rect { x0: 72.0, y0: 72.0, x1: 400.0, y1: 100.0 };

#[derive(Default)]
struct Opts {
    title: Option<String>,
    bookmark: Option<String>,
    field: Option<String>,
    annot_note: Option<String>,
    foreign: bool,
}

fn text_op(x: f32, y_top: f32, s: &str) -> Vec<Operation> {
    vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![x.into(), (792.0 - y_top).into()]),
        Operation::new("Tj", vec![Object::string_literal(s)]),
        Operation::new("ET", vec![]),
    ]
}

fn make(path: &Path, o: &Opts) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
    let mut ops = text_op(72.0, 90.0, CANARY);
    ops.extend(text_op(72.0, 300.0, "ordinary text that stays"));
    let content = doc.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));

    let mut annots: Vec<Object> = Vec::new();
    if let Some(n) = &o.annot_note {
        annots.push(doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![300.into(), 580.into(), 320.into(), 600.into()],
            "Contents" => Object::string_literal(n.as_str()),
        }).into());
    }
    let mut fields: Vec<Object> = Vec::new();
    if let Some(v) = &o.field {
        let w = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("f1"),
            "V" => Object::string_literal(v.as_str()), "Rect" => vec![72.into(), 372.into(), 300.into(), 392.into()],
        });
        annots.push(w.into());
        fields.push(w.into());
    }
    if o.foreign {
        annots.push(doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Redact", "Rect" => vec![72.into(), 482.into(), 400.into(), 502.into()],
        }).into());
    }
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}}, "Annots" => annots,
    });
    doc.objects.insert(pages_id, dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1}.into());

    let mut catalog = dictionary! {"Type" => "Catalog", "Pages" => pages_id};
    if !fields.is_empty() {
        catalog.set("AcroForm", dictionary! {"Fields" => fields});
    }
    if let Some(b) = &o.bookmark {
        let outlines: ObjectId = doc.new_object_id();
        let item = doc.add_object(dictionary! {
            "Title" => Object::String(b.as_bytes().to_vec(), StringFormat::Literal),
            "Parent" => outlines, "Dest" => vec![page.into(), "Fit".into()],
        });
        doc.objects.insert(outlines, dictionary! {"Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1}.into());
        catalog.set("Outlines", outlines);
    }
    let root = doc.add_object(catalog);
    doc.trailer.set("Root", root);
    if let Some(t) = &o.title {
        let info = doc.add_object(dictionary! {"Title" => Object::string_literal(t.as_str())});
        doc.trailer.set("Info", info);
    }
    doc.save(path).unwrap();
}

fn region() -> Vec<Region> {
    vec![Region { page: 0, rect: REGION }]
}

/// Every text-layer string on page 0 of `path`, read by MuPDF.
fn page_text(path: &Path) -> String {
    let doc = mupdf::Document::open(path.to_str().unwrap()).unwrap();
    let page = doc.load_page(0).unwrap();
    page.to_text_page(mupdf::TextPageFlags::empty()).unwrap().to_text().unwrap()
}

fn paths(dir: &tempfile::TempDir) -> (PathBuf, PathBuf) {
    (dir.path().join("a.pdf"), dir.path().join("out.pdf"))
}

fn leftover_tmp(out: &Path) -> bool {
    out.with_file_name("out.pdf.slater-tmp").exists()
}

#[test]
fn clean_redaction_passes_and_removes_text() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = paths(&dir);
    make(&src, &Opts::default());
    let checks = redact_and_save(&src, &region(), &out, false).unwrap();
    assert!(!checks.is_empty());
    let text = page_text(&out);
    assert!(!text.contains(CANARY));
    assert!(text.contains("ordinary text that stays"));
    assert!(!leftover_tmp(&out));
    assert!(page_text(&src).contains(CANARY), "source must be untouched");
}

#[test]
fn survivor_outside_page_content_blocks_save() {
    for kind in ["bookmark", "field", "annot"] {
        let dir = tempfile::tempdir().unwrap();
        let (src, out) = paths(&dir);
        let mut o = Opts::default();
        match kind {
            "bookmark" => o.bookmark = Some(format!("Section {CANARY}")),
            "field" => o.field = Some(CANARY.to_string()),
            _ => o.annot_note = Some(format!("note {CANARY}")),
        }
        make(&src, &o);
        let err = redact_and_save(&src, &region(), &out, false).unwrap_err();
        let verify = err.downcast_ref::<VerifyError>().unwrap_or_else(|| panic!("{kind}: wrong error: {err}"));
        assert!(!verify.0.is_empty(), "{kind}");
        assert!(!out.exists(), "{kind}: output must not exist");
        assert!(!leftover_tmp(&out), "{kind}: temp file left behind");
        assert!(page_text(&src).contains(CANARY), "{kind}: source changed");
    }
}

#[test]
fn metadata_title_is_stripped_not_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = paths(&dir);
    make(&src, &Opts { title: Some(format!("Report {CANARY}")), ..Opts::default() });
    redact_and_save(&src, &region(), &out, false).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).to_lowercase().contains(&CANARY.to_lowercase()));
    assert!(Document::load(&out).unwrap().trailer.get(b"Info").is_err(), "Info dictionary must be gone");
}

#[test]
fn output_equal_to_source_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (src, _) = paths(&dir);
    make(&src, &Opts::default());
    assert!(redact_and_save(&src, &region(), &src, false).is_err());
    assert!(page_text(&src).contains(CANARY));
}

#[test]
fn foreign_redact_annots_only_applied_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("a.pdf");
    let (o1, o2) = (dir.path().join("o1.pdf"), dir.path().join("o2.pdf"));
    make(&src, &Opts { foreign: true, ..Opts::default() });
    let doc = mupdf::pdf::PdfDocument::open(src.to_str().unwrap()).unwrap();
    assert_eq!(slater_core::redact::foreign_redactions(&doc).unwrap().len(), 1);
    redact_and_save(&src, &region(), &o1, false).unwrap();
    redact_and_save(&src, &region(), &o2, true).unwrap();
    assert!(page_text(&o1).contains("ordinary text that stays"));
    assert!(!page_text(&o2).contains("ordinary text that stays"));
}

/// A page that is one raw RGB image with a red block, standing in for a scan.
fn make_scan(path: &Path) {
    let (w, h) = (120usize, 160usize);
    let mut rgb = vec![255u8; w * h * 3];
    for y in 10..14 {
        for x in 12..32 {
            let i = (y * w + x) * 3;
            rgb[i..i + 3].copy_from_slice(&[200, 0, 0]);
        }
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let img = doc.add_object(Stream::new(
        dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8},
        rgb,
    ));
    let ops = vec![
        Operation::new("q", vec![]),
        Operation::new("cm", vec![612.into(), 0.into(), 0.into(), 792.into(), 0.into(), 0.into()]),
        Operation::new("Do", vec!["Im1".into()]),
        Operation::new("Q", vec![]),
    ];
    let content = doc.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content, "Resources" => dictionary! {"XObject" => dictionary! {"Im1" => img}},
    });
    doc.objects.insert(pages_id, dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1}.into());
    let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
    doc.trailer.set("Root", root);
    doc.save(path).unwrap();
}

fn image_count(path: &Path) -> usize {
    Document::load(path).unwrap().objects.values().filter(|o| {
        matches!(o, Object::Stream(s) if s.dict.get(b"Subtype").ok().and_then(|n| n.as_name().ok()) == Some(b"Image".as_slice()))
    }).count()
}

/// Pixel-only removal was measured in Slate to leave the marked pixels in the
/// image data; the shipped options remove the image instead.
#[test]
fn scanned_page_redaction_leaves_no_recoverable_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("s.pdf"), dir.path().join("o.pdf"));
    make_scan(&src);
    assert_eq!(image_count(&src), 1);
    let region = vec![Region { page: 0, rect: Rect { x0: 55.0, y0: 45.0, x1: 170.0, y1: 75.0 } }];
    redact_and_save(&src, &region, &out, false).unwrap();
    assert_eq!(image_count(&out), 0, "the whole image must be gone, not just blanked");
}

// --- Reader 3 (hayro): fixtures built from the council's false-pass list. Each is
// checked directly with `verify_glyphs`, with no redaction in between, to prove the
// reader sees what it is meant to see.

/// A one-page PDF whose content stream is `ops`, with an optional font dictionary
/// as /F1 and an optional /Rotate.
fn make_raw(path: &Path, ops: Vec<Operation>, font: Option<lopdf::Dictionary>, rotate: Option<i64>) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(font.unwrap_or_else(|| dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"}));
    let content = doc.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));
    let mut page = dictionary! {
        "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}},
    };
    if let Some(r) = rotate {
        page.set("Rotate", r);
    }
    let page = doc.add_object(page);
    doc.objects.insert(pages_id, dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1}.into());
    let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
    doc.trailer.set("Root", root);
    doc.save(path).unwrap();
}

fn glyph_failures(path: &Path, regions: &[Region], needles: &[&str]) -> Vec<String> {
    let needles: Vec<String> = needles.iter().map(|s| s.to_string()).collect();
    slater_core::redact::verify_glyphs(std::fs::read(path).unwrap(), regions, &needles)
}

#[test]
fn glyph_reader_sees_visible_text_in_a_region() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.pdf");
    make_raw(&p, text_op(72.0, 90.0, CANARY), None, None);
    let f = glyph_failures(&p, &region(), &[]);
    assert!(f.iter().any(|m| m.contains("text still inside")), "{f:?}");
    // Outside the region nothing is reported.
    let away = vec![Region { page: 0, rect: Rect { x0: 72.0, y0: 400.0, x1: 400.0, y1: 430.0 } }];
    assert!(glyph_failures(&p, &away, &[]).is_empty());
}

#[test]
fn glyph_reader_finds_marked_text_anywhere_on_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.pdf");
    make_raw(&p, text_op(72.0, 600.0, CANARY), None, None);
    let f = glyph_failures(&p, &region(), &[&CANARY.to_lowercase()]);
    assert!(f.iter().any(|m| m.contains("marked text still in the page text")), "{f:?}");
}

#[test]
fn invisible_text_render_mode_3_in_a_region_is_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.pdf");
    let mut ops = vec![Operation::new("BT", vec![]), Operation::new("Tr", vec![3.into()])];
    ops.extend(text_op(72.0, 90.0, CANARY).into_iter().filter(|o| o.operator != "BT"));
    make_raw(&p, ops, None, None);
    let f = glyph_failures(&p, &region(), &[]);
    assert!(f.iter().any(|m| m.contains("invisible text")), "{f:?}");
}

#[test]
fn rotated_page_regions_use_the_rotated_page_space() {
    // With /Rotate 90 the text near the top-left of the unrotated page appears
    // at the top-right of the page as shown. The region is given in shown space.
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.pdf");
    make_raw(&p, text_op(72.0, 90.0, CANARY), None, Some(90));
    let shown = vec![Region { page: 0, rect: Rect { x0: 692.0, y0: 60.0, x1: 792.0, y1: 140.0 } }];
    let f = glyph_failures(&p, &shown, &[]);
    assert!(f.iter().any(|m| m.contains("text still inside")), "{f:?}");
    assert!(glyph_failures(&p, &region(), &[]).is_empty(), "the unrotated spot must be empty");
}

#[test]
fn unreadable_file_fails_closed() {
    let f = slater_core::redact::verify_glyphs(b"not a pdf".to_vec(), &region(), &[]);
    assert_eq!(f.len(), 1);
}
