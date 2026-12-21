//! Settings, laid out as Darkline's: a rail of pages on the left (General,
//! Appearance, Keyboard shortcuts, Troubleshooting, About) and the chosen page
//! beside it. It replaces the page view while open; Esc or Ctrl+, closes it.
//!
//! Every change is saved at once (`store`), so there is no Apply button.

use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Sense, Vec2};
use slater_core::keys::{Chord, Command};
use slater_core::layout::PER_ROW_CHOICES;
use slater_core::prefs::Panel;

use crate::app::App;
use crate::icons::{self, Icon};
use crate::{log, store, theme};

/// As Darkline's: a rail and a page column, the pair centred in the window.
const RAIL_W: f32 = 240.0;
const GUTTER: f32 = 24.0;
const PAGE_W: f32 = 728.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Appearance,
    Recognition,
    Shortcuts,
    Troubleshooting,
    About,
}

impl Page {
    /// Rail order: name and icon. A gap in the rail follows `GROUP_ENDS`.
    const ALL: [(Page, &'static str, Icon); 6] = [
        (Page::General, "General", Icon::Sliders),
        (Page::Appearance, "Appearance", Icon::Appearance),
        (Page::Recognition, "Text recognition", Icon::Sliders),
        (Page::Shortcuts, "Keyboard shortcuts", Icon::Keyboard),
        (Page::Troubleshooting, "Troubleshooting", Icon::Help),
        (Page::About, "About", Icon::Info),
    ];
    /// Pages after which the rail leaves a gap, as Darkline groups them.
    const GROUP_ENDS: [Page; 3] = [Page::Shortcuts, Page::Troubleshooting, Page::About];
}

/// A refused chord, what to tell the reader, and the swap on offer.
pub type Notice = (Command, String, Option<(Command, Chord)>);

pub struct SettingsState {
    pub open: bool,
    pub page: Page,
    pub search: String,
    /// The command whose new chord is being typed.
    pub recording: Option<Command>,
    pub notice: Option<Notice>,
}

impl Default for SettingsState {
    fn default() -> Self {
        SettingsState { open: false, page: Page::General, search: String::new(), recording: None, notice: None }
    }
}

/// A rounded group of rows.
pub fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(theme::CHROME).corner_radius(8).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(12.0);
}

/// A hairline between rows of a card.
pub fn row_sep(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, theme::BORDER);
    ui.add_space(6.0);
}

/// One setting: its name and a line about it on the left, its control on the right.
fn setting(ui: &mut egui::Ui, title: &str, about: Option<&str>, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).color(theme::TEXT));
            if let Some(a) = about {
                ui.label(RichText::new(a).size(12.0).color(theme::MUTED));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// An on/off switch. True when it was flipped this frame.
fn switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::click());
    let flipped = resp.clicked();
    if flipped {
        *on = !*on;
    }
    let fill = if *on { theme::primary() } else { theme::HOVER };
    ui.painter().rect_filled(rect, 10.0, fill);
    let x = if *on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), 7.0, theme::TEXT);
    flipped
}

/// A row of choices, one picked. Returns the new pick when it changed.
fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, now: T, options: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    // Drawn right to left by the caller, so list in reverse to read left to right.
    for &(value, label) in options.iter().rev() {
        if ui.selectable_label(now == value, label).clicked() && now != value {
            picked = Some(value);
        }
    }
    picked
}

