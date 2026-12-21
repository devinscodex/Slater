//! What points at pages: link annotations, named destinations, bookmarks, and the
//! open action. After pages are dropped or reordered, each of these must still land
//! on the right page or be removed, never left dangling.
//!
//! Owns: reading named destinations, rewriting or dropping links, rebuilding the
//! bookmark tree. Does not own: the page list itself (see `assemble.rs`).

use std::collections::HashMap;

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, StringFormat};

use crate::assemble::{deref, dict, get, Options, Report, Src};

/// Walk a name tree (or the flat old-style `/Dests` dictionary) into (name, value) pairs.
fn name_tree(d: &Document, node: &Object, out: &mut Vec<(Vec<u8>, Object)>) {
    let Some(nd) = dict(d, node) else { return };
    if let Some(Object::Array(names)) = get(d, nd, b"Names") {
        for p in names.chunks(2) {
            if let (Some(Object::String(n, _)), Some(v)) = (p.first(), p.get(1)) {
                out.push((n.clone(), v.clone()));
            }
        }
    }
    if let Some(Object::Array(kids)) = get(d, nd, b"Kids") {
        for k in kids {
            name_tree(d, k, out);
        }
    }
}

/// All named destinations of a document, by name.
pub(crate) fn named_destinations(d: &Document) -> HashMap<Vec<u8>, Object> {
    let mut found = Vec::new();
    if let Ok(cat) = d.catalog() {
        if let Some(dests) = get(d, cat, b"Names").and_then(|n| dict(d, n)).and_then(|n| n.get(b"Dests").ok()) {
            name_tree(d, dests, &mut found);
        }
        // The old form: a dictionary of name -> destination straight in the catalog.
        if let Some(Object::Dictionary(old)) = get(d, cat, b"Dests") {
            for (k, v) in old.iter() {
                found.push((k.clone(), v.clone()));
            }
        }
    }
    found.into_iter().collect()
}

/// The page a destination lands on: an explicit array, a `/D` dictionary, or a name looked up in `names`.
fn dest_page(d: &Document, o: &Object, names: &HashMap<Vec<u8>, Object>) -> Option<ObjectId> {
    match deref(d, o) {
        Object::Array(a) => a.first().and_then(|x| x.as_reference().ok()),
        Object::Dictionary(dc) => dc.get(b"D").ok().and_then(|x| dest_page(d, x, names)),
        Object::String(s, _) | Object::Name(s) => names.get(s).and_then(|v| dest_page(d, v, names)),
        _ => None,
    }
}

/// The destination of a bookmark or link: `/Dest`, or the `/D` of a GoTo action.
fn item_dest<'a>(d: &'a Document, it: &'a Dictionary) -> Option<&'a Object> {
    if let Ok(x) = it.get(b"Dest") {
        return Some(x);
    }
    let a = get(d, it, b"A")?.as_dict().ok()?;
    (a.get(b"S").ok()?.as_name().ok()? == b"GoTo").then(|| a.get(b"D").ok()).flatten()
}

fn set_item_dest(it: &mut Dictionary, v: Object) {
    if it.has(b"Dest") {
        it.set("Dest", v);
    } else if let Ok(Object::Dictionary(a)) = it.get_mut(b"A") {
        a.set("D", v);
    }
}

/// Rewrite links, named destinations and bookmarks for the new page set.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fix_references(
    dst: &mut Document,
    root: &mut Dictionary,
    srcs: &[Src],
    kept: &HashMap<ObjectId, usize>,
    order: &[ObjectId],
    multi: bool,
    opts: Options,
    report: &mut Report,
) -> crate::Result<()> {
    // Named destinations that still land on a kept page. On a merge the names get a
    // per-source prefix so two files that both have a "chapter1" do not collide.
    let mut new_names: Vec<(Vec<u8>, Object)> = Vec::new();
    let mut name_map: Vec<HashMap<Vec<u8>, Vec<u8>>> = vec![HashMap::new(); srcs.len()];
    for (si, s) in srcs.iter().enumerate() {
        for (n, v) in &s.names {
            if dest_page(dst, v, &s.names).is_some_and(|pg| kept.contains_key(&pg)) {
                let nn = if multi { [format!("d{si}:").into_bytes(), n.clone()].concat() } else { n.clone() };
                name_map[si].insert(n.clone(), nn.clone());
                new_names.push((nn, deref(dst, v).clone()));
            }
        }
    }
    new_names.sort_by(|a, b| a.0.cmp(&b.0));

    // Links on kept pages: drop those whose target page is gone, point the rest at the new names.
    let page_src: HashMap<ObjectId, usize> = srcs.iter().enumerate().flat_map(|(si, s)| s.pages.iter().map(move |p| (*p, si))).collect();
    for &pg in order {
        let Some(&si) = page_src.get(&pg) else { continue };
        let Some(Object::Array(list)) = dst.get_dictionary(pg)?.get(b"Annots").ok().map(|a| deref(dst, a).clone()) else { continue };
        let mut keep = Vec::new();
        for a in list {
            let id = a.as_reference().ok();
            let is_link = dict(dst, &a).and_then(|ad| ad.get(b"Subtype").ok()).and_then(|s| s.as_name().ok()) == Some(b"Link");
            let (mut drop, mut rename) = (false, None);
            if let (true, Some(ad)) = (is_link, dict(dst, &a)) {
                if let Some(dest) = item_dest(dst, ad) {
                    let target = dest_page(dst, dest, &srcs[si].names);
                    drop = target.is_none_or(|t| !kept.contains_key(&t));
                    if let Object::String(s, _) = deref(dst, dest) {
                        rename = name_map[si].get(s).cloned();
                    }
                }
            }
            if drop {
                report.links_dropped += 1;
                if let Some(id) = id {
                    dst.objects.remove(&id);
                }
                continue;
            }
            if let (Some(nn), Some(id)) = (rename, id) {
                if let Ok(Object::Dictionary(ad)) = dst.get_object_mut(id) {
                    set_item_dest(ad, Object::String(nn, StringFormat::Literal));
                }
            }
            keep.push(a);
        }
        dst.get_dictionary_mut(pg)?.set("Annots", Object::Array(keep));
    }

    // Bookmarks: keep those that still land on a kept page, promote the children of those that do not.
    let mut top: Vec<Node> = Vec::new();
    for (si, s) in srcs.iter().enumerate() {
        let first = s
            .doc
            .catalog()
            .ok()
            .and_then(|c| get(&s.doc, c, b"Outlines"))
            .and_then(|o| o.as_dict().ok())
            .and_then(|o| o.get(b"First").ok())
            .and_then(|x| x.as_reference().ok());
        let kids = collect(dst, first, &s.names, kept, &mut report.bookmarks_dropped);
        if multi {
            rewrite_names(dst, &kids, &name_map[si]);
        }
        if opts.wrap_bookmarks {
            if let Some(&fp) = s.pages.iter().find(|p| kept.contains_key(p)) {
                let id = dst.add_object(dictionary! {
                    "Title" => Object::String(s.label.clone().into_bytes(), StringFormat::Literal),
                    "Dest" => vec![Object::Reference(fp), "Fit".into()],
                });
                top.push(Node { id, kids });
            }
        } else {
            top.extend(kids);
        }
    }
    root.remove(b"Outlines");
    if !top.is_empty() {
        let oid = dst.new_object_id();
        dst.objects.insert(oid, Object::Dictionary(dictionary! { "Type" => "Outlines" }));
        let count = link_tree(dst, oid, &top);
        let d = dst.get_dictionary_mut(oid)?;
        d.set("First", top[0].id);
        d.set("Last", top[top.len() - 1].id);
        d.set("Count", count);
        root.set("Outlines", oid);
    }

    // Named destinations go back as one flat name-tree node.
    root.remove(b"Names");
    root.remove(b"Dests");
    if !new_names.is_empty() {
        let arr: Vec<Object> = new_names.into_iter().flat_map(|(n, v)| [Object::String(n, StringFormat::Literal), v]).collect();
        let node = dst.add_object(dictionary! { "Names" => arr });
        root.set("Names", dictionary! { "Dests" => node });
    }
    Ok(())
}

