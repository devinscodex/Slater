//! Form fields and layers across an assembly: which fields still have a widget on a
//! kept page, which names collide between merged files, and the union of layers.
//!
//! Owns: the catalog's `/AcroForm` and `/OCProperties` for the output.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};

use crate::assemble::{get, Report, Src};

/// Keep a field if it, or any of its kids, has a widget on a kept page. Prunes `/Kids` as it goes.
fn filter_field(dst: &mut Document, id: ObjectId, widgets: &HashSet<ObjectId>) -> bool {
    let kids = dst.get_dictionary(id).ok().and_then(|d| d.get(b"Kids").ok()).and_then(|k| k.as_array().ok()).cloned();
    match kids {
        Some(ks) => {
            let keep: Vec<Object> = ks.into_iter().filter(|k| k.as_reference().is_ok_and(|kid| filter_field(dst, kid, widgets))).collect();
            let any = !keep.is_empty();
            if let Ok(d) = dst.get_dictionary_mut(id) {
                d.set("Kids", Object::Array(keep));
            }
            any
        }
        None => widgets.contains(&id),
    }
}

/// The partial name of a field.
fn field_name(dst: &Document, id: ObjectId) -> Option<Vec<u8>> {
    match dst.get_dictionary(id).ok()?.get(b"T").ok()? {
        Object::String(s, _) => Some(s.clone()),
        _ => None,
    }
}

/// Rebuild `/AcroForm`: the fields that still have a widget on a kept page, from every
/// source, with colliding names made unique ("email" in a second file becomes "email_2").
pub(crate) fn fix_forms(dst: &mut Document, root: &mut Dictionary, srcs: &[Src], order: &[ObjectId], report: &mut Report) -> crate::Result<()> {
    let mut widgets: HashSet<ObjectId> = HashSet::new();
    for &pg in order {
        if let Ok(Object::Array(a)) = dst.get_dictionary(pg)?.get(b"Annots").map(|a| crate::assemble::deref(dst, a)) {
            widgets.extend(a.iter().filter_map(|x| x.as_reference().ok()));
        }
    }
    let mut fields: Vec<Object> = Vec::new();
    let mut taken: HashSet<Vec<u8>> = HashSet::new();
    let mut first: Option<Dictionary> = None;
    let mut need_appearances = false;
    for s in srcs {
        let Some(af) = s.doc.catalog().ok().and_then(|c| get(&s.doc, c, b"AcroForm")).and_then(|a| a.as_dict().ok()).cloned() else { continue };
        if let Some(Object::Array(fs)) = get(&s.doc, &af, b"Fields") {
            for f in fs {
                let Ok(id) = f.as_reference() else { continue };
                if !filter_field(dst, id, &widgets) {
                    continue;
                }
                if let Some(name) = field_name(dst, id) {
                    let mut unique = name.clone();
                    let mut n = 1;
                    while !taken.insert(unique.clone()) {
                        n += 1;
                        unique = [name.clone(), format!("_{n}").into_bytes()].concat();
                    }
                    if unique != name {
                        dst.get_dictionary_mut(id)?.set("T", Object::String(unique, StringFormat::Literal));
                        report.fields_renamed += 1;
                    }
                }
                fields.push(f.clone());
            }
        }
        need_appearances |= af.get(b"NeedAppearances").ok().and_then(|v| v.as_bool().ok()).unwrap_or(false);
        first.get_or_insert(af);
    }
    root.remove(b"AcroForm");
    if let (false, Some(mut af)) = (fields.is_empty(), first) {
        af.set("Fields", Object::Array(fields));
        if need_appearances {
            af.set("NeedAppearances", true);
        }
        root.set("AcroForm", Object::Dictionary(af));
    }
    Ok(())
}

/// `/OCProperties`: every source's layers together, with the first source's settings as the base.
pub(crate) fn merge_layers(_dst: &mut Document, root: &mut Dictionary, srcs: &[Src]) {
    let list = |d: &Document, dc: &Dictionary, k: &[u8]| get(d, dc, k).and_then(|a| a.as_array().ok()).cloned().unwrap_or_default();
    let (mut ocgs, mut on, mut off, mut order) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut base: Option<Dictionary> = None;
    for s in srcs {
        let Some(oc) = s.doc.catalog().ok().and_then(|c| get(&s.doc, c, b"OCProperties")).and_then(|a| a.as_dict().ok()).cloned() else { continue };
        ocgs.extend(list(&s.doc, &oc, b"OCGs"));
        if let Some(d) = get(&s.doc, &oc, b"D").and_then(|a| a.as_dict().ok()) {
            on.extend(list(&s.doc, d, b"ON"));
            off.extend(list(&s.doc, d, b"OFF"));
            order.extend(list(&s.doc, d, b"Order"));
        }
        base.get_or_insert(oc);
    }
    root.remove(b"OCProperties");
    if let Some(mut oc) = base {
        let mut d = oc.get(b"D").ok().and_then(|d| d.as_dict().ok()).cloned().unwrap_or_default();
        oc.set("OCGs", Object::Array(ocgs));
        for (k, v) in [("ON", on), ("OFF", off), ("Order", order)] {
            if v.is_empty() {
                d.remove(k.as_bytes());
            } else {
                d.set(k, Object::Array(v));
            }
        }
        oc.set("D", Object::Dictionary(d));
        root.set("OCProperties", Object::Dictionary(oc));
    }
}