impl App {
    pub(crate) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_width();
        let total = (RAIL_W + GUTTER + PAGE_W).min(avail);
        ui.horizontal_top(|ui| {
            ui.add_space(((avail - total) / 2.0).max(0.0));
            ui.allocate_ui_with_layout(Vec2::new(RAIL_W, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                ui.set_width(RAIL_W);
                ui.add_space(16.0);
                // "Back" first, as Darkline's rail has it.
                let (r, resp) = ui.allocate_exact_size(Vec2::new(RAIL_W - 24.0, 32.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, theme::CHROME);
                }
                icons::paint(ui, Icon::ArrowLeft, Rect::from_center_size(r.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(16.0)), theme::MUTED, false);
                ui.painter().text(r.left_center() + Vec2::new(34.0, 0.0), egui::Align2::LEFT_CENTER, "Back", egui::FontId::proportional(13.0), theme::SECONDARY);
                if resp.clicked() {
                    self.settings.open = false;
                }
                ui.add_space(8.0);
                for (page, name, icon) in Page::ALL {
                    let on = self.settings.page == page;
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(RAIL_W - 24.0, 32.0), Sense::click());
                    if on {
                        ui.painter().rect_filled(r, 6.0, theme::PRESSED);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 6.0, theme::CHROME);
                    }
                    let color = if on { theme::TEXT } else { theme::SECONDARY };
                    icons::paint(ui, icon, Rect::from_center_size(r.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(16.0)), if on { theme::TEXT } else { theme::MUTED }, false);
                    ui.painter().text(r.left_center() + Vec2::new(34.0, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), color);
                    if resp.clicked() {
                        self.settings.page = page;
                        self.settings.recording = None;
                    }
                    if Page::GROUP_ENDS.contains(&page) {
                        ui.add_space(10.0);
                    }
                }
            });
            ui.add_space(GUTTER);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // The surrounding row is horizontal; the page itself stacks downward.
                ui.vertical(|ui| {
                    ui.set_width((total - RAIL_W - GUTTER).clamp(200.0, PAGE_W).min(ui.available_width()));
                    ui.add_space(16.0);
                    let title = Page::ALL.iter().find(|p| p.0 == self.settings.page).map_or("", |p| p.1);
                    ui.label(RichText::new(title).size(20.0).strong().color(theme::TEXT));
                    ui.add_space(10.0);
                    match self.settings.page {
                        Page::General => self.general_page(ui),
                        Page::Appearance => self.appearance_page(ui),
                        Page::Recognition => self.recognition_page(ui),
                        Page::Shortcuts => self.shortcuts_page(ui),
                        Page::Troubleshooting => self.troubleshooting_page(ui),
                        Page::About => self.about_page(ui),
                    }
                });
            });
        });
    }

    fn general_page(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        card(ui, |ui| {
            setting(ui, "Side panel", Some("What a file opens on. Auto shows the contents when it has them."), |ui| {
                if let Some(p) = choice(ui, self.prefs.panel, &[(Panel::Auto, "Auto"), (Panel::Pages, "Pages"), (Panel::Outline, "Outline")]) {
                    self.prefs.panel = p;
                    changed = true;
                }
            });
            row_sep(ui);
            setting(ui, "Pages per row", Some("For a file you open next."), |ui| {
                let mut opts: Vec<(Option<usize>, String)> = vec![(None, "Auto".into())];
                opts.extend(PER_ROW_CHOICES.iter().map(|&n| (Some(n), n.to_string())));
                let opts: Vec<(Option<usize>, &str)> = opts.iter().map(|(v, s)| (*v, s.as_str())).collect();
                if let Some(p) = choice(ui, self.prefs.per_row, &opts) {
                    self.prefs.per_row = p;
                    changed = true;
                }
            });
        });
        card(ui, |ui| {
            setting(ui, "Recent files", Some("The list on the start page."), |ui| {
                if ui.add_enabled(!self.recents.is_empty(), egui::Button::new("Clear")).clicked() {
                    self.clear_recents();
                }
            });
        });
        if changed {
            store::save_prefs(&self.prefs);
        }
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui) {
        let mut flipped = false;
        let mut picked = None;
        card(ui, |ui| {
            ui.label(RichText::new("Theme colour").color(theme::TEXT));
            ui.label(RichText::new("Switches and checkboxes, and the focus, the selection and the current page, in this colour.").size(12.0).color(theme::MUTED));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (id, name, _, accent) in theme::PALETTE.iter() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    let c = egui::Color32::from_rgb(accent[0], accent[1], accent[2]);
                    ui.painter().circle_filled(r.center(), 8.0, c);
                    if self.prefs.theme == *id {
                        ui.painter().circle_stroke(r.center(), 10.5, egui::Stroke::new(1.5, theme::TEXT));
                    }
                    if resp.on_hover_text(*name).clicked() {
                        picked = Some(id.to_string());
                    }
                }
            });
            row_sep(ui);
            setting(ui, "Dark pages by default", Some("Use light text on dark paper without changing the file."), |ui| {
                flipped = switch(ui, &mut self.prefs.dark_pages);
            });
        });
        if let Some(id) = picked {
            self.prefs.theme = id;
            theme::choose(&self.prefs.theme);
            theme::apply(ui.ctx());
            store::save_prefs(&self.prefs);
        }
        if flipped {
            self.cache.clear();
            store::save_prefs(&self.prefs);
        }
    }

    fn recognition_page(&mut self, ui: &mut egui::Ui) {
        let dir = slater_core::ocr_models::default_dir();
        let ready = dir.as_ref().is_some_and(|d| slater_core::ocr_models::looks_present(d));
        let (busy, downloading) = (self.ocr.busy(), self.ocr.downloading());
        let failed = self.ocr.models_error.clone();
        let mut fetch = false;
        card(ui, |ui| {
            setting(ui, "Models", Some("PaddleOCR PP-OCRv6 small, 38 MB, Apache-2.0. Downloaded once, and checked before use."), |ui| {
                if downloading {
                    ui.label(RichText::new(self.ocr.progress_text()).color(theme::MUTED));
                } else if ready {
                    ui.label(RichText::new("Ready").color(theme::accent()));
                } else {
                    fetch = ui.add_enabled(!busy, egui::Button::new(if failed.is_some() { "Try again" } else { "Download" })).clicked();
                }
            });
            if let Some(e) = &failed {
                ui.label(RichText::new(e).size(12.0).color(theme::MUTED));
            }
            row_sep(ui);
            setting(ui, "Model folder", None, |ui| {
                if let Some(d) = &dir {
                    if ui.button("Open folder").clicked() {
                        let _ = std::fs::create_dir_all(d);
                        let opener = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
                        let _ = std::process::Command::new(opener).arg(d).spawn();
                    }
                }
            });
            if let Some(d) = &dir {
                ui.add(egui::Label::new(RichText::new(d.display().to_string()).size(12.0).color(theme::MUTED)).selectable(true));
            }
        });
        card(ui, |ui| {
            setting(ui, "Result", Some("Recognizing always writes a new copy. The original is never changed."), |ui| {
                ui.label(RichText::new("name (OCR).pdf").color(theme::MUTED));
            });
        });
        if fetch {
            self.download_models();
        }
    }

    fn troubleshooting_page(&mut self, ui: &mut egui::Ui) {
        let mut flipped = false;
        card(ui, |ui| {
            setting(ui, "Debug logs", Some("More detail in the log, to help find a problem."), |ui| {
                flipped = switch(ui, &mut self.prefs.debug_log);
            });
            row_sep(ui);
            setting(ui, "Log file", None, |ui| {
                if ui.button("Show in folder").clicked() {
                    show_in_folder(&log::location());
                }
            });
            ui.add(egui::Label::new(RichText::new(log::location()).size(12.0).color(theme::MUTED)).selectable(true));
        });
        if flipped {
            log::set_debug(self.prefs.debug_log);
            store::save_prefs(&self.prefs);
        }
    }

    fn about_page(&mut self, ui: &mut egui::Ui) {
        let version = env!("CARGO_PKG_VERSION");
        card(ui, |ui| {
            ui.label(RichText::new("Slater").size(22.0).color(theme::TEXT));
            ui.label(RichText::new("Slate liberates a trapped ecosystem (rust btw).").color(theme::SECONDARY));
            ui.add_space(8.0);
            setting(ui, &format!("Version {version}"), None, |ui| {
                if ui.button("Copy version").clicked() {
                    ui.ctx().copy_text(version.to_string());
                }
            });
        });
        card(ui, |ui| {
            setting(ui, "Licence", Some("Free software under the GNU AGPL v3, as MuPDF is."), |_| {});
            row_sep(ui);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Source").color(theme::TEXT));
                ui.hyperlink_to("github.com/devinscodex/Slater", "https://github.com/devinscodex/Slater");
            });
            row_sep(ui);
            ui.label(RichText::new("Built on").color(theme::TEXT));
            ui.label(RichText::new("MuPDF (rendering, EPUB), egui (this window), hayro and lopdf (redaction checks).").size(12.0).color(theme::MUTED));
        });
    }
}

/// Open the folder holding `file` in the system file manager. Best effort.
fn show_in_folder(file: &str) {
    let dir = std::path::Path::new(file).parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let opener = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    let _ = std::process::Command::new(opener).arg(dir).spawn();
}

