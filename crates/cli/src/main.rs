//! slater: the command-line face of slater-core. Every feature gets a
//! command here before it gets a button, so it can be tested without a GUI.
//!
//! Output is JSON on stdout. Exit codes: 0 ok, 1 failed (JSON or message says why),
//! 2 bad usage.

use std::path::Path;


use serde_json::json;
use slater_core::redact::{redact_and_save, Region, VerifyError};
use slater_core::Rect;

const USAGE: &str = "usage:
  slater --version
  slater info FILE
  slater render FILE PAGE OUT.png
  slater text FILE PAGE
  slater outline FILE
  slater find FILE NEEDLE
  slater ocr SRC OUT   (Windows only for now)
  slater redact SRC OUT PAGE:X0,Y0,X1,Y1... [--include-foreign]
(pages are 0-based; rectangles are page points, origin top left)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["--version"] => {
            // Versions are YYMMDD (see RULES.md); same-day builds bump the middle number.
            println!("slater {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["info", path] => slater_core::info(path).map(|i| println!("{}", json!({ "pages": i.pages }))),
        ["render", path, page, out] => render(path, page, out),
        ["text", path, page] => text(path, page),
        ["outline", path] => outline(path),
        ["find", path, needle] => find(path, needle),
        ["ocr", src, out] => ocr(src, out),
        ["redact", src, out, rest @ ..] if !rest.is_empty() => redact(src, out, rest),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("slater: {e}");
        std::process::exit(1);
    }
}

fn render(path: &str, page: &str, out: &str) -> slater_core::Result<()> {
    std::fs::write(out, slater_core::render_png(path, page.parse()?, 1.0)?)?;
    Ok(())
}

fn text(path: &str, page: &str) -> slater_core::Result<()> {
    let doc = slater_core::doc::Doc::open(path)?;
    let page: usize = page.parse()?;
    if page >= doc.page_count() {
        return Err(format!("the file has {} pages", doc.page_count()).into());
    }
    println!("{}", json!({ "page": page, "text": doc.page_text(page)?.all() }));
    Ok(())
}

fn ocr(src: &str, out: &str) -> slater_core::Result<()> {
    let s = slater_core::ocr::ocr_pdf(Path::new(src), Path::new(out))?;
    println!(
        "{}",
        json!({ "pages_read": s.pages_read, "pages_with_text": s.pages_with_text, "pages_skipped": s.pages_skipped, "words": s.words })
    );
    Ok(())
}

fn find(path: &str, needle: &str) -> slater_core::Result<()> {
    let doc = slater_core::doc::Doc::open(path)?;
    let mut hits = Vec::new();
    for page in 0..doc.page_count() {
        for r in doc.search_page(page, needle)? {
            hits.push(json!({ "page": page, "rect": [r.x0, r.y0, r.x1, r.y1] }));
        }
    }
    println!("{}", json!({ "hits": hits }));
    Ok(())
}

fn outline(path: &str) -> slater_core::Result<()> {
    let items: Vec<_> = slater_core::doc::Doc::open(path)?
        .outline()
        .iter()
        .map(|o| json!({ "level": o.level, "title": o.title, "page": o.page, "top": o.top }))
        .collect();
    println!("{}", json!({ "outline": items }));
    Ok(())
}

fn redact(src: &str, out: &str, rest: &[&str]) -> slater_core::Result<()> {
    let include_foreign = rest.contains(&"--include-foreign");
    let mut regions = Vec::new();
    for arg in rest.iter().filter(|a| **a != "--include-foreign") {
        regions.push(parse_region(arg)?);
    }
    match redact_and_save(Path::new(src), &regions, Path::new(out), include_foreign) {
        Ok(checks) => {
            println!("{}", json!({ "ok": true, "checks": checks }));
            Ok(())
        }
        Err(e) => match e.downcast_ref::<VerifyError>() {
            Some(v) => {
                println!("{}", json!({ "ok": false, "failures": v.0 }));
                std::process::exit(1);
            }
            None => Err(e),
        },
    }
}

/// `PAGE:X0,Y0,X1,Y1`
fn parse_region(s: &str) -> slater_core::Result<Region> {
    let (page, rect) = s.split_once(':').ok_or("region must look like PAGE:X0,Y0,X1,Y1")?;
    let n: Vec<f32> = rect.split(',').map(str::parse).collect::<Result<_, _>>()?;
    let [x0, y0, x1, y1] = n[..] else { return Err("a region needs four numbers".into()) };
    Ok(Region { page: page.parse()?, rect: Rect { x0, y0, x1, y1 } })
}
