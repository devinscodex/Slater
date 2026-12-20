//! Slater's window. This file holds the state and the layout of the window: tab
//! row, toolbar, side panel and the page view. Anything about the PDF itself
//! lives in `slater-core`.
//!
//! Invariant: nothing here blocks for long. Pages render on demand, a couple per
//! frame, and unfinished pages draw as plain paper until their image arrives.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, TextureHandle, TextureOptions, Vec2};
use slater_core::doc::Doc;
use slater_core::layout::{self, Arrange, Layout, PER_ROW_CHOICES};

use crate::icons::{icon_button, Icon};
use crate::log;
use crate::theme;

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 8.0;
/// About 10% a wheel notch, multiplicative so it feels even at every size.
const WHEEL_STEP: f32 = 1.1;
/// Textures kept at once; the oldest are dropped first.
const MAX_TEXTURES: usize = 48;
/// New page images rendered per frame, so scrolling stays smooth.
const RENDERS_PER_FRAME: usize = 3;
const THUMB_SCALE: f32 = 0.2;
const PANEL_WIDTH: f32 = 180.0;

#[derive(PartialEq, Clone, Copy)]
enum PanelTab {
    Pages,
    Outline,
}

/// A rendered page image, keyed by page and the scale it was drawn at.
#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct TexKey {
    page: usize,
    /// Scale in hundredths of a pixel per point.
    scale: u32,
}

pub struct App {
    doc: Option<Doc>,
    path: Option<PathBuf>,
    error: Option<String>,

    /// Pixels per point at 100%.
    zoom: f32,
    arrange: Arrange,
    /// Auto picks pages per row from the window width.
    auto_columns: bool,
    dark_pages: bool,
    layout: Layout,
    layout_key: (usize, Arrange),

    panel_open: bool,
    panel_tab: PanelTab,
    page_box: String,
    /// Content y (points) to scroll to next frame, from the page box or panel.
    jump_to: Option<f32>,
    current_page: usize,
    /// Fit the page width to the window on the next frame (after opening a file).
    fit_pending: bool,

