//! Settings > Keyboard shortcuts: every command with its chord, click a chord to
//! type a new one. The rules (conflicts, reserved keys, the file format) are in
//! `slater_core::keys` and tested there; this draws the page and reads the keys.

use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText};
use slater_core::keys::{Chord, Command, Refused};

use crate::app::App;
use crate::settings::{card, row_sep};
use crate::{store, theme};

/// The name `slater_core::keys` uses for an egui key, if it may be part of a chord.
fn key_name(key: Key) -> Option<String> {
    let n = match key {
        Key::Comma => "Comma",
        Key::Period => "Period",
        Key::Equals => "Equals",
        Key::Plus => "Plus",
        Key::Minus => "Minus",
        Key::Slash => "Slash",
        Key::Semicolon => "Semicolon",
        Key::Quote => "Quote",
        Key::OpenBracket => "OpenBracket",
        Key::CloseBracket => "CloseBracket",
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::Enter => "Enter",
        Key::Space => "Space",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::ArrowUp => "ArrowUp",
        Key::ArrowDown => "ArrowDown",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowRight => "ArrowRight",
        other => {
            let name = other.name();
            let letter_or_digit = name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric());
            let function = name.starts_with('F') && name[1..].parse::<u8>().is_ok();
            return (letter_or_digit || function).then(|| name.to_string());
        }
    };
    Some(n.to_string())
}

/// The chord a key press makes, or none for keys chords cannot use.
pub(crate) fn chord_of(key: Key, mods: Modifiers) -> Option<Chord> {
    Some(Chord::new(mods.command, mods.shift, mods.alt, &key_name(key)?))
}

/// A refusal in words.
fn why(r: &Refused, keymap: &slater_core::keys::Keymap) -> String {
    match r {
        Refused::Taken(other) => {
            let _ = keymap;
            format!("Already used by \"{}\". Swap them?", other.title())
        }
        Refused::NeedsModifier => "Add Ctrl or Alt: a plain key would fire while you type.".into(),
        Refused::Reserved => "That key moves around the window (Esc, Enter, Tab...), so it can't be a shortcut.".into(),
    }
}

impl App {
    pub(crate) fn shortcuts_page(&mut self, ui: &mut egui::Ui) {
        self.record_chord(ui.ctx());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.settings.search).hint_text("Search shortcuts").desired_width(260.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Reset all").clicked() {
                    self.keys.reset_all();
                    self.settings.notice = None;
                    store::save_keys(&self.keys);
                }
            });
        });
        ui.add_space(10.0);
        let needle = self.settings.search.trim().to_lowercase();
        let commands: Vec<Command> = Command::ALL
            .iter()
            .copied()
            .filter(|c| needle.is_empty() || c.title().to_lowercase().contains(&needle) || self.keys.chord(*c).is_some_and(|ch| ch.to_string().to_lowercase().contains(&needle)))
            .collect();
        if commands.is_empty() {
            ui.label(RichText::new("No command matches.").color(theme::MUTED));
            return;
        }
        card(ui, |ui| {
            for (i, c) in commands.iter().copied().enumerate() {
                if i > 0 {
                    row_sep(ui);
                }
                self.shortcut_row(ui, c);
            }
        });
    }

    fn shortcut_row(&mut self, ui: &mut egui::Ui, c: Command) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(c.title()).color(theme::TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.keys.is_default(c) && crate::icons::icon_button_sized(ui, crate::icons::Icon::Reset, "Reset to default", false, 24.0).clicked() {
                    self.keys.reset(c);
                    self.settings.notice = None;
                    store::save_keys(&self.keys);
                }
                let recording = self.settings.recording == Some(c);
                let label = if recording {
                    "Type a shortcut".to_string()
                } else {
                    self.keys.chord(c).map_or("None".to_string(), |ch| ch.to_string())
                };
                let b = ui.add(egui::Button::new(RichText::new(label).color(if recording { theme::accent() } else { theme::SECONDARY })).min_size(egui::vec2(150.0, 24.0)));
                if b.on_hover_text("Click, then type the new shortcut").clicked() {
                    self.settings.recording = Some(c);
                    self.settings.notice = None;
                }
            });
        });
        if let Some((nc, text, swap)) = self.settings.notice.clone().filter(|n| n.0 == c) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).size(12.0).color(theme::MUTED));
                if let Some((_, chord)) = swap {
                    if ui.small_button("Swap").clicked() {
                        self.keys.swap_in(nc, chord);
                        self.settings.notice = None;
                        store::save_keys(&self.keys);
                    }
                }
            });
        } else if self.settings.recording == Some(c) {
            ui.label(RichText::new("Esc cancels, Backspace clears").size(12.0).color(theme::MUTED));
        }
    }

    /// While a command is being rebound: the next key press is its new chord.
    fn record_chord(&mut self, ctx: &egui::Context) {
        let Some(c) = self.settings.recording else { return };
        let presses: Vec<(Key, Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, mods) in presses {
            match key {
                Key::Escape => self.settings.recording = None,
                Key::Backspace | Key::Delete if !mods.command && !mods.alt => {
                    self.keys.clear(c);
                    self.settings.recording = None;
                    store::save_keys(&self.keys);
                }
                _ => {
                    let Some(chord) = chord_of(key, mods) else { continue };
                    match self.keys.set(c, chord.clone()) {
                        Ok(()) => {
                            self.settings.recording = None;
                            store::save_keys(&self.keys);
                        }
                        Err(r) => {
                            let swap = matches!(r, Refused::Taken(_)).then(|| (c, chord));
                            self.settings.notice = Some((c, why(&r, &self.keys), swap));
                            self.settings.recording = None;
                        }
                    }
                }
            }
        }
    }
}
