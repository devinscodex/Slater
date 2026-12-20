//! Slater's window: tab row, toolbar, side panel, page view and the home page.
//! Everything about a document itself lives in `slater-core`; this file lays it
//! out and reacts to the mouse and keyboard.
//!
//! Invariant: nothing here blocks for long. Pages render on demand under a
//! per-frame pixel budget, and a page still being drawn shows a blurrier copy of
//! itself (or plain paper) instead of leaving a hole.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, TextureHandle, TextureOptions, Vec2};
use slater_core::layout::{self, PER_ROW_CHOICES};

use crate::cache::{Cache, Key};
use crate::icons::{icon_button, icon_button_sized, Icon};
use crate::tab::{Tab, PAD};
use crate::{log, recent, theme};

/// About 10% a wheel notch, multiplicative so it feels even at every size.
const WHEEL_STEP: f32 = 1.1;
const CACHE_BYTES: usize = 384 << 20;
/// New page pixels rendered per frame (about two full-window pages).
const PIXELS_PER_FRAME: i64 = 6_000_000;
/// Longest side of a page image; larger would exceed common GPU limits.
const MAX_SIDE: f32 = 8192.0;
const THUMB_SCALE: f32 = 0.2;
const PANEL_WIDTH: f32 = 190.0;
const TAB_NAME_CHARS: usize = 28;

#[derive(PartialEq, Clone, Copy)]
enum PanelTab {
    Pages,
    Outline,
}

pub struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    error: Option<String>,
    panel_open: bool,
    panel_tab: PanelTab,
    dark_pages: bool,
    cache: Cache,
    recents: Vec<PathBuf>,
    show_about: bool,
}

