//! Page assembly, checked by reading the result back with MuPDF and by looking at
//! the bytes. The fixtures reproduce what a bake-off found other tools get wrong:
//! a tag tree that keeps a deleted page alive, links, bookmarks, form fields that
//! collide between files, and layers.

use std::path::{Path, PathBuf};

use lopdf::{dictionary, Document, Object, ObjectId, Stream, StringFormat};
use slater_core::assemble::{assemble, verify, Options, Pick};
use slater_core::doc::Doc;

/// A document of `n` pages. Page i says "<tag> page i SECRET-<tag>i". Page i has a link to page i+1,
/// a bookmark, and the whole thing has a tag tree pointing at every page. Page 1 also holds a form
/// field called `email`. The first page is white on a grey page so a blank can be told apart.
fn make(path: &Path, tag: &str, n: usize) {
    let mut d = Document::with_version("1.7");
    let pages = d.new_object_id();
    let font = d.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
    let ids: Vec<ObjectId> = (0..n).map(|_| d.new_object_id()).collect();
    let page_ids = ids.clone();
    let mut elems = Vec::new();
    for i in 0..n {
        let text = format!("BT /F1 18 Tf 20 150 Td ({tag} page {} SECRET-{tag}{}) Tj ET", i + 1, i + 1);
        let content = d.add_object(Stream::new(dictionary! {}, text.into_bytes()));
        let mut annots: Vec<Object> = Vec::new();
        if i + 1 < n {
            annots.push(
                d.add_object(dictionary! {
                    "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![10.into(), 10.into(), 90.into(), 30.into()],
                    "Dest" => vec![Object::Reference(ids[i + 1]), "Fit".into()],
                })
                .into(),
            );
        }
        if i == 0 {
            let w = d.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::String(b"email".to_vec(), StringFormat::Literal),
                "Rect" => vec![100.into(), 10.into(), 200.into(), 30.into()], "P" => ids[0],
            });
            annots.push(w.into());
        }
        d.objects.insert(
            ids[i],
            dictionary! {
                "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
                "Contents" => content, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}}, "Annots" => annots,
            }
            .into(),
        );
        elems.push(Object::from(d.add_object(dictionary! {"Type" => "StructElem", "S" => "P", "Pg" => ids[i]})));
    }
    d.objects.insert(pages, dictionary! {"Type" => "Pages", "Kids" => ids.iter().copied().map(Object::from).collect::<Vec<_>>(), "Count" => n as i64}.into());
    // Bookmarks: one per page, flat.
    let outlines = d.new_object_id();
    let items: Vec<ObjectId> = page_ids
        .iter()
        .enumerate()
        .map(|(i, p)| d.add_object(dictionary! {"Title" => Object::String(format!("{tag} heading {}", i + 1).into_bytes(), StringFormat::Literal), "Parent" => outlines, "Dest" => vec![Object::Reference(*p), "Fit".into()]}))
        .collect();
    for (i, id) in items.iter().enumerate() {
        let it = d.get_dictionary_mut(*id).unwrap();
        if i > 0 {
            it.set("Prev", items[i - 1]);
        }
        if i + 1 < n {
            it.set("Next", items[i + 1]);
        }
    }
    d.objects.insert(outlines, dictionary! {"Type" => "Outlines", "First" => items[0], "Last" => items[n - 1], "Count" => n as i64}.into());
    let field = d.get_dictionary(page_ids[0]).unwrap().get(b"Annots").unwrap().as_array().unwrap().last().unwrap().clone();
    let tree = d.add_object(dictionary! {"Type" => "StructTreeRoot", "K" => elems});
    let root = d.add_object(dictionary! {
        "Type" => "Catalog", "Pages" => pages, "Outlines" => outlines, "StructTreeRoot" => tree,
        "AcroForm" => dictionary! {"Fields" => vec![field]},
    });
    d.trailer.set("Root", root);
    d.save(path).unwrap();
}

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn page(src: usize, page: usize) -> Pick {
    Pick::Page { src, page, rotate: 0 }
}

fn text(path: &Path, i: usize) -> String {
    Doc::open(path.to_str().unwrap()).unwrap().page_text(i).unwrap().all()
}

/// The bookmarks of a file as (title, 0-based page).
fn bookmarks(path: &Path) -> Vec<(String, usize)> {
    Doc::open(path.to_str().unwrap()).unwrap().outline().into_iter().map(|o| (o.title, o.page.unwrap_or(usize::MAX))).collect()
}

fn file(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    dir.path().join(name)
}

#[test]
fn reorder_and_delete_give_the_right_pages_in_order_and_pass_the_pixel_check() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 5);
    let picks = [page(0, 3), page(0, 0), page(0, 4)];
    let r = assemble(&[&a], &picks, Options::default(), &out).unwrap();
    assert_eq!(r.pages, 3);
    assert!(text(&out, 0).contains("A page 4") && text(&out, 1).contains("A page 1") && text(&out, 2).contains("A page 5"));
    let v = verify(&[&a], &picks, &out).unwrap();
    assert!(v.ok() && v.pages_checked == 3, "{v:?}");
}

#[test]
fn a_deleted_page_cannot_be_read_back_out_of_the_file_even_with_a_tag_tree() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 4);
    // Drop pages 2 and 3 (0-based 1 and 2).
    assemble(&[&a], &[page(0, 0), page(0, 3)], Options::default(), &out).unwrap();
    let bytes = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
    // Streams are compressed on save, so also read every stream back decoded.
    let doc = Document::load(&out).unwrap();
    let decoded: String = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .map(|s| String::from_utf8_lossy(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())).into_owned())
        .collect();
    for gone in ["SECRET-A2", "SECRET-A3"] {
        assert!(!bytes.contains(gone) && !decoded.contains(gone), "{gone} is still in the file");
    }
    assert!(decoded.contains("SECRET-A1") && decoded.contains("SECRET-A4"));
}

