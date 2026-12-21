//! Text selection arithmetic on a real one-line PDF.

use lopdf::{dictionary, Document, Object, Stream};
use slater_core::doc::Doc;
use slater_core::text::PageText;

fn hello(path: &std::path::Path) {
    let mut d = Document::with_version("1.5");
    let pages = d.new_object_id();
    let font = d.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
    let content = d.add_object(Stream::new(dictionary! {}, b"BT /F1 20 Tf 20 150 Td (Hello world) Tj 0 -40 Td (Second line) Tj ET".to_vec()));
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
        "Contents" => content, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}},
    });
    d.objects.insert(pages, dictionary! {"Type" => "Pages", "Kids" => vec![Object::from(page)], "Count" => 1}.into());
    let root = d.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    d.trailer.set("Root", root);
    d.save(path).unwrap();
}

fn open() -> (tempfile::TempDir, PageText) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.pdf");
    hello(&p);
    let t = Doc::open(p.to_str().unwrap()).unwrap().page_text(0).unwrap();
    (dir, t)
}

#[test]
fn the_page_text_is_read_in_order() {
    let (_d, t) = open();
    assert_eq!(t.all(), "Hello world\nSecond line");
}

#[test]
fn a_drag_selects_between_two_points_in_either_direction() {
    let (_d, t) = open();
    // Line one is at y = 200 - 150 = 50 (top left origin); "Hello" starts at x = 20.
    let a = t.index_at(0.0, 48.0);
    let b = t.index_at(64.0, 48.0); // Helvetica 20 pt: "Hello" ends at about x = 65.6
    assert_eq!(t.text(PageText::range(a, b)), "Hello");
    assert_eq!(t.text(PageText::range(b, a)), "Hello");
}

#[test]
fn a_drag_down_selects_across_lines_and_gives_one_box_per_line() {
    let (_d, t) = open();
    let a = t.index_at(0.0, 48.0);
    let b = t.index_at(1000.0, 88.0); // past the end of line two
    let r = PageText::range(a, b);
    assert_eq!(t.text(r.clone()), "Hello world\nSecond line");
    assert_eq!(t.rects(r).len(), 2);
}

#[test]
fn a_point_below_all_text_still_lands_on_the_nearest_line() {
    let (_d, t) = open();
    assert_eq!(t.index_at(0.0, 190.0), t.index_at(0.0, 88.0));
}

#[test]
fn search_finds_matches_ignoring_case_and_gives_their_boxes() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.pdf");
    hello(&p);
    let doc = Doc::open(p.to_str().unwrap()).unwrap();
    let hits = doc.search_page(0, "WORLD").unwrap();
    assert_eq!(hits.len(), 1);
    // "world" starts after "Hello " (about x = 20 + 25 pt wide... past 65) on the first line (y about 50).
    assert!(hits[0].x0 > 65.0 && hits[0].x1 < 120.0, "{:?}", hits[0]);
    assert!(hits[0].y0 < 55.0 && hits[0].y1 > 40.0, "{:?}", hits[0]);
    assert!(doc.search_page(0, "absent").unwrap().is_empty());
    assert!(doc.search_page(0, "").unwrap().is_empty());
}
