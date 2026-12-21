//! Slater's window: the state shared by every part (tabs, settings, cache), the
//! tab row, the toolbar, shortcuts and the frame loop. The side panel, page view,
//! home page and Settings each live in their own file as `impl App` blocks.
//! Everything about a document itself lives in `slater-core`.
//!
//! Invariant: nothing here blocks for long. Pages render on demand under a
//! per-frame pixel budget (see `pages.rs`).

use std::path::PathBuf;

use eframe::egui::{self, Color32, Id, Rect, RichText, Sense};
use slater_core::keys::{Command, Keymap};
use slater_core::layout::PER_ROW_CHOICES;
use slater_core::prefs::{Panel, Prefs};

use crate::cache::Cache;
use crate::ocr_job::OcrState;
use crate::icons::{icon_button, icon_button_sized, Icon};
use crate::settings::{Page, SettingsState};
use crate::settings_keys::chord_of;
use crate::tab::{Fit, Tab};
use crate::{log, recent, store, theme};

/// About 10% a wheel notch or key press, multiplicative so it feels even at every size.
const ZOOM_STEP: f32 = 1.1;
const CACHE_BYTES: usize = 384 << 20;
/// New page pixels rendered per frame (about two full-window pages).
pub const PIXELS_PER_FRAME: i64 = 6_000_000;
/// Longest side of a page image; larger would exceed common GPU limits.
pub const MAX_SIDE: f32 = 8192.0;
const TAB_NAME_CHARS: usize = 28;
const PAGE_BOX: &str = "page-box";

/// Which list the side panel shows.
#[derive(PartialEq, Clone, Copy)]
pub enum Side {
    Pages,
    Outline,
}

pub struct App {
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: usize,
    next_id: u64,
    pub(crate) error: Option<String>,
    pub(crate) panel_open: bool,
    pub(crate) side: Side,
    pub(crate) prefs: Prefs,
    pub(crate) keys: Keymap,
    pub(crate) cache: Cache,
    pub(crate) recents: Vec<PathBuf>,
    places: slater_core::prefs::Places,
    pub(crate) settings: SettingsState,
    pub(crate) ocr: OcrState,
}