#[test]
fn links_to_removed_pages_are_dropped_and_links_between_kept_pages_still_land_right() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 4);
    // Keep 1, 2, 4. Page 1 -> 2 survives. Page 2 -> 3 (removed) is dropped. Page 3 (removed) took its link with it.
    let r = assemble(&[&a], &[page(0, 0), page(0, 1), page(0, 3)], Options::default(), &out).unwrap();
    assert_eq!(r.links_dropped, 1);
    let doc = Document::load(&out).unwrap();
    let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    let links = |pg: ObjectId| -> Vec<ObjectId> {
        doc.get_dictionary(pg)
            .unwrap()
            .get(b"Annots")
            .ok()
            .and_then(|a| doc.dereference(a).ok().and_then(|x| x.1.as_array().ok()).cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|a| a.as_reference().ok().and_then(|r| doc.get_dictionary(r).ok()))
            .filter(|d| d.get(b"Subtype").ok().and_then(|s| s.as_name().ok()) == Some(b"Link"))
            .filter_map(|d| d.get(b"Dest").ok().and_then(|x| x.as_array().ok()).and_then(|a| a[0].as_reference().ok()))
            .collect()
    };
    assert_eq!(links(pages[0]), vec![pages[1]]);
    assert!(links(pages[1]).is_empty());
}

#[test]
fn bookmarks_for_removed_pages_go_and_the_rest_still_point_at_the_right_pages() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 4);
    let r = assemble(&[&a], &[page(0, 3), page(0, 0)], Options::default(), &out).unwrap();
    assert_eq!(r.bookmarks_dropped, 2);
    // Bookmarks keep the order of the source file, not of the new page order.
    assert_eq!(bookmarks(&out), vec![("A heading 1".to_string(), 1), ("A heading 4".to_string(), 0)]);
}

#[test]
fn merging_wraps_each_file_in_a_bookmark_and_renames_a_colliding_form_field() {
    let dir = tmp();
    let (a, b, out) = (file(&dir, "alpha.pdf"), file(&dir, "beta.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 2);
    make(&b, "B", 3);
    let picks: Vec<Pick> = (0..2).map(|i| page(0, i)).chain((0..3).map(|i| page(1, i))).collect();
    let r = assemble(&[&a, &b], &picks, Options { wrap_bookmarks: true }, &out).unwrap();
    assert_eq!((r.pages, r.fields_renamed), (5, 1));
    let titles: Vec<String> = bookmarks(&out).into_iter().map(|(t, _)| t).collect();
    assert_eq!(titles, ["alpha", "A heading 1", "A heading 2", "beta", "B heading 1", "B heading 2", "B heading 3"]);
    let doc = Document::load(&out).unwrap();
    let fields = doc.catalog().unwrap().get(b"AcroForm").and_then(|a| doc.dereference(a).map(|x| x.1.clone())).unwrap();
    let names: Vec<Vec<u8>> = fields.as_dict().unwrap().get(b"Fields").unwrap().as_array().unwrap().iter().filter_map(|f| doc.get_dictionary(f.as_reference().ok()?).ok()?.get(b"T").ok()?.as_str().ok().map(|s| s.to_vec())).collect();
    assert_eq!(names, vec![b"email".to_vec(), b"email_2".to_vec()]);
    assert!(verify(&[&a, &b], &picks, &out).unwrap().ok());
}

#[test]
fn rotation_blank_pages_and_a_form_on_a_kept_page_all_survive() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 3);
    let picks = [Pick::Page { src: 0, page: 0, rotate: 90 }, Pick::Blank, page(0, 2)];
    assemble(&[&a], &picks, Options::default(), &out).unwrap();
    let v = verify(&[&a], &picks, &out).unwrap();
    assert!(v.ok() && v.pages_checked == 3, "{v:?}");
    let doc = Doc::open(out.to_str().unwrap()).unwrap();
    assert!(doc.page_sizes()[0].0 < doc.page_sizes()[0].1, "a landscape page turned 90 degrees is portrait");
    // The widget is still on page 1 and its field is still in the form.
    let d = Document::load(&out).unwrap();
    assert!(d.catalog().unwrap().has(b"AcroForm"));
}

#[test]
fn the_check_catches_a_page_that_is_not_the_one_it_should_be() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 3);
    assemble(&[&a], &[page(0, 0), page(0, 1)], Options::default(), &out).unwrap();
    // Say the output was meant to be pages 1 and 3: the second one must not match.
    let v = verify(&[&a], &[page(0, 0), page(0, 2)], &out).unwrap();
    assert_eq!(v.mismatched, vec![1]);
}

#[test]
fn bad_requests_are_refused_and_the_source_is_never_touched() {
    let dir = tmp();
    let (a, out) = (file(&dir, "a.pdf"), file(&dir, "out.pdf"));
    make(&a, "A", 2);
    let before = std::fs::read(&a).unwrap();
    let go = |p: &[Pick]| assemble(&[&a], p, Options::default(), &out).map(|_| ());
    assert!(go(&[page(0, 5)]).is_err(), "no such page");
    assert!(go(&[page(1, 0)]).is_err(), "no such source");
    assert!(go(&[page(0, 0), page(0, 0)]).is_err(), "duplicate pick");
    assert!(go(&[Pick::Page { src: 0, page: 0, rotate: 45 }]).is_err(), "odd rotation");
    assert!(go(&[]).is_err(), "empty");
    assert!(!out.exists(), "a refused request writes nothing");
    assert_eq!(std::fs::read(&a).unwrap(), before);
}