/// A bookmark and its surviving children.
struct Node {
    id: ObjectId,
    kids: Vec<Node>,
}

fn collect(d: &Document, first: Option<ObjectId>, names: &HashMap<Vec<u8>, Object>, kept: &HashMap<ObjectId, usize>, dropped: &mut usize) -> Vec<Node> {
    let mut out = Vec::new();
    let mut cur = first;
    while let Some(id) = cur {
        let Ok(it) = d.get_dictionary(id) else { break };
        let kids = collect(d, it.get(b"First").ok().and_then(|x| x.as_reference().ok()), names, kept, dropped);
        // A bookmark with no destination at all (a plain heading) stays.
        let alive = item_dest(d, it).is_none_or(|x| dest_page(d, x, names).is_some_and(|p| kept.contains_key(&p)));
        if alive {
            out.push(Node { id, kids });
        } else {
            *dropped += 1;
            out.extend(kids);
        }
        cur = it.get(b"Next").ok().and_then(|x| x.as_reference().ok());
    }
    out
}

fn rewrite_names(dst: &mut Document, nodes: &[Node], map: &HashMap<Vec<u8>, Vec<u8>>) {
    for n in nodes {
        if let Ok(Object::Dictionary(d)) = dst.get_object_mut(n.id) {
            let cur = match d.get(b"Dest") {
                Ok(Object::String(s, _)) => Some(s.clone()),
                _ => None,
            };
            if let Some(nn) = cur.and_then(|c| map.get(&c).cloned()) {
                set_item_dest(d, Object::String(nn, StringFormat::Literal));
            }
        }
        rewrite_names(dst, &n.kids, map);
    }
}

/// Set Parent, Prev, Next, First, Last and Count on a tree of bookmarks; returns how many there are.
fn link_tree(dst: &mut Document, parent: ObjectId, items: &[Node]) -> i64 {
    let mut total = 0;
    for (i, n) in items.iter().enumerate() {
        let below = link_tree(dst, n.id, &n.kids);
        total += 1 + below;
        if let Ok(d) = dst.get_dictionary_mut(n.id) {
            for k in [&b"Prev"[..], b"Next", b"First", b"Last", b"Count"] {
                d.remove(k);
            }
            d.set("Parent", parent);
            if i > 0 {
                d.set("Prev", items[i - 1].id);
            }
            if let Some(next) = items.get(i + 1) {
                d.set("Next", next.id);
            }
            if let (Some(f), Some(l)) = (n.kids.first(), n.kids.last()) {
                d.set("First", f.id);
                d.set("Last", l.id);
                d.set("Count", below);
            }
        }
    }
    total
}

/// An open action that jumps to a page no longer in the file would keep that page alive; remove it.
pub(crate) fn drop_stale_open_action(dst: &Document, root: &mut Dictionary, kept: &HashMap<ObjectId, usize>) {
    let stale = match root.get(b"OpenAction").ok().map(|o| deref(dst, o)) {
        Some(Object::Array(a)) => a.first().and_then(|x| x.as_reference().ok()).is_some_and(|p| !kept.contains_key(&p)),
        Some(Object::Dictionary(_)) => true, // an action: it may name any page, so it does not survive editing
        _ => false,
    };
    if stale {
        root.remove(b"OpenAction");
    }
}
