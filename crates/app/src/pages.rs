//! The page view: the scrolling area of pages, with page numbers and the
//! current-page ring in a grid, and the cache that keeps it from ever blanking.
//!
//! Invariant: a page on screen always shows something. If its sharp image is not
//! ready it shows a smaller one rendered earlier, and at worst plain paper; the
//! sharp one arrives within a few frames under the per-frame render budget.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2};

use crate::app::{uv, App, MAX_SIDE, PIXELS_PER_FRAME};
use crate::cache::Key;
use crate::tab::{Scroll, LABEL_PX, PAD};
use crate::theme;

/// A preview is about this many pixels on its long side: one image serves every zoom.
const PREVIEW_SIDE: f32 = 640.0;
/// Gap left above a page scrolled to, in pixels.
const TOP_GAP: f32 = 12.0;

/// Where a pending scroll request lands.
enum Target {
    Y(f32),
    At(f32, f32),
}

impl App {
    /// The paper colour behind a page while its image loads.
    pub(crate) fn paper(&self) -> Color32 {
        if self.prefs.dark_pages {
            let [r, g, b] = theme::PAGE_WHITE_TO;
            Color32::from_rgb(r, g, b)
        } else {
            Color32::WHITE
        }
    }

    /// The image of `page` in tab `t` at `scale` (pixels per point). Renders it
    /// when the frame's pixel budget allows; until then returns the nearest scale
    /// already cached. A page with nothing cached yet gets a quick preview first.
    pub(crate) fn image(&mut self, ctx: &egui::Context, t: usize, page: usize, scale: f32, budget: &mut i64) -> Option<TextureHandle> {
        let tab = &self.tabs[t];
        let (pw, ph) = tab.doc.page_sizes()[page];
        let longest = pw.max(ph).max(1.0);
        let scale = scale.min(MAX_SIDE / longest);
        let key = Key { tab: tab.id, page, scale: (scale * 100.0).round().max(1.0) as u32 };
        if let Some(tex) = self.cache.get(key) {
            return Some(tex);
        }
        let have = self.cache.nearest(tab.id, page, key.scale);
        let preview = (PREVIEW_SIDE / longest).clamp(0.2, 1.5);
        if have.is_none() && preview < scale {
            // Nothing to show yet: a small render now, the sharp one on a later frame.
            let tex = self.render(ctx, t, page, preview)?;
            *budget -= (pw * preview * ph * preview) as i64;
            ctx.request_repaint();
            return Some(tex);
        }
        if *budget <= 0 {
            ctx.request_repaint();
            return have;
        }
        *budget -= (pw * scale * ph * scale) as i64;
        self.render(ctx, t, page, scale)
    }

