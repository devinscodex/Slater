//! slater: the command-line face of slater-core. Every feature gets a
//! command here before it gets a button, so it can be tested without a GUI.
//!
//! Output is JSON on stdout. Exit codes: 0 ok, 1 failed (JSON or message says why),
//! 2 bad usage.

use std::path::Path;


use serde_json::json;
use slater_core::assemble::{assemble, verify, Options, Pick};
use slater_core::redact::{redact_and_save, Region, VerifyError};
use slater_core::Rect;

const USAGE: &str = "usage:
  slater --version
  slater info FILE
  slater render FILE PAGE OUT.png
  slater text FILE PAGE
  slater outline FILE
  slater find FILE NEEDLE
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
        ["merge", out, srcs @ ..] if srcs.len() >= 2 => merge(out, srcs),
        ["extract", src, out, spec] => page_picks(0, spec, 0).and_then(|p| edit(&[src], &p, Options::default(), out)),
        ["ocr", src, out] => ocr(src, out),
        ["split", src, dir, every] => split(src, dir, every),
        ["pages", src, out, steps] => steps_picks(steps).and_then(|p| edit(&[src], &p, Options::default(), out)),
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

/// "1,3,5-8" (1-based) as picks from source `src`.
fn page_picks(src: usize, spec: &str, rotate: i64) -> slater_core::Result<Vec<Pick>> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b): (usize, usize) = (a.trim().parse()?, b.trim().parse()?);
        if a == 0 || b < a {
            return Err(format!("bad page range {part:?}: pages count from 1 and a range goes upward").into());
        }
        out.extend((a..=b).map(|p| Pick::Page { src, page: p - 1, rotate }));
    }
    Ok(out)
}

/// "3,1r,B,2": page 3, page 1 turned a quarter clockwise, a blank page, page 2.
fn steps_picks(steps: &str) -> slater_core::Result<Vec<Pick>> {
    steps
        .split(',')
        .map(|s| {
            let s = s.trim();
            if s.eq_ignore_ascii_case("b") {
                return Ok(Pick::Blank);
            }
            let (num, turns) = match s.strip_suffix(['r', 'R']) {
                Some(n) => (n, 90),
                None => (s, 0),
            };
            let p: usize = num.parse().map_err(|_| format!("bad step {s:?}"))?;
            if p == 0 {
                return Err("pages count from 1".into());
            }
            Ok(Pick::Page { src: 0, page: p - 1, rotate: turns })
        })
        .collect()
}

/// Write the picks, then render the result and check every page against its source.
fn edit(srcs: &[&str], picks: &[Pick], opts: Options, out: &str) -> slater_core::Result<()> {
    let paths: Vec<&Path> = srcs.iter().map(Path::new).collect();
    let report = assemble(&paths, picks, opts, Path::new(out))?;
    let v = verify(&paths, picks, Path::new(out))?;
    if !v.ok() {
        // Fail closed: a copy that does not look like its sources is not left behind.
        let _ = std::fs::remove_file(out);
        println!("{}", json!({ "ok": false, "mismatched_pages": v.mismatched }));
        std::process::exit(1);
    }
    println!(
        "{}",
        json!({ "ok": true, "pages": report.pages, "checked": v.pages_checked, "links_dropped": report.links_dropped,
                "bookmarks_dropped": report.bookmarks_dropped, "fields_renamed": report.fields_renamed })
    );
    Ok(())
}

fn ocr(src: &str, out: &str) -> slater_core::Result<()> {
    use slater_core::{ocr, ocr_models, ocr_paddle::Paddle};
    let dir = ocr_models::default_dir().ok_or("no place to keep models: set SLATER_MODELS")?;
    ocr_models::ensure(&dir, &|m| eprintln!("{m}"))?;
    let engine = Paddle::load(&dir)?;
    let s = ocr::ocr_pdf(Path::new(src), Path::new(out), &|img| engine.recognize(img))?;
    println!("{}", json!({ "ok": true, "pages_read": s.pages_read, "pages_with_text": s.pages_with_text, "pages_skipped_rotated": s.pages_skipped, "words": s.words }));
    Ok(())
}

fn merge(out: &str, srcs: &[&str]) -> slater_core::Result<()> {
    let mut picks = Vec::new();
    for (i, s) in srcs.iter().enumerate() {
        let n = slater_core::info(s)?.pages as usize;
        picks.extend((0..n).map(|p| Pick::Page { src: i, page: p, rotate: 0 }));
    }
    edit(srcs, &picks, Options { wrap_bookmarks: true }, out)
}

fn split(src: &str, dir: &str, every: &str) -> slater_core::Result<()> {
    let every: usize = every.parse()?;
    if every == 0 {
        return Err("split every 0 pages makes no sense".into());
    }
    std::fs::create_dir_all(dir)?;
    let total = slater_core::info(src)?.pages as usize;
    for (k, start) in (0..total).step_by(every).enumerate() {
        let picks: Vec<Pick> = (start..(start + every).min(total)).map(|p| Pick::Page { src: 0, page: p, rotate: 0 }).collect();
        edit(&[src], &picks, Options::default(), &format!("{dir}/part-{}.pdf", k + 1))?;
    }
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
