//! slater-core: headless PDF operations. No UI code lives here, so every
//! feature can be tested with plain `cargo test` and driven from the CLI.

use mupdf::{Colorspace, Document, Matrix};

pub mod assemble;
mod assemble_forms;
mod assemble_refs;
mod assemble_verify;
pub mod doc;
pub mod keys;
pub mod layout;
pub mod ocr;
mod ocr_detect;
pub mod ocr_models;
pub mod ocr_paddle;
pub mod outline_view;
pub mod prefs;
pub mod redact;
pub mod text;
pub use mupdf::Rect;
mod redact_glyphs;
mod redact_verify;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Basic facts about a document.
pub struct Info {
    pub pages: i32,
}

pub fn info(path: &str) -> Result<Info> {
    let doc = Document::open(path)?;
    Ok(Info { pages: doc.page_count()? })
}

/// Render one page (0-based) at `zoom` (1.0 = 72 dpi) to PNG bytes.
pub fn render_png(path: &str, page: i32, zoom: f32) -> Result<Vec<u8>> {
    let doc = Document::open(path)?;
    let page = doc.load_page(page)?;
    let pix = page.to_pixmap(&Matrix::new_scale(zoom, zoom), &Colorspace::device_rgb(), false, false)?;
    let mut out = Vec::new();
    pix.write_to(&mut out, mupdf::ImageFormat::PNG)?;
    Ok(out)
}