    textures: HashMap<TexKey, (TextureHandle, u64)>,
    tick: u64,
    show_about: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let mut app = App {
            doc: None,
            path: None,
            error: None,
            zoom: 1.0,
            arrange: Arrange::default(),
            auto_columns: true,
            dark_pages: true,
            layout: layout::layout(&[], Arrange::default()),
            layout_key: (0, Arrange::default()),
            panel_open: true,
            panel_tab: PanelTab::Pages,
            page_box: "1".into(),
            jump_to: None,
            current_page: 0,
            fit_pending: false,
            textures: HashMap::new(),
            tick: 0,
            show_about: false,
        };
        if let Some(p) = path {
            app.open(p);
        }
        app
    }

    fn open(&mut self, path: PathBuf) {
        let started = std::time::Instant::now();
        log::line(&format!("open {}", path.display()));
        let result = Doc::open(&path.to_string_lossy());
        match &result {
            Ok(d) => log::line(&format!("opened {} pages in {:?}", d.page_count(), started.elapsed())),
            Err(e) => log::line(&format!("open failed after {:?}: {e}", started.elapsed())),
        }
        match result {
            Ok(doc) => {
                self.doc = Some(doc);
                self.path = Some(path);
                self.error = None;
                self.textures.clear();
                self.current_page = 0;
                self.page_box = "1".into();
                self.jump_to = Some(0.0);
                self.fit_pending = true;
                self.layout_key = (usize::MAX, self.arrange); // force a relayout
            }
            Err(e) => self.error = Some(format!("Could not open the file: {e}")),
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

    fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Recompute pages per row (Auto) and the page rectangles when anything they
    /// depend on changed.
    fn relayout(&mut self, avail_width: f32) {
        let Some(doc) = &self.doc else { return };
        if self.auto_columns {
            self.arrange.per_row = layout::auto_per_row(doc.page_sizes(), avail_width, self.zoom);
        }
        let key = (doc.page_count(), self.arrange);
        if key != self.layout_key {
            self.layout = layout::layout(doc.page_sizes(), self.arrange);
            self.layout_key = key;
        }
    }

    /// The image for `page` at `scale`, rendering it if there is budget left this frame.
    fn texture(&mut self, ctx: &egui::Context, page: usize, scale: f32, budget: &mut usize) -> Option<TextureHandle> {
        let key = TexKey { page, scale: (scale * 100.0).round() as u32 };
        self.tick += 1;
        if let Some((t, used)) = self.textures.get_mut(&key) {
            *used = self.tick;
            return Some(t.clone());
        }
        if *budget == 0 {
            ctx.request_repaint();
            return None;
        }
        *budget -= 1;
        let mut img = self.doc.as_ref()?.render(page, scale).ok()?;
        if self.dark_pages {
            slater_core::doc::recolor(&mut img, theme::PAGE_BLACK_TO, theme::PAGE_WHITE_TO);
        }
        let color = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba);
        let tex = ctx.load_texture(format!("p{}@{}", key.page, key.scale), color, TextureOptions::LINEAR);
        self.textures.insert(key, (tex.clone(), self.tick));
        if self.textures.len() > MAX_TEXTURES {
            if let Some(old) = self.textures.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k) {
                self.textures.remove(&old);
            }
        }
        Some(tex)
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let (dropped, open, zoom_delta, scroll_zoom) = ctx.input(|i| {
            let wheel = if i.modifiers.command { i.smooth_scroll_delta.y } else { 0.0 };
            (
                i.raw.dropped_files.first().map(|f| f.path().to_path_buf()),
                i.modifiers.command && i.key_pressed(egui::Key::O),
                i.zoom_delta(),
                wheel,
            )
        });
        if let Some(p) = dropped {
            self.open(p);
        }
        if open {
            self.pick_file();
        }
        if zoom_delta != 1.0 {
            self.set_zoom(self.zoom * zoom_delta);
        } else if scroll_zoom != 0.0 {
            self.set_zoom(self.zoom * WHEEL_STEP.powf(scroll_zoom.signum()));
        }
    }

    fn tab_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let menu = icon_button(ui, Icon::Menu, "Menu", false);
            egui::Popup::menu(&menu).show(|ui| {
                ui.set_min_width(220.0);
                if ui.button("Open...").clicked() {
                    self.pick_file();
                }
                ui.separator();
                ui.checkbox(&mut self.dark_pages, "Use dark pages");
                ui.separator();
                if ui.button("About Slater").clicked() {
                    self.show_about = true;
                }
                if ui.button("Exit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if let Some(p) = &self.path {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(RichText::new(name).color(theme::TEXT));
            }
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Left cluster: panel switch, panel toggle, page box.
            if ui.selectable_label(self.panel_open && self.panel_tab == PanelTab::Pages, "Pages").clicked() {
                self.panel_open = true;
                self.panel_tab = PanelTab::Pages;
            }
            if ui.selectable_label(self.panel_open && self.panel_tab == PanelTab::Outline, "Outline").clicked() {
                self.panel_open = true;
                self.panel_tab = PanelTab::Outline;
            }
            if icon_button(ui, Icon::Sidebar, "Show or hide the panel", self.panel_open).clicked() {
                self.panel_open = !self.panel_open;
            }
            let count = self.doc.as_ref().map_or(0, Doc::page_count);
            let edit = ui.add(egui::TextEdit::singleline(&mut self.page_box).desired_width(36.0));
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Ok(n) = self.page_box.trim().parse::<usize>() {
                    let n = n.clamp(1, count.max(1)) - 1;
                    self.jump_to = self.layout.pages.get(n).map(|p| p.y);
                }
            } else if !edit.has_focus() {
                self.page_box = (self.current_page + 1).to_string();
            }
            ui.label(RichText::new(format!("/ {count}")).color(theme::MUTED));

            // Right cluster, right to left. The middle stays empty on purpose.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.per_row_button(ui);
                if icon_button(ui, Icon::Plus, "Zoom in", false).clicked() {
                    self.set_zoom(self.zoom * WHEEL_STEP);
                }
                ui.label(format!("{:>3}%", (self.zoom * 100.0).round() as i32));
                if icon_button(ui, Icon::Minus, "Zoom out", false).clicked() {
                    self.set_zoom(self.zoom / WHEEL_STEP);
                }
            });
        });
    }

    fn per_row_button(&mut self, ui: &mut egui::Ui) {
        let btn = icon_button(ui, Icon::Grid, "Pages per row", false);
        egui::Popup::menu(&btn).show(|ui| {
            ui.label(RichText::new("Pages per row").color(theme::MUTED));
            ui.horizontal(|ui| {
                if ui.selectable_label(self.auto_columns, "Auto").clicked() {
                    self.auto_columns = true;
                }
                for n in PER_ROW_CHOICES {
                    if ui.selectable_label(!self.auto_columns && self.arrange.per_row == n, n.to_string()).clicked() {
                        self.auto_columns = false;
                        self.arrange.per_row = n;
                    }
                }
            });
            if self.arrange.per_row > 1 {
                ui.checkbox(&mut self.arrange.cover_alone, "Cover page alone");
            }
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        match self.panel_tab {
            PanelTab::Outline => {
                ui.add_space(8.0);
                ui.label(RichText::new("Outline is not built yet.").color(theme::MUTED));
            }
            PanelTab::Pages => {
                ui.add_space(6.0);
                let count = self.doc.as_ref().map_or(0, Doc::page_count);
                let ctx = ui.ctx().clone();
                let mut budget = RENDERS_PER_FRAME;
                egui::ScrollArea::vertical().show_rows(ui, 150.0, count, |ui, rows| {
                    for page in rows {
                        let sizes = self.doc.as_ref().map(|d| d.page_sizes()[page]).unwrap_or((1.0, 1.0));
                        let w = PANEL_WIDTH - 40.0;
                        let size = Vec2::new(w, w * sizes.1 / sizes.0);
                        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                        match self.texture(&ctx, page, THUMB_SCALE, &mut budget) {
                            Some(t) => {
                                ui.painter().image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                ui.painter().rect_filled(rect, 2.0, theme::HOVER);
                            }
                        }
                        if page == self.current_page {
                            ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                        }
                        ui.label(RichText::new((page + 1).to_string()).color(theme::MUTED));
                        if resp.clicked() {
                            self.jump_to = self.layout.pages.get(page).map(|p| p.y);
                        }
                    }
                });
            }
        }
    }

    fn page_view(&mut self, ui: &mut egui::Ui) {
        if self.doc.is_none() {
            ui.centered_and_justified(|ui| {
                let msg = self.error.clone().unwrap_or_else(|| "Open a file, or drop one here.".into());
                ui.label(RichText::new(msg).color(theme::MUTED));
            });
            return;
        }
        let pad = 24.0;
        if self.fit_pending {
            // First view of a file: one page fills the width.
            self.fit_pending = false;
            let widest = self.doc.as_ref().map_or(0.0, |d| d.page_sizes().iter().map(|s| s.0).fold(0.0, f32::max));
            if widest > 0.0 {
                self.set_zoom((ui.available_width() - 2.0 * pad) / widest);
            }
        }
        self.relayout(ui.available_width());
        let ctx = ui.ctx().clone();
        let z = self.zoom;
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
        if let Some(y) = self.jump_to.take() {
            area = area.vertical_scroll_offset((y * z).max(0.0));
        }
        let mut budget = RENDERS_PER_FRAME;
        let out = area.show_viewport(ui, |ui, view| {
            let total = Vec2::new(self.layout.width * z + 2.0 * pad, self.layout.height * z + 2.0 * pad);
            // Centre the grid when it is narrower than the window.
            let left = ((ui.available_width() - total.x) / 2.0).max(0.0);
            let (outer, _) = ui.allocate_exact_size(Vec2::new(total.x + left, total.y), Sense::hover());
            let origin = outer.min + Vec2::new(left + pad, pad);
            let scale = z * ctx.pixels_per_point();
            let pages = self.layout.pages.clone();
            for (i, p) in pages.iter().enumerate() {
                let r = Rect::from_min_size(origin + Vec2::new(p.x * z, p.y * z), Vec2::new(p.w * z, p.h * z));
                if r.max.y < outer.min.y + view.min.y - 200.0 || r.min.y > outer.min.y + view.max.y + 200.0 {
                    continue; // far off screen
                }
                match self.texture(&ctx, i, scale, &mut budget) {
                    Some(t) => {
                        ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(r, 0.0, Color32::from_gray(0x2a));
                    }
                }
                if self.arrange.per_row >= 4 && i == self.current_page {
                    ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                }
            }
        });
        // The page whose top is nearest above the middle of the view is "current".
        let mid = (out.state.clamped_offset().y / z + out.inner_rect.height() / z * 0.4 - pad / z).max(0.0);
        self.current_page = layout::page_at(&self.layout, mid);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_input(&ctx);

        let frame = |c| egui::Frame::new().fill(c).inner_margin(egui::Margin::symmetric(8, 4));
        egui::Panel::top("tabs").frame(frame(theme::CANVAS)).show(ui, |ui| self.tab_row(ui));
        egui::Panel::top("toolbar").frame(frame(theme::CHROME)).show(ui, |ui| self.toolbar(ui));
        if self.panel_open {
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
