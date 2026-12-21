//! The side panel: a Pages | Outline switch over either the page thumbnails or
//! the table of contents, laid out as Darkline's sidebar is (260 px wide, a
//! full-width switch, tall thumbnail rows with the page number under each, one
//! highlighted outline row with fold arrows and a filter).
//!
//! The panel only reads and requests: it asks the tab to go somewhere and the
//! page view does the scrolling next frame.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use slater_core::keys::Command;
use slater_core::outline_view;

use crate::app::{App, Side};
use crate::theme;

/// Height of one thumbnail row, as Darkline's page list.
const ROW_H: f32 = 212.0;
/// The thumbnail fits in a square this many points on a side.
const THUMB_BOX: f32 = 160.0;
const OUTLINE_ROW_H: f32 = 30.0;
const INDENT: f32 = 14.0;
const SWITCH_H: f32 = 32.0;

impl App {
    pub(crate) fn side_panel(&mut self, ui: &mut egui::Ui) {
        self.side_switch(ui);
        ui.add_space(6.0);
        match self.side {
            Side::Pages => self.thumbnails(ui),
            Side::Outline => self.outline_list(ui),
        }
    }

    /// The Pages | Outline switch: a rounded track with the chosen half raised.
    fn side_switch(&mut self, ui: &mut egui::Ui) {
        let (track, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), SWITCH_H), Sense::hover());
        ui.painter().rect_filled(track, 8.0, theme::CHROME);
        let half = track.width() / 2.0;
        for (i, (side, label, cmd)) in [(Side::Pages, "Pages", Command::ShowPages), (Side::Outline, "Outline", Command::ShowOutline)].into_iter().enumerate() {
            let cell = Rect::from_min_size(track.min + Vec2::new(i as f32 * half, 0.0), Vec2::new(half, SWITCH_H)).shrink(3.0);
            let resp = ui.interact(cell, ui.scope_id().with(("side", i)), Sense::click());
            let on = self.side == side;
            if on {
                ui.painter().rect_filled(cell, 6.0, theme::HOVER);
            } else if resp.hovered() {
                ui.painter().rect_filled(cell, 6.0, theme::CANVAS);
            }
            let color = if on { theme::TEXT } else { theme::SECONDARY };
            ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), color);
            let tip = match self.keys.chord(cmd) {
                Some(c) => format!("{label} ({c})"),
                None => label.to_string(),
            };
            if resp.on_hover_text(tip).clicked() {
                self.side = side;
            }
        }
    }

    fn thumbnails(&mut self, ui: &mut egui::Ui) {
        let t = self.active;
        let count = self.tabs[t].doc.page_count();
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let mut budget = crate::app::PIXELS_PER_FRAME / 3;
        let mut area = egui::ScrollArea::vertical().id_salt(("thumbs", self.tabs[t].id)).auto_shrink([false, false]);
        // Follow the view: when the current page changed by scrolling, bring its row to the middle.
        let tab = &mut self.tabs[t];
        if tab.panel_seen != tab.current_page {
            let y = tab.current_page as f32 * ROW_H - (ui.available_height() - ROW_H) / 2.0;
            area = area.vertical_scroll_offset(y.max(0.0));
            tab.panel_seen = tab.current_page;
        }
        let paper = self.paper();
        area.show_rows(ui, ROW_H, count, |ui, rows| {
            for page in rows {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
                let tab = &self.tabs[t];
                let (w0, h0) = tab.doc.page_sizes()[page];
                let fit = (THUMB_BOX / w0.max(1.0)).min(THUMB_BOX / h0.max(1.0));
                let (cur, sel) = (page == tab.current_page, tab.selected == Some(page));
                let scan = tab.scans.pages().binary_search(&page).is_ok();
                if cur {
                    ui.painter().rect_filled(rect, 6.0, theme::PRESSED);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, theme::CHROME);
                }
                // Thumbnail and number sit together, centred in the row.
                let size = Vec2::new(w0 * fit, h0 * fit);
                let block = size.y + 4.0 + 16.0;
                let top = rect.center().y - block / 2.0;
                let thumb = Rect::from_min_size(Pos2::new(rect.center().x - size.x / 2.0, top), size);
                ui.painter().rect_filled(thumb, 0.0, paper);
                if let Some(tex) = self.image(&ctx, t, page, fit * ppp, &mut budget) {
                    ui.painter().image(tex.id(), thumb, crate::app::uv(), Color32::WHITE);
                }
                if scan {
                    badge(ui, thumb, "No text");
                }
                if sel {
                    ui.painter().rect_stroke(thumb, 2.0, Stroke::new(2.0, theme::accent()), egui::StrokeKind::Outside);
                }
                let color = if cur { theme::TEXT } else { theme::MUTED };
                ui.painter().text(Pos2::new(rect.center().x, thumb.bottom() + 4.0), Align2::CENTER_TOP, page + 1, FontId::proportional(12.0), color);
                if resp.clicked() {
                    let tab = &mut self.tabs[t];
                    tab.go_to_page(page);
                    tab.panel_seen = page;
                }
            }
        });
    }

    fn outline_list(&mut self, ui: &mut egui::Ui) {
        let tab = &mut self.tabs[self.active];
        if tab.outline.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("This file has no contents.").color(theme::MUTED));
            return;
        }
        let edit = egui::TextEdit::singleline(&mut tab.filter).hint_text("Filter").desired_width(f32::INFINITY);
        ui.add(edit);
        ui.add_space(4.0);
        let rows = outline_view::listed(&tab.outline, &tab.open, &tab.filter);
        let current = tab.outline_row();
        let nested = tab.outline.iter().any(|o| o.level > 0);
        let mut area = egui::ScrollArea::vertical().id_salt(("outline", tab.id)).auto_shrink([false, false]);
        if tab.panel_seen != tab.current_page {
            if let Some(at) = current.and_then(|c| rows.iter().position(|&r| r == c)) {
                let y = at as f32 * OUTLINE_ROW_H - (ui.available_height() - OUTLINE_ROW_H) / 2.0;
                area = area.vertical_scroll_offset(y.max(0.0));
            }
            tab.panel_seen = tab.current_page;
        }
        let mut clicked = None;
        let mut toggled = None;
        area.show_rows(ui, OUTLINE_ROW_H, rows.len(), |ui, range| {
            for at in range {
                let r = rows[at];
                let item = &tab.outline[r];
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), OUTLINE_ROW_H), Sense::click());
                let on = current == Some(r);
                if on {
                    ui.painter().rect_filled(rect, 6.0, theme::PRESSED);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, theme::CHROME);
                }
                let x0 = rect.left() + 6.0 + item.level as f32 * INDENT;
                let mut text_x = x0 + if nested { 16.0 } else { 0.0 };
                if outline_view::has_children(&tab.outline, r) {
                    let arrow = Rect::from_center_size(Pos2::new(x0 + 6.0, rect.center().y), Vec2::splat(16.0));
                    let hit = ui.interact(arrow, ui.scope_id().with(("fold", r)), Sense::click());
                    paint_arrow(ui, arrow.center(), tab.open[r], if hit.hovered() { theme::TEXT } else { theme::MUTED });
                    if hit.clicked() {
                        toggled = Some(r);
                    }
                } else if nested {
                    text_x = x0 + 16.0;
                }
                let right = rect.right() - 6.0;
                let num = item.page.map(|p| (p + 1).to_string()).unwrap_or_default();
                let num_w = if num.is_empty() { 0.0 } else { 34.0 };
                if !num.is_empty() {
                    ui.painter().text(Pos2::new(right, rect.center().y), Align2::RIGHT_CENTER, &num, FontId::proportional(12.0), theme::MUTED);
                }
                let color = if on { theme::TEXT } else if item.page.is_some() { theme::SECONDARY } else { theme::MUTED };
                let mut job = egui::text::LayoutJob::simple_singleline(item.title.clone(), FontId::proportional(13.0), color);
                job.wrap = egui::text::TextWrapping::truncate_at_width((right - num_w - text_x).max(10.0));
                let galley = ui.painter().layout_job(job);
                ui.painter().galley(Pos2::new(text_x, rect.center().y - galley.size().y / 2.0), galley, color);
                if resp.clicked() && toggled.is_none() {
                    clicked = Some(r);
                }
            }
        });
        if let Some(r) = toggled {
            tab.open[r] = !tab.open[r];
        } else if let Some(r) = clicked {
            tab.go_to_outline(r);
            tab.panel_seen = tab.current_page;
        }
    }
}

/// A fold arrow: points right when closed, down when open.
fn paint_arrow(ui: &egui::Ui, c: Pos2, open: bool, color: Color32) {
    let s = 3.5;
    let pts = if open {
        vec![Pos2::new(c.x - s, c.y - s * 0.6), Pos2::new(c.x + s, c.y - s * 0.6), Pos2::new(c.x, c.y + s * 0.8)]
    } else {
        vec![Pos2::new(c.x - s * 0.6, c.y - s), Pos2::new(c.x - s * 0.6, c.y + s), Pos2::new(c.x + s * 0.8, c.y)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A small label in the bottom right corner of a thumbnail.
fn badge(ui: &egui::Ui, thumb: Rect, text: &str) {
    let font = FontId::proportional(10.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, theme::SECONDARY);
    let r = Rect::from_min_size(thumb.right_bottom() - galley.size() - Vec2::new(10.0, 6.0), galley.size() + Vec2::new(8.0, 2.0));
    ui.painter().rect_filled(r, 8.0, Color32::from_black_alpha(190));
    ui.painter().galley(r.min + Vec2::new(4.0, 1.0), galley, theme::SECONDARY);
}