fn uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let mut app = App {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            error: None,
            panel_open: true,
            panel_tab: PanelTab::Pages,
            dark_pages: true,
            cache: Cache::new(CACHE_BYTES),
            recents: recent::load(),
            show_about: false,
        };
        if let Some(p) = path {
            app.open(p);
        }
        app
    }

    // ---- documents -------------------------------------------------------

    fn open(&mut self, path: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.active = i;
            return;
        }
        let started = std::time::Instant::now();
        log::line(&format!("open {}", path.display()));
        match Tab::open(self.next_id, path.clone()) {
            Ok(tab) => {
                log::line(&format!("opened {} pages in {:?}", tab.doc.page_count(), started.elapsed()));
                self.next_id += 1;
                // Open on the contents when the file has them, else on thumbnails.
                self.panel_tab = if tab.outline.is_empty() { PanelTab::Pages } else { PanelTab::Outline };
                recent::add(&mut self.recents, &path);
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                self.error = None;
            }
            Err(e) => {
                log::line(&format!("open failed after {:?}: {e}", started.elapsed()));
                self.error = Some(format!("Could not open {}: {e}", path.display()));
            }
        }
    }

    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let t = self.tabs.remove(i);
        self.cache.drop_tab(t.id);
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        if i < self.active {
            self.active -= 1;
        }
    }

    fn pick_file(&mut self) {
        log::line("file dialog opened");
        let picked = rfd::FileDialog::new()
            .add_filter("Documents", &["pdf", "epub", "xps", "cbz", "mobi", "fb2"])
            .pick_file();
        log::line(&format!("file dialog returned {picked:?}"));
        if let Some(p) = picked {
            self.open(p);
        }
    }

    /// The image of `page` in tab `t` at `scale`. Renders it if the frame's pixel
    /// budget allows, otherwise returns the nearest scale already cached.
    fn image(&mut self, ctx: &egui::Context, t: usize, page: usize, scale: f32, budget: &mut i64) -> Option<TextureHandle> {
        let tab = &self.tabs[t];
        let (pw, ph) = tab.doc.page_sizes()[page];
        let scale = scale.min(MAX_SIDE / pw.max(ph).max(1.0));
        let key = Key { tab: tab.id, page, scale: (scale * 100.0).round().max(1.0) as u32 };
        if let Some(tex) = self.cache.get(key) {
            return Some(tex);
        }
        if *budget <= 0 {
            ctx.request_repaint();
            return self.cache.nearest(tab.id, page, key.scale);
        }
        *budget -= (pw * scale * ph * scale) as i64;
        let mut img = tab.doc.render(page, scale).ok()?;
        if self.dark_pages {
            slater_core::doc::recolor(&mut img, theme::PAGE_BLACK_TO, theme::PAGE_WHITE_TO);
        }
        let color = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba);
        let tex = ctx.load_texture(format!("p{}.{}@{}", key.tab, page, key.scale), color, TextureOptions::LINEAR);
        self.cache.put(key, tex.clone(), img.width * img.height * 4);
        Some(tex)
    }

    // ---- input -----------------------------------------------------------

    fn handle_input(&mut self, ctx: &egui::Context) {
        let (dropped, open, close, zoom_delta, wheel) = ctx.input(|i| {
            let wheel = if i.modifiers.command { i.smooth_scroll_delta.y } else { 0.0 };
            (
                i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>(),
                i.modifiers.command && i.key_pressed(egui::Key::O),
                i.modifiers.command && i.key_pressed(egui::Key::W),
                i.zoom_delta(),
                wheel,
            )
        });
        for p in dropped {
            self.open(p);
        }
        if open {
            self.pick_file();
        }
        if close && !self.tabs.is_empty() {
            self.close_tab(self.active);
        }
        if let Some(t) = self.tabs.get_mut(self.active) {
            if zoom_delta != 1.0 {
                t.set_zoom(t.zoom * zoom_delta);
            } else if wheel != 0.0 {
                t.set_zoom(t.zoom * WHEEL_STEP.powf(wheel.signum()));
            }
        }
    }

    // ---- chrome ----------------------------------------------------------

    fn tab_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let menu = icon_button(ui, Icon::Menu, "Menu", false);
            egui::Popup::menu(&menu).show(|ui| {
                ui.set_min_width(220.0);
                if ui.button("Open...").clicked() {
                    self.pick_file();
                }
                if !self.tabs.is_empty() && ui.button("Close tab").clicked() {
                    self.close_tab(self.active);
                }
                ui.separator();
                if ui.checkbox(&mut self.dark_pages, "Use dark pages").changed() {
                    self.cache.clear();
                }
                ui.separator();
                if ui.button("About Slater").clicked() {
                    self.show_about = true;
                }
                if ui.button("Exit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            let (mut activate, mut close) = (None, None);
            for (i, tab) in self.tabs.iter().enumerate() {
                let active = i == self.active;
                let fill = if active { theme::TAB } else { Color32::TRANSPARENT };
                egui::Frame::new().fill(fill).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name: String = tab.name().chars().take(TAB_NAME_CHARS).collect();
                        let color = if active { theme::TEXT } else { theme::MUTED };
                        let label = ui.add(egui::Label::new(RichText::new(name).color(color)).sense(Sense::click()));
                        if label.clicked() {
                            activate = Some(i);
                        }
                        if label.middle_clicked() {
                            close = Some(i);
                        }
                        if icon_button_sized(ui, Icon::Close, "Close tab (Ctrl+W)", false, 20.0).clicked() {
                            close = Some(i);
                        }
                    });
                });
            }
            if icon_button(ui, Icon::Plus, "Open a file (Ctrl+O)", false).clicked() {
                self.pick_file();
            }
            if let Some(i) = activate {
                self.active = i;
            }
            if let Some(i) = close {
                self.close_tab(i);
            }
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Left cluster. Pages | Outline only shows while the panel does.
            if self.panel_open {
                if ui.selectable_label(self.panel_tab == PanelTab::Pages, "Pages").clicked() {
                    self.panel_tab = PanelTab::Pages;
                }
                if ui.selectable_label(self.panel_tab == PanelTab::Outline, "Outline").clicked() {
                    self.panel_tab = PanelTab::Outline;
                }
            }
            if icon_button(ui, Icon::Sidebar, "Show or hide the panel", self.panel_open).clicked() {
                self.panel_open = !self.panel_open;
            }
            let tab = &mut self.tabs[self.active];
            let count = tab.doc.page_count();
            let edit = ui.add(egui::TextEdit::singleline(&mut tab.page_box).desired_width(36.0));
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Ok(n) = tab.page_box.trim().parse::<usize>() {
                    let n = n.clamp(1, count.max(1)) - 1;
                    tab.jump_to = tab.layout.pages.get(n).map(|p| p.y);
                }
            } else if !edit.has_focus() {
                tab.page_box = (tab.current_page + 1).to_string();
            }
            ui.label(RichText::new(format!("/ {count}")).color(theme::MUTED));

            // Right cluster, right to left. The middle stays empty on purpose.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.per_row_button(ui);
                let tab = &mut self.tabs[self.active];
                if icon_button(ui, Icon::Plus, "Zoom in", false).clicked() {
                    tab.set_zoom(tab.zoom * WHEEL_STEP);
                }
                ui.label(format!("{:>3}%", (tab.zoom * 100.0).round() as i32));
                if icon_button(ui, Icon::Minus, "Zoom out", false).clicked() {
                    tab.set_zoom(tab.zoom / WHEEL_STEP);
                }
            });
        });
    }

    fn per_row_button(&mut self, ui: &mut egui::Ui) {
        let btn = icon_button(ui, Icon::Grid, "Pages per row", false);
        let tab = &mut self.tabs[self.active];
        egui::Popup::menu(&btn).show(|ui| {
            ui.label(RichText::new("Pages per row").color(theme::MUTED));
            ui.horizontal(|ui| {
                if ui.selectable_label(tab.auto_columns, "Auto").clicked() {
                    tab.auto_columns = true;
                }
                for n in PER_ROW_CHOICES {
                    if ui.selectable_label(!tab.auto_columns && tab.arrange.per_row == n, n.to_string()).clicked() {
                        tab.set_per_row(n);
                    }
                }
            });
            if tab.arrange.per_row > 1 {
                ui.checkbox(&mut tab.arrange.cover_alone, "Cover page alone");
            }
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        match self.panel_tab {
            PanelTab::Outline => self.outline_list(ui),
            PanelTab::Pages => self.thumbnails(ui),
        }
    }

    fn outline_list(&mut self, ui: &mut egui::Ui) {
        let tab = &mut self.tabs[self.active];
        if tab.outline.is_empty() {
            ui.label(RichText::new("This file has no contents.").color(theme::MUTED));
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for item in &tab.outline {
                ui.horizontal(|ui| {
                    ui.add_space(item.level as f32 * 12.0);
                    let title: String = item.title.chars().take(60).collect();
                    if ui.selectable_label(item.page == tab.current_page, title).clicked() {
                        tab.jump_to = tab.layout.pages.get(item.page).map(|p| p.y);
                    }
                });
            }
        });
    }

    fn thumbnails(&mut self, ui: &mut egui::Ui) {
        let t = self.active;
        let count = self.tabs[t].doc.page_count();
        let ctx = ui.ctx().clone();
        let mut budget = PIXELS_PER_FRAME / 3;
        egui::ScrollArea::vertical().id_salt(("thumbs", self.tabs[t].id)).show_rows(ui, 150.0, count, |ui, rows| {
            for page in rows {
                let (w0, h0) = self.tabs[t].doc.page_sizes()[page];
                let w = PANEL_WIDTH - 44.0;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, w * h0 / w0), Sense::click());
                match self.image(&ctx, t, page, THUMB_SCALE, &mut budget) {
                    Some(tex) => ui.painter().image(tex.id(), rect, uv(), Color32::WHITE),
                    None => ui.painter().rect_filled(rect, 2.0, theme::HOVER),
                };
                if page == self.tabs[t].current_page {
                    ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                }
                ui.label(RichText::new((page + 1).to_string()).color(theme::MUTED));
                if resp.clicked() {
                    self.tabs[t].jump_to = self.tabs[t].layout.pages.get(page).map(|p| p.y);
                }
            }
        });
    }

    // ---- pages -----------------------------------------------------------

    fn page_view(&mut self, ui: &mut egui::Ui) {
        if self.tabs.is_empty() {
            return self.home(ui);
        }
        let t = self.active;
        self.tabs[t].update_layout(ui.available_width());
        let ctx = ui.ctx().clone();
        let z = self.tabs[t].zoom;
        let mut area = egui::ScrollArea::both().id_salt(self.tabs[t].id).auto_shrink([false, false]);
        if let Some(y) = self.tabs[t].jump_to.take() {
            area = area.vertical_scroll_offset((y * z).max(0.0));
        }
        let paper = if self.dark_pages {
            let [r, g, b] = theme::PAGE_WHITE_TO;
            Color32::from_rgb(r, g, b)
        } else {
            Color32::WHITE
        };
        let mut budget = PIXELS_PER_FRAME;
        let out = area.show_viewport(ui, |ui, view| {
            let (lw, lh) = (self.tabs[t].layout.width, self.tabs[t].layout.height);
            let total = Vec2::new(lw * z + 2.0 * PAD, lh * z + 2.0 * PAD);
            // Centre the grid when it is narrower than the window.
            let left = ((ui.available_width() - total.x) / 2.0).max(0.0);
            let (outer, _) = ui.allocate_exact_size(Vec2::new(total.x + left, total.y), Sense::hover());
            let origin = outer.min + Vec2::new(left + PAD, PAD);
            let scale = z * ctx.pixels_per_point();
            let pages = self.tabs[t].layout.pages.clone();
            let outline_current = self.tabs[t].arrange.per_row >= 4;
            let current = self.tabs[t].current_page;
            for (i, p) in pages.iter().enumerate() {
                let r = Rect::from_min_size(origin + Vec2::new(p.x * z, p.y * z), Vec2::new(p.w * z, p.h * z));
                if r.max.y < outer.min.y + view.min.y - 200.0 || r.min.y > outer.min.y + view.max.y + 200.0 {
                    continue; // far off screen
                }
                ui.painter().rect_filled(r, 0.0, paper);
                if let Some(tex) = self.image(&ctx, t, i, scale, &mut budget) {
                    ui.painter().image(tex.id(), r, uv(), Color32::WHITE);
                }
                if outline_current && i == current {
                    ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                }
            }
        });
        // The page whose top is nearest above 40% down the window is "current".
        let mid = (out.state.clamped_offset().y + out.inner_rect.height() * 0.4) / z - PAD;
        self.tabs[t].current_page = layout::page_at(&self.tabs[t].layout, mid.max(0.0));
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        let mut open_path = None;
        let mut want_dialog = false;
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.18);
            ui.label(RichText::new("Slater").size(34.0).color(theme::TEXT));
            ui.add_space(6.0);
            ui.label(RichText::new("Drop a file here, or").color(theme::MUTED));
            ui.add_space(8.0);
            if ui.button("Open a file...").clicked() {
                want_dialog = true;
            }
            if !self.recents.is_empty() {
                ui.add_space(28.0);
                ui.label(RichText::new("Recent").color(theme::MUTED));
                ui.add_space(4.0);
                for p in &self.recents {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let folder = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    if ui.link(RichText::new(name).color(theme::TEXT)).on_hover_text(folder).clicked() {
                        open_path = Some(p.clone());
                    }
                }
            }
        });
        if want_dialog {
            self.pick_file();
        }
        if let Some(p) = open_path {
            self.open(p);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.cache.begin_frame();
        self.handle_input(&ctx);

        let frame = |c| egui::Frame::new().fill(c).inner_margin(egui::Margin::symmetric(8, 4));
        egui::Panel::top("tabs").frame(frame(theme::CANVAS)).show(ui, |ui| self.tab_row(ui));
        let has_tab = !self.tabs.is_empty();
        if has_tab {
            egui::Panel::top("toolbar").frame(frame(theme::CHROME)).show(ui, |ui| self.toolbar(ui));
        }
        if let Some(msg) = self.error.clone() {
            egui::Panel::top("error").frame(frame(theme::MENU)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(msg).color(theme::TEXT));
                    if ui.button("Dismiss").clicked() {
                        self.error = None;
                    }
                });
            });
        }
        if has_tab && self.panel_open {
            egui::Panel::left("panel")
                .exact_size(PANEL_WIDTH)
                .resizable(false)
                .frame(frame(theme::CANVAS))
                .show(ui, |ui| self.side_panel(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::CANVAS))
            .show(ui, |ui| self.page_view(ui));

        if self.show_about {
            egui::Window::new("About Slater").open(&mut self.show_about).collapsible(false).show(&ctx, |ui| {
                ui.label(format!("Slater {}", env!("CARGO_PKG_VERSION")));
                ui.label(RichText::new("A small PDF editor in Rust.").color(theme::MUTED));
            });
        }
    }
}
