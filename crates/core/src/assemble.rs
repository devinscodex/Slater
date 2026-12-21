//! Page assembly: build a new PDF from pages picked out of one or more PDFs.
//! One function covers merge, extract, split, reorder, rotate, delete and
//! insert-blank, because each of them is just a list of picks.
//!
//! Owns: loading the sources, the new page tree, and the safe save. The things a
//! page drags along live next door: links, named destinations and bookmarks in
//! `assemble_refs`, form fields and layers in `assemble_forms`, and the
//! page-by-page check in `assemble_verify`.
//!
//! Why `lopdf` and not MuPDF's page copying: a bake-off (see ROADMAP.md) found that
//! MuPDF's graft drops links, form widgets and layers, and that its delete leaves the
//! removed page recoverable in the file. This keeps them and removes what it drops.
//!
//! Invariants:
//! - The sources are never modified; the output is written to a temporary name and
//!   renamed into place.
//! - Nothing reachable only from a removed page is written: after assembly the
//!   file is pruned to what the catalog can reach, and structures that point at
//!   pages by reference (the tag tree, page labels, article threads) are dropped.
//!   Tagged-PDF accessibility information is therefore lost; that is the price of
//!   guaranteeing a deleted page cannot be read back out of the file.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};

pub use crate::assemble_verify::{verify, Verified};

/// One page of the output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    /// Page `page` (0-based) of source `src`, turned a further `rotate` degrees
    /// clockwise (a multiple of 90).
    Page { src: usize, page: usize, rotate: i64 },
    /// An empty page the size of the page before it (Letter at the start).
    Blank,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Give each source file one top-level bookmark, with its own bookmarks nested under it.
    pub wrap_bookmarks: bool,
}

/// What was changed besides the pages themselves.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub pages: usize,
    /// Links to pages that are no longer in the file.
    pub links_dropped: usize,
    /// Bookmarks to pages that are no longer in the file (their children stay).
    pub bookmarks_dropped: usize,
    /// Form fields renamed because another source used the same name.
    pub fields_renamed: usize,
}

/// A loaded source: its objects are renumbered so no two sources share an id.
pub(crate) struct Src {
    pub doc: Document,
    pub pages: Vec<ObjectId>,
    /// Named destinations (`/Names /Dests` and the old `/Dests`).
    pub names: HashMap<Vec<u8>, Object>,
    /// File name without extension, for the wrapper bookmark.
    pub label: String,
}

// ---- small helpers shared with the other assemble_* files ---------------------

pub(crate) fn deref<'a>(d: &'a Document, o: &'a Object) -> &'a Object {
    d.dereference(o).map(|x| x.1).unwrap_or(o)
}

pub(crate) fn dict<'a>(d: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    deref(d, o).as_dict().ok()
}

/// `dc[key]`, following one reference.
pub(crate) fn get<'a>(d: &'a Document, dc: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    dc.get(key).ok().map(|o| deref(d, o))
}

