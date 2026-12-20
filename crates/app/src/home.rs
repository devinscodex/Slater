//! The page shown when no file is open: a title, an Open button and the files
//! opened lately. Dropping a file anywhere in the window also opens it.

use eframe::egui::{self, RichText};

use crate::app::App;
use crate::theme;

impl App {
    pub(crate) fn home(&mut self, ui: &mut egui::Ui) {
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
