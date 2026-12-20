//! Table of contents reading, on a two-page PDF with a nested bookmark.

use lopdf::{dictionary, Document, Object, Stream};
use slater_core::doc::{Doc, OutlineItem};

fn two_pages_with_outline(path: &std::path::Path) {
    let mut d = Document::with_version("1.5");
    let pages = d.new_object_id();
    let mut kids = Vec::new();
    for _ in 0..2 {
        let c = d.add_object(Stream::new(dictionary! {}, vec![]));
        kids.push(Object::from(d.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()], "Contents" => c,
        })));
    }
    d.objects.insert(pages, dictionary! {"Type" => "Pages", "Kids" => kids.clone(), "Count" => 2}.into());
    let outlines = d.new_object_id();
    let child = d.add_object(dictionary! {
        "Title" => Object::string_literal("Second"), "Parent" => outlines,
        "Dest" => vec![kids[1].clone(), "Fit".into()],
    });
    let first = d.add_object(dictionary! {
        "Title" => Object::string_literal("First"), "Parent" => outlines,
        "Dest" => vec![kids[0].clone(), "Fit".into()], "First" => child, "Last" => child, "Count" => 1,
    });
    d.objects.insert(outlines, dictionary! {"Type" => "Outlines", "First" => first, "Last" => first, "Count" => 2}.into());
    let root = d.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages, "Outlines" => outlines});
    d.trailer.set("Root", root);
    d.save(path).unwrap();
}

#[test]
fn outline_is_flattened_with_levels_and_pages() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("o.pdf");
    two_pages_with_outline(&p);
    let doc = Doc::open(p.to_str().unwrap()).unwrap();
    assert_eq!(
        doc.outline(),
        vec![
            OutlineItem { level: 0, title: "First".into(), page: 0 },
            OutlineItem { level: 1, title: "Second".into(), page: 1 },
        ]
    );
}

#[test]
fn document_without_outline_gives_an_empty_list() {
    let doc = Doc::open("../../tests/fixtures/basic3page.pdf").unwrap();
    assert!(doc.outline().is_empty());
}
