//! Writing a recognised-text layer into a PDF, checked by reading it back.
//! The recogniser itself is Windows-only and is not run here: the words are given.

use lopdf::{dictionary, Document, Object, Stream};
use slater_core::doc::Doc;
use slater_core::ocr::{write_layer, PageWords, Word};

/// A blank 300 x 200 page, as a scan would be (no text of its own).
fn blank(path: &std::path::Path, rotate: i64) {
    let mut d = Document::with_version("1.5");
    let pages = d.new_object_id();
    let content = d.add_object(Stream::new(dictionary! {}, b"0.9 g 0 0 300 200 re f".to_vec()));
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
        "Contents" => content, "Rotate" => rotate,
    });
    d.objects.insert(pages, dictionary! {"Type" => "Pages", "Kids" => vec![Object::from(page)], "Count" => 1}.into());
    let root = d.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    d.trailer.set("Root", root);
    d.save(path).unwrap();
}

fn words() -> Vec<PageWords> {
    // Image at 2 px per point: "Hello" at (40, 40) px, 100 x 30 px; "world" beside it.
    vec![PageWords {
        page: 0,
        scale: 2.0,
        words: vec![Word { text: "Hello".into(), rect: [40.0, 40.0, 100.0, 30.0] }, Word { text: "world".into(), rect: [160.0, 40.0, 110.0, 30.0] }],
    }]
}

#[test]
fn recognised_words_become_searchable_and_selectable_text_in_the_right_place() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("scan.pdf"), dir.path().join("ocr.pdf"));
    blank(&src, 0);
    assert_eq!(write_layer(&src, &out, &words()).unwrap(), 0);
    let doc = Doc::open(out.to_str().unwrap()).unwrap();
    let text = doc.page_text(0).unwrap().all();
    assert!(text.contains("Hello") && text.contains("world"), "{text:?}");
    // "world" was at x = 160 px = 80 pt, y = 40..70 px = 20..35 pt, top left origin.
    let hit = doc.search_page(0, "world").unwrap();
    assert_eq!(hit.len(), 1);
    assert!((hit[0].x0 - 80.0).abs() < 6.0 && (hit[0].x1 - 135.0).abs() < 8.0, "{:?}", hit[0]);
    assert!(hit[0].y0 > 12.0 && hit[0].y1 < 42.0, "{:?}", hit[0]);
}

#[test]
fn the_source_is_left_alone_and_the_page_still_looks_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("scan.pdf"), dir.path().join("ocr.pdf"));
    blank(&src, 0);
    let before = std::fs::read(&src).unwrap();
    write_layer(&src, &out, &words()).unwrap();
    assert_eq!(std::fs::read(&src).unwrap(), before);
    let a = Doc::open(src.to_str().unwrap()).unwrap().render(0, 1.0).unwrap();
    let b = Doc::open(out.to_str().unwrap()).unwrap().render(0, 1.0).unwrap();
    assert_eq!(a.rgba, b.rgba, "invisible text must not change a pixel");
}

#[test]
fn rotated_pages_are_skipped_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("scan.pdf"), dir.path().join("ocr.pdf"));
    blank(&src, 90);
    assert_eq!(write_layer(&src, &out, &words()).unwrap(), 1);
    assert!(Doc::open(out.to_str().unwrap()).unwrap().page_text(0).unwrap().all().is_empty());
}

#[test]
fn characters_the_font_cannot_show_are_dropped_not_garbled() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("scan.pdf"), dir.path().join("ocr.pdf"));
    blank(&src, 0);
    let pw = vec![PageWords { page: 0, scale: 2.0, words: vec![Word { text: "caf\u{e9}(\u{4e2d})".into(), rect: [40.0, 40.0, 120.0, 30.0] }] }];
    write_layer(&src, &out, &pw).unwrap();
    let text = Doc::open(out.to_str().unwrap()).unwrap().page_text(0).unwrap().all();
    assert!(text.contains("caf\u{e9}()"), "{text:?}");
}

#[test]
fn ocr_pdf_runs_a_given_recogniser_on_pages_without_text_only() {
    use slater_core::ocr::ocr_pdf;
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("scan.pdf"), dir.path().join("ocr.pdf"));
    blank(&src, 0);
    let fake = |_: &slater_core::doc::Image| Ok(vec![Word { text: "Invoice".into(), rect: [40.0, 40.0, 100.0, 30.0] }]);
    let s = ocr_pdf(&src, &out, &fake).unwrap();
    assert_eq!((s.pages_read, s.pages_with_text, s.words), (1, 0, 1));
    assert!(slater_core::doc::Doc::open(out.to_str().unwrap()).unwrap().page_text(0).unwrap().all().contains("Invoice"));
    // The output now has text, so a second run reads nothing and changes nothing.
    let out2 = dir.path().join("ocr2.pdf");
    let s2 = ocr_pdf(&out, &out2, &fake).unwrap();
    assert_eq!((s2.pages_read, s2.pages_with_text), (0, 1));
}

#[test]
fn pages_needing_ocr_lists_scans_and_stops_listing_them_once_read() {
    use slater_core::ocr::{ocr_pdf, pages_needing_ocr};
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("scan.pdf"), dir.path().join("ocr.pdf"));
    blank(&src, 0);
    assert_eq!(pages_needing_ocr(&src).unwrap(), vec![0]);
    // A recogniser that finds nothing leaves no text, but the Slater mark still takes the page off the list.
    ocr_pdf(&src, &out, &|_| Ok(vec![Word { text: "Invoice".into(), rect: [40.0, 40.0, 100.0, 30.0] }])).unwrap();
    assert!(pages_needing_ocr(&out).unwrap().is_empty());
}