/// A page attribute, looked up the page tree when the page itself has none.
fn inherited(d: &Document, mut id: ObjectId, key: &[u8]) -> Option<Object> {
    for _ in 0..32 {
        let dc = d.get_dictionary(id).ok()?;
        if let Ok(v) = dc.get(key) {
            return Some(v.clone());
        }
        id = dc.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn load(path: &Path, first_id: u32) -> crate::Result<Src> {
    let mut doc = Document::load(path)?;
    if doc.is_encrypted() {
        return Err(format!("{} is encrypted; unlock it first", path.display()).into());
    }
    doc.renumber_objects_with(first_id);
    let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    // The page tree is about to be replaced, so every page must carry its own
    // copy of what it used to inherit from the tree.
    for &pg in &pages {
        for key in [&b"MediaBox"[..], b"CropBox", b"Resources", b"Rotate"] {
            if !doc.get_dictionary(pg)?.has(key) {
                if let Some(v) = inherited(&doc, pg, key) {
                    doc.get_dictionary_mut(pg)?.set(key.to_vec(), v);
                }
            }
        }
    }
    let names = crate::assemble_refs::named_destinations(&doc);
    let label = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Src { doc, pages, names, label })
}

fn check(picks: &[Pick], srcs: &[Src]) -> crate::Result<()> {
    let mut seen = HashSet::new();
    for p in picks {
        if let Pick::Page { src, page, rotate } = *p {
            let s = srcs.get(src).ok_or_else(|| format!("pick names source {src}, but only {} were given", srcs.len()))?;
            if page >= s.pages.len() {
                return Err(format!("source {src} has {} pages, no page {}", s.pages.len(), page + 1).into());
            }
            if rotate % 90 != 0 {
                return Err(format!("rotation must be a multiple of 90, not {rotate}").into());
            }
            if !seen.insert((src, page)) {
                return Err(format!("page {} of source {src} is picked twice; copies are not supported yet", page + 1).into());
            }
        }
    }
    if picks.is_empty() {
        return Err("nothing to write: no pages were picked".into());
    }
    Ok(())
}

/// Write `picks`, taken from `sources`, to `out`.
pub fn assemble(sources: &[&Path], picks: &[Pick], opts: Options, out: &Path) -> crate::Result<Report> {
    // 1. Load every source with ids that cannot collide, then pour all objects into one document.
    let mut srcs: Vec<Src> = Vec::new();
    let mut next = 1u32;
    for p in sources {
        let s = load(p, next)?;
        next = s.doc.max_id + 1;
        srcs.push(s);
    }
    check(picks, &srcs)?;
    let mut dst = Document::with_version("1.7");
    for s in &srcs {
        dst.objects.extend(s.doc.objects.iter().map(|(id, o)| (*id, o.clone())));
    }
    dst.max_id = next - 1;
    let mut root = srcs[0].doc.catalog()?.clone();

    // 2. The new page tree: one flat /Pages node holding the picked pages in order.
    let pages_id = dst.new_object_id();
    let mut kept: HashMap<ObjectId, usize> = HashMap::new();
    let mut order: Vec<ObjectId> = Vec::new();
    let mut last_box = [0.0f32, 0.0, 612.0, 792.0];
    for p in picks {
        let id = match *p {
            Pick::Page { src, page, rotate } => {
                let id = srcs[src].pages[page];
                if let Ok(Object::Array(b)) = dst.get_dictionary(id)?.get(b"MediaBox") {
                    for (k, v) in b.iter().take(4).enumerate() {
                        last_box[k] = v.as_float().unwrap_or(last_box[k]);
                    }
                }
                kept.insert(id, order.len());
                if rotate != 0 {
                    let cur = dst.get_dictionary(id)?.get(b"Rotate").ok().and_then(|r| r.as_i64().ok()).unwrap_or(0);
                    dst.get_dictionary_mut(id)?.set("Rotate", (cur + rotate).rem_euclid(360));
                }
                id
            }
            Pick::Blank => dst.add_object(dictionary! {
                "Type" => "Page",
                "MediaBox" => last_box.iter().map(|v| Object::Real(*v as f64)).collect::<Vec<_>>(),
                "Resources" => dictionary! {},
            }),
        };
        order.push(id);
    }
    for &id in &order {
        let pg = dst.get_dictionary_mut(id)?;
        pg.set("Parent", pages_id);
        pg.remove(b"B"); // article-thread beads point at pages by reference
    }
    dst.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Count" => order.len() as i64,
            "Kids" => order.iter().map(|i| Object::Reference(*i)).collect::<Vec<_>>(),
        }),
    );
    root.set("Pages", pages_id);

    // 3. What the pages point at, and what points at the pages.
    let mut report = Report { pages: order.len(), ..Report::default() };
    let multi = srcs.len() > 1;
    crate::assemble_refs::fix_references(&mut dst, &mut root, &srcs, &kept, &order, multi, opts, &mut report)?;
    crate::assemble_forms::fix_forms(&mut dst, &mut root, &srcs, &order, &mut report)?;
    crate::assemble_forms::merge_layers(&mut dst, &mut root, &srcs);

    // 4. Drop everything that points at pages by reference and could keep a removed page alive.
    for key in [&b"StructTreeRoot"[..], b"MarkInfo", b"PageLabels", b"Threads"] {
        root.remove(key);
    }
    crate::assemble_refs::drop_stale_open_action(&dst, &mut root, &kept);
    let rid = dst.add_object(Object::Dictionary(root));
    dst.trailer.set("Root", rid);
    dst.prune_objects();
    dst.renumber_objects();
    dst.compress();

    // 5. Save beside the target and rename, so a failure leaves nothing half-written.
    let tmp = out.with_extension("pdf.tmp");
    dst.save(&tmp)?;
    std::fs::rename(&tmp, out)?;
    Ok(report)
}
