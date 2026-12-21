//! The real recogniser on a real scan. Needs the models (38 MB), so it runs only when
//! `SLATER_MODELS` points at a folder that already has them; otherwise it says so and passes.

use slater_core::{ocr, ocr_models, ocr_paddle::Paddle, doc::Doc};
use std::path::Path;

#[test]
fn a_scanned_form_becomes_searchable_and_a_second_run_leaves_it_alone() {
    let Some(dir) = std::env::var_os("SLATER_MODELS").map(std::path::PathBuf::from).filter(|d| ocr_models::present(d)) else {
        eprintln!("skipped: SLATER_MODELS has no models");
        return;
    };
    let scan = Path::new(&std::env::var("HOME").unwrap()).join("slater-testdata/scans/form-1.pdf");
    if !scan.exists() {
        eprintln!("skipped: no test scan at {}", scan.display());
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let (out, again) = (tmp.path().join("o.pdf"), tmp.path().join("o2.pdf"));
    let engine = Paddle::load(&dir).unwrap();
    let s = ocr::ocr_pdf(&scan, &out, &|img| engine.recognize(img)).unwrap();
    assert_eq!((s.pages_read, s.pages_with_text), (1, 0));
    assert!(s.words > 150, "{s:?}");
    let doc = Doc::open(out.to_str().unwrap()).unwrap();
    assert!(!doc.search_page(0, "Jacksonville").unwrap().is_empty(), "a word on the form can be found");
    let s2 = ocr::ocr_pdf(&out, &again, &|img| engine.recognize(img)).unwrap();
    assert_eq!(s2.pages_read, 0, "a page that already has text is not read again");
}
