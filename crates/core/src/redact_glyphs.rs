//! Reader 3 of the redaction gate: a glyph walk over the saved file using hayro,
//! a pure-Rust PDF interpreter that shares no code with MuPDF.
//!
//! Owns: finding glyphs that survive inside a redacted region, and finding
//! marked text in the page text hayro can map to Unicode. Does not own: the
//! decision to save (see `redact`).
//!
//! Invariant: this reader fails closed. A page it cannot parse, a glyph inside a
//! region with no Unicode mapping, invisible text in a region and a reader that
//! panics are all failures, never passes. "Could not check" must not read as
//! "nothing found".
//!
//! Coordinates: hayro's device space (after /Rotate, origin top left, points)
//! matches MuPDF's page space, so a `Region` rectangle compares directly.

use std::panic::{catch_unwind, AssertUnwindSafe};

use hayro_cmap::BfString;
use hayro_interpret::font::GlyphRun;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro_syntax::Pdf;
use kurbo::{Affine, BezPath, Point, Rect as KRect};

use crate::redact::Region;

/// Failure messages for the saved file `bytes`; empty means no glyph survives.
/// `needles` are lowercase marked strings to look for in the mapped text.
pub fn verify_glyphs(bytes: Vec<u8>, regions: &[Region], needles: &[String]) -> Vec<String> {
    // A parser bug must not unwind through the save path as a silent pass.
    match catch_unwind(AssertUnwindSafe(|| walk(bytes, regions, needles))) {
        Ok(failures) => failures,
        Err(_) => vec!["glyph reader crashed on this file".into()],
    }
}

fn walk(bytes: Vec<u8>, regions: &[Region], needles: &[String]) -> Vec<String> {
    let pdf = match Pdf::new(bytes) {
        Ok(p) => p,
        Err(_) => return vec!["glyph reader could not parse the saved file".into()],
    };
    let cache = InterpreterCache::new();
    let pages = pdf.pages();
    let mut failures = Vec::new();

    for (idx, page) in pages.iter().enumerate() {
        let here: Vec<KRect> = regions
            .iter()
            .filter(|r| r.page as usize == idx)
            .map(|r| KRect::new(r.rect.x0 as f64, r.rect.y0 as f64, r.rect.x1 as f64, r.rect.y1 as f64))
            .collect();
        // Pages with no region are still read for marked text elsewhere.
        let (w, h) = page.render_dimensions();
        let mut ctx = Context::new(
            Affine::new(page.initial_transform(true).as_coeffs()),
            KRect::new(0.0, 0.0, w as f64, h as f64),
            &cache,
            pdf.xref(),
            InterpreterSettings::default(),
        );
        let mut dev = GlyphDevice { regions: &here, page: idx, text: String::new(), failures: Vec::new() };
        interpret_page(page, &mut ctx, &mut dev);
        failures.append(&mut dev.failures);

        let low = dev.text.to_lowercase();
        if needles.iter().any(|n| low.contains(n.as_str())) {
            failures.push(format!("page {}: marked text still in the page text", idx + 1));
        }
    }
    failures
}

struct GlyphDevice<'r> {
    regions: &'r [KRect],
    page: usize,
    /// Mapped text of the whole page, for the needle search.
    text: String,
    failures: Vec<String>,
}

impl GlyphDevice<'_> {
    fn inside(&self, p: Point) -> bool {
        self.regions.iter().any(|r| p.x >= r.x0 && p.x <= r.x1 && p.y >= r.y0 && p.y <= r.y1)
    }
}

impl Device<'_> for GlyphDevice<'_> {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, mode: &DrawMode) {
        for g in run.glyphs() {
            let origin = props.transform * g.transform() * Point::ZERO;
            let mapped = g.as_unicode();
            match &mapped {
                Some(BfString::Char(c)) => self.text.push(*c),
                Some(BfString::String(s)) => self.text.push_str(s),
                None => {}
            }
            if !self.inside(origin) {
                continue;
            }
            // Anything drawn inside a region, visible or not, is a leftover.
            let how = match (mode, &mapped) {
                (DrawMode::Invisible, _) => "invisible text",
                (_, None) => "a glyph with no Unicode mapping",
                _ => "text",
            };
            self.failures.push(format!("page {}: {how} still inside a redacted area", self.page + 1));
        }
    }

    // Paths, images and clips are checked by the pixel reader, not here.
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'_, '_>, _: ImageDrawProps<'_>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