    fn render(&mut self, ctx: &egui::Context, t: usize, page: usize, scale: f32) -> Option<TextureHandle> {
        let tab = &self.tabs[t];
        let key = Key { tab: tab.id, page, scale: (scale * 100.0).round().max(1.0) as u32 };
        let mut img = tab.doc.render(page, scale).ok()?;
        if self.prefs.dark_pages {
            slater_core::doc::recolor(&mut img, theme::PAGE_BLACK_TO, theme::PAGE_WHITE_TO);
        }
        let color = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba);
        let tex = ctx.load_texture(format!("p{}.{}@{}", key.tab, page, key.scale), color, TextureOptions::LINEAR);
        self.cache.put(key, tex.clone(), img.width * img.height * 4);
        Some(tex)
    }

    pub(crate) fn page_view(&mut self, ui: &mut egui::Ui) {
        if self.tabs.is_empty() {
            return self.home(ui);
        }
        let t = self.active;
        self.tabs[t].update_layout(ui.available_width());
        let ctx = ui.ctx().clone();
        let (z, ppp) = (self.tabs[t].zoom, ctx.pixels_per_point());
        let mut area = egui::ScrollArea::both().id_salt(self.tabs[t].id).auto_shrink([false, false]);
        match self.scroll_target(t) {
            Some(Target::Y(o)) => area = area.vertical_scroll_offset(o.max(0.0)),
            Some(Target::At(x, y)) => area = area.vertical_scroll_offset(y.max(0.0)).horizontal_scroll_offset(x.max(0.0)),
            None => {}
        }
        let paper = self.paper();
        let mut budget = PIXELS_PER_FRAME;
        let out = area.show_viewport(ui, |ui, view| {
            let (lw, lh) = (self.tabs[t].layout.width, self.tabs[t].layout.height);
            let total = Vec2::new(lw * z + 2.0 * PAD, lh * z + 2.0 * PAD);
            // Centre the pages when they are narrower than the window.
            let left = ((ui.available_width() - total.x) / 2.0).max(0.0);
            let (outer, _) = ui.allocate_exact_size(Vec2::new(total.x + left, total.y), Sense::hover());
            let origin = outer.min + Vec2::new(left + PAD, PAD);
            let grid = self.tabs[t].is_grid();
            let current = self.tabs[t].current_page;
            let pages = self.tabs[t].layout.pages.clone();
            for (i, p) in pages.iter().enumerate() {
                let r = Rect::from_min_size(origin + Vec2::new(p.x * z, p.y * z), Vec2::new(p.w * z, p.h * z));
                let below = if grid { LABEL_PX + 8.0 } else { 0.0 };
                if r.max.y + below < outer.min.y + view.min.y - 200.0 || r.min.y > outer.min.y + view.max.y + 200.0 {
                    continue; // far off screen
                }
                // Darkline's page shadow: a soft drop below the page.
                let shadow = egui::epaint::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(107) };
                ui.painter().add(shadow.as_shape(r, 0.0));
                ui.painter().rect_filled(r, 0.0, paper);
                if let Some(tex) = self.image(&ctx, t, i, z * ppp, &mut budget) {
                    ui.painter().image(tex.id(), r, uv(), Color32::WHITE);
                }
                if grid {
                    let on = i == current;
                    ui.painter().text(
                        Pos2::new(r.center().x, r.bottom() + 4.0),
                        Align2::CENTER_TOP,
                        i + 1,
                        FontId::proportional(12.0),
                        if on { theme::TEXT } else { theme::MUTED },
                    );
                    if on {
                        ui.painter().rect_stroke(r.expand(3.0), 4.0, Stroke::new(2.0, theme::accent()), egui::StrokeKind::Outside);
                    }
                }
                for (b, current) in self.tabs[t].find_rects(i) {
                    let rr = Rect::from_min_max(r.min + Vec2::new(b.x0 * z, b.y0 * z), r.min + Vec2::new(b.x1 * z, b.y1 * z));
                    // Darkline's search ink: amber for hits, ember for the current one.
                    let c = if current { Color32::from_rgba_unmultiplied(0xea, 0x58, 0x0c, 115) } else { Color32::from_rgba_unmultiplied(0xf5, 0x9e, 0x0b, 102) };
                    ui.painter().rect_filled(rr, 1.0, c);
                }
                // Grid: click selects the page. Columns and spreads: drag selects text.
                // Any multi-page view: double-click opens the page alone at 100%.
                let resp = ui.interact(r, ui.scope_id().with(("page", i)), Sense::click_and_drag());
                let multi = self.tabs[t].arrange.per_row >= 2;
                if resp.double_clicked() && multi {
                    self.tabs[t].open_single(i);
                } else if grid {
                    if resp.clicked() {
                        self.tabs[t].selected = Some(i);
                        self.tabs[t].current_page = i;
                    }
                } else {
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                    }
                    let at = |tab: &mut crate::tab::Tab, ui: &egui::Ui| {
                        let p = ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.min);
                        tab.text(i).index_at((p.x - r.min.x) / z, (p.y - r.min.y) / z)
                    };
                    if resp.drag_started() {
                        let a = at(&mut self.tabs[t], ui);
                        self.tabs[t].sel = Some(crate::tab::Sel { page: i, anchor: a, head: a });
                    } else if resp.dragged() {
                        let h = at(&mut self.tabs[t], ui);
                        if let Some(s) = self.tabs[t].sel.as_mut().filter(|s| s.page == i) {
                            s.head = h;
                        }
                    } else if resp.clicked() {
                        self.tabs[t].sel = None;
                    }
                    for b in self.tabs[t].selection_rects(i) {
                        let rr = Rect::from_min_max(r.min + Vec2::new(b.x0 * z, b.y0 * z), r.min + Vec2::new(b.x1 * z, b.y1 * z));
                        ui.painter().rect_filled(rr, 0.0, theme::accent().gamma_multiply(0.35));
                    }
                }
            }
        });
        let tab = &mut self.tabs[t];
        tab.scroll_y = out.state.clamped_offset().y;
        tab.scroll_x = out.state.clamped_offset().x;
        tab.view_w = out.inner_rect.width();
        tab.view_origin = out.inner_rect.min;
        tab.view_h = out.inner_rect.height();
        tab.update_current();
    }

    /// The vertical scroll offset a pending request asks for, in pixels, if any.
    fn scroll_target(&mut self, t: usize) -> Option<Target> {
        let tab = &mut self.tabs[t];
        let z = tab.zoom;
        match tab.scroll.take()? {
            Scroll::At(x, y) => Some(Target::At(x, y)),
            Scroll::Top(y) => Some(Target::Y(y * z + PAD - TOP_GAP)),
            Scroll::Page(i) => tab.layout.pages.get(i).map(|p| Target::Y(p.y * z + PAD - TOP_GAP)),
            Scroll::Reveal(i) => {
                let p = tab.layout.pages.get(i)?;
                let top = p.y * z + PAD;
                let bottom = top + p.h * z + LABEL_PX + 8.0;
                if top - TOP_GAP < tab.scroll_y {
                    Some(Target::Y(top - TOP_GAP))
                } else if bottom + TOP_GAP > tab.scroll_y + tab.view_h {
                    Some(Target::Y(bottom + TOP_GAP - tab.view_h))
                } else {
                    None
                }
            }
        }
    }
}
