//! The find bar under the toolbar: a box, the hit count, previous and next.
//! The search itself is `Tab::find_step`; this draws it and reads the keys.

use eframe::egui::{self, Id, Key, RichText};

use crate::app::App;
use crate::icons::{icon_button, Icon};
use crate::theme;

const FIND_BOX: &str = "find-box";

impl App {
    pub(crate) fn find_bar(&mut self, ui: &mut egui::Ui) {
        let t = self.active;
        let id = Id::unique(FIND_BOX);
        let busy = self.ocr.busy();
        let tab = &mut self.tabs[t];
        let offer = tab.find.as_ref().is_some_and(|f| !f.needle.is_empty() && f.hits.is_empty()) && tab.find_done() && !tab.scans.pages().is_empty();
        let Some(f) = tab.find.as_mut() else { return };
        let mut action = None;
        let mut ocr = false;
        ui.horizontal(|ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut f.needle).id(id).hint_text("Find in document").desired_width(280.0));
            if f.focus {
                edit.request_focus();
                f.focus = false;
            }
            if edit.has_focus() || edit.lost_focus() {
                let (enter, shift, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift, i.key_pressed(Key::Escape)));
                if enter {
                    action = Some(if shift { Act::Previous } else { Act::Next });
                    edit.request_focus();
                } else if esc {
                    action = Some(Act::Close);
                }
            }
            let (n, cur) = (f.hits.len(), f.current);
            let label = match (f.needle.is_empty(), n) {
                (true, _) => String::new(),
                (false, 0) => "No matches".to_string(),
                _ => format!("{} / {n}", cur.map_or(0, |c| c + 1)),
            };
            ui.label(RichText::new(label).color(theme::MUTED));
            // Nothing found, and some pages are pictures: offer to read them (as Darkline does).
            if offer && !busy && ui.add(egui::Button::new(RichText::new("Recognize this file").color(theme::accent())).fill(egui::Color32::TRANSPARENT)).clicked() {
                ocr = true;
            }
            if icon_button(ui, Icon::ArrowLeft, "Previous match (Shift+Enter)", false).clicked() {
                action = Some(Act::Previous);
            }
            if icon_button(ui, Icon::ArrowRight, "Next match (Enter)", false).clicked() {
                action = Some(Act::Next);
            }
            if icon_button(ui, Icon::Close, "Close (Esc)", false).clicked() {
                action = Some(Act::Close);
            }
        });
        match action {
            Some(Act::Next) => tab.find_move(true),
            Some(Act::Previous) => tab.find_move(false),
            Some(Act::Close) => tab.find = None,
            None => {}
        }
        if ocr {
            self.start_ocr();
        }
    }
}

enum Act {
    Next,
    Previous,
    Close,
}