/// The whole of a texture.
pub fn uv() -> Rect {
    Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        let prefs = store::load_prefs();
        theme::choose(&prefs.theme);
        theme::apply(&cc.egui_ctx);
        log::set_debug(prefs.debug_log);
        let mut app = App {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            error: None,
            panel_open: true,
            side: Side::Pages,
            prefs,
            keys: store::load_keys(),
            cache: Cache::new(CACHE_BYTES),
            recents: recent::load(),
            places: store::load_places(),
            settings: SettingsState::default(),
            ocr: OcrState::default(),
        };
        if let Some(p) = path {
            app.open(p);
        }
        app
    }

    // ---- documents -------------------------------------------------------

    pub(crate) fn open(&mut self, path: PathBuf) {
        self.settings.open = false;
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.active = i;
            return;
        }
        let started = std::time::Instant::now();
        log::line(&format!("open {}", path.display()));
        match Tab::open(self.next_id, path.clone(), self.prefs.per_row) {
            Ok(tab) => {
                log::line(&format!("opened {} pages in {:?}", tab.doc.page_count(), started.elapsed()));
                log::debug(&format!("outline {} rows, first page {:?}", tab.outline.len(), tab.outline.first().and_then(|o| o.page)));
                self.next_id += 1;
                self.side = match self.prefs.panel {
                    Panel::Pages => Side::Pages,
                    Panel::Outline => Side::Outline,
                    Panel::Auto if tab.outline.is_empty() => Side::Pages,
                    Panel::Auto => Side::Outline,
                };
                recent::add(&mut self.recents, &path);
                let mut tab = tab;
                if let Some(p) = self.places.get(&path.to_string_lossy()) {
                    tab.restore(p);
                }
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
        self.places.set(t.place());
        store::save_places(&self.places);
        self.cache.drop_tab(t.id);
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        if i < self.active {
            self.active -= 1;
        }
    }

    pub(crate) fn pick_file(&mut self) {
        log::line("file dialog opened");
        let picked = rfd::FileDialog::new().add_filter("Documents", &["pdf", "epub", "xps", "cbz", "mobi", "fb2"]).pick_file();
        log::line(&format!("file dialog returned {picked:?}"));
        if let Some(p) = picked {
            self.open(p);
        }
    }

    pub(crate) fn clear_recents(&mut self) {
        self.recents.clear();
        recent::save(&self.recents);
    }

    // ---- commands and input ----------------------------------------------

    fn run(&mut self, ctx: &egui::Context, c: Command) {
        let n = self.tabs.len();
        match c {
            Command::Open => self.pick_file(),
            Command::CloseTab if n > 0 => self.close_tab(self.active),
            Command::NextTab if n > 0 => self.active = (self.active + 1) % n,
            Command::PreviousTab if n > 0 => self.active = (self.active + n - 1) % n,
            Command::ToggleSidebar => self.panel_open = !self.panel_open,
            Command::ShowPages => (self.side, self.panel_open) = (Side::Pages, true),
            Command::ShowOutline => (self.side, self.panel_open) = (Side::Outline, true),
            Command::GoToPage if n > 0 => {
                self.settings.open = false;
                ctx.memory_mut(|m| m.request_focus(Id::unique(PAGE_BOX)));
            }
            Command::ZoomIn => self.zoom_by(ctx, ZOOM_STEP, None),
            Command::ZoomOut => self.zoom_by(ctx, 1.0 / ZOOM_STEP, None),
            Command::FitWidth if n > 0 => self.tabs[self.active].fit = Fit::Width,
            Command::NextPage if n > 0 => self.tabs[self.active].page_step(true),
            Command::PreviousPage if n > 0 => self.tabs[self.active].page_step(false),
            Command::FirstPage if n > 0 => self.tabs[self.active].go_to_page(0),
            Command::LastPage if n > 0 => self.tabs[self.active].go_to_page(usize::MAX),
            Command::Copy if n > 0 => {
                if let Some(text) = self.tabs[self.active].selected_text() {
                    ctx.copy_text(text);
                }
            }
            Command::Find if n > 0 => self.tabs[self.active].find_open(),
            Command::FindNext if n > 0 => self.tabs[self.active].find_move(true),
            Command::FindPrevious if n > 0 => self.tabs[self.active].find_move(false),
            Command::Ocr => self.start_ocr(),
            Command::Settings => self.settings.open = !self.settings.open,
            _ => {}
        }
    }

    fn zoom_by(&mut self, ctx: &egui::Context, f: f32, anchor: Option<egui::Pos2>) {
        let now = ctx.input(|i| i.time);
        if let Some(t) = self.tabs.get_mut(self.active) {
            t.zoom_by(f, anchor, now);
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Ctrl+wheel zooms and must not also scroll the pages: take the scroll away
        // before any scroll area sees it (Darkline: "the wheel: Cmd zooms, else it scrolls").
        let (dropped, presses, zoom_delta, wheel) = ctx.input_mut(|i| {
            let wheel = if i.modifiers.command { std::mem::take(&mut i.smooth_scroll_delta).y } else { 0.0 };
            let presses: Vec<_> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect();
            (i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>(), presses, i.zoom_delta(), wheel)
        });
        for p in dropped {
            self.open(p);
        }
        // While a shortcut is being typed in Settings, keys belong to that field.
        if self.settings.recording.is_none() {
            // A text field in use (the page box, the filter) keeps plain keys and Ctrl+C.
            let typing = ctx.egui_wants_keyboard_input();
            for (key, mods) in presses {
                let chord = chord_of(key, mods);
                let cmd = chord.as_ref().and_then(|ch| self.keys.command_for(ch));
                if let (Some(c), Some(ch)) = (cmd, &chord) {
                    if typing && ((!ch.ctrl && !ch.alt) || c == Command::Copy) {
                        continue;
                    }
                    if self.settings.open && !matches!(c, Command::Settings | Command::Open | Command::CloseTab | Command::NextTab | Command::PreviousTab) {
                        continue;
                    }
                    self.run(ctx, c);
                } else if key == egui::Key::Escape && self.settings.open {
                    self.settings.open = false;
                }
            }
        }
        let pointer = ctx.pointer_hover_pos();
        if zoom_delta != 1.0 {
            self.zoom_by(ctx, zoom_delta, pointer);
        } else if wheel != 0.0 {
            self.zoom_by(ctx, ZOOM_STEP.powf(wheel.signum()), pointer);
        }
    }

    // ---- chrome ----------------------------------------------------------

    fn menu_item(&mut self, ui: &mut egui::Ui, label: &str, cmd: Option<Command>) -> bool {
        self.menu_item_if(ui, label, cmd, true)
    }

    /// A menu row that is greyed out and does nothing when `enabled` is false.
    fn menu_item_if(&mut self, ui: &mut egui::Ui, label: &str, cmd: Option<Command>, enabled: bool) -> bool {
        let mut b = egui::Button::new(label);
        if let Some(ch) = cmd.and_then(|c| self.keys.chord(c)) {
            b = b.shortcut_text(ch.to_string());
        }
        let clicked = ui.add_enabled(enabled, b).clicked();
        if clicked {
            ui.close();
        }
        clicked
    }

    fn tab_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let menu = icon_button(ui, Icon::Menu, "Menu", false);
            egui::Popup::menu(&menu).show(|ui| {
                ui.set_min_width(240.0);
                if self.menu_item(ui, "Open...", Some(Command::Open)) {
                    self.pick_file();
                }
                let can_ocr = self.can_ocr();
                if self.menu_item_if(ui, "Recognize text (OCR)...", Some(Command::Ocr), can_ocr) {
                    self.start_ocr();
                }
                if !self.tabs.is_empty() && self.menu_item(ui, "Close tab", Some(Command::CloseTab)) {
                    self.close_tab(self.active);
                }
                ui.separator();
                if self.menu_item(ui, "Settings...", Some(Command::Settings)) {
                    self.settings.open = true;
                }
                if ui.checkbox(&mut self.prefs.dark_pages, "Use dark pages").changed() {
                    self.cache.clear();
                    store::save_prefs(&self.prefs);
                }
                ui.separator();
                if self.menu_item(ui, "About Slater", None) {
                    self.settings.open = true;
                    self.settings.page = Page::About;
                }
                if self.menu_item(ui, "Exit", None) {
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
                        if icon_button_sized(ui, Icon::Close, "Close tab", false, 20.0).clicked() {
                            close = Some(i);
                        }
                    });
                });
            }
            if icon_button(ui, Icon::Plus, "Open a file", false).clicked() {
                self.pick_file();
            }
            if let Some(i) = activate {
                self.active = i;
                self.settings.open = false;
            }
            if let Some(i) = close {
                self.close_tab(i);
            }
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Left: the panel toggle and where we are. The Pages | Outline switch lives in the panel.
            if icon_button(ui, Icon::Sidebar, "Show or hide the side panel", self.panel_open).clicked() {
                self.panel_open = !self.panel_open;
            }
            let tab = &mut self.tabs[self.active];
            let count = tab.doc.page_count();
            let edit = ui.add(egui::TextEdit::singleline(&mut tab.page_box).id(Id::unique(PAGE_BOX)).desired_width(36.0));
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Ok(n) = tab.page_box.trim().parse::<usize>() {
                    tab.go_to_page(n.clamp(1, count.max(1)) - 1);
                }
            } else if !edit.has_focus() {
                tab.page_box = (tab.current_page + 1).to_string();
            }
            ui.label(RichText::new(format!("/ {count}")).color(theme::MUTED));

            // Right, from the edge in: pages per row, zoom. The middle stays empty on purpose.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.per_row_button(ui);
                let tab = &mut self.tabs[self.active];
                let now = ui.input(|i| i.time);
                if icon_button(ui, Icon::Plus, "Zoom in", false).clicked() {
                    tab.zoom_by(ZOOM_STEP, None, now);
                }
                ui.label(format!("{:>3}%", (tab.zoom * 100.0).round() as i32));
                if icon_button(ui, Icon::Minus, "Zoom out", false).clicked() {
                    tab.zoom_by(1.0 / ZOOM_STEP, None, now);
                }
            });
        });
    }

    fn per_row_button(&mut self, ui: &mut egui::Ui) {
        let tab = &mut self.tabs[self.active];
        let icon = match tab.arrange.per_row {
            1 => Icon::PageOne,
            2 => Icon::PageTwo,
            _ => Icon::PageGrid,
        };
        let btn = icon_button(ui, icon, "Page layout", false);
        egui::Popup::menu(&btn).show(|ui| {
            ui.label(RichText::new("Pages per row").color(theme::MUTED));
            ui.horizontal(|ui| {
                if ui.selectable_label(tab.auto_columns, "Auto").clicked() {
                    tab.auto_columns = true;
                    tab.arrange.per_row = 1;
                    tab.fit = Fit::Width;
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
}

impl App {
    /// Remember where each open file was, so opening it again resumes there.
    fn remember_places(&mut self) {
        for t in &self.tabs {
            self.places.set(t.place());
        }
        store::save_places(&self.places);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.cache.begin_frame();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.remember_places();
        }
        self.handle_input(&ctx);
        if let Some(t) = self.tabs.get_mut(self.active) {
            if t.find_step() {
                ctx.request_repaint();
            }
        }

        self.ocr_frame(ui);
        let frame = |c| egui::Frame::new().fill(c).inner_margin(egui::Margin::symmetric(8, 4));
        egui::Panel::top("tabs").frame(frame(theme::CANVAS)).show(ui, |ui| self.tab_row(ui));
        let doc_view = !self.tabs.is_empty() && !self.settings.open;
        if doc_view {
            egui::Panel::top("toolbar").frame(frame(theme::CHROME)).show(ui, |ui| self.toolbar(ui));
        }
        if doc_view && self.tabs[self.active].find.is_some() {
            egui::Panel::top("find").frame(frame(theme::CHROME)).show(ui, |ui| self.find_bar(ui));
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
        if doc_view && self.panel_open {
            egui::Panel::left("panel")
                .exact_size(theme::SIDEBAR_W)
                .resizable(false)
                .frame(frame(theme::CANVAS))
                .show(ui, |ui| self.side_panel(ui));
        }
        // Behind the pages Darkline uses layer-02 for dark pages (so their shadow shows) and bg-base otherwise.
        let desk = if doc_view && self.prefs.dark_pages { theme::HOVER } else if doc_view { theme::CHROME } else { theme::CANVAS };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(desk)).show(ui, |ui| {
            if self.settings.open {
                self.settings_view(ui);
            } else {
                self.page_view(ui);
            }
        });
    }
}
