//! Reads and writes the settings and shortcut files in the data folder (see
//! `log::data_dir`). The formats live in `slater-core`; this only moves text to
//! and from disk. A missing or unreadable file means the defaults, and a failed
//! write is ignored: settings must never be the thing that breaks the app.

use slater_core::keys::Keymap;
use slater_core::prefs::{Places, Prefs};

use crate::log;

fn read(name: &str) -> String {
    log::data_dir().and_then(|d| std::fs::read_to_string(d.join(name)).ok()).unwrap_or_default()
}

fn write(name: &str, text: &str) {
    if let Some(dir) = log::data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(name), text);
    }
}

pub fn load_prefs() -> Prefs {
    Prefs::from_text(&read("settings.txt"))
}

pub fn save_prefs(p: &Prefs) {
    write("settings.txt", &p.to_text());
}

pub fn load_keys() -> Keymap {
    Keymap::from_text(&read("keys.txt"))
}

pub fn save_keys(k: &Keymap) {
    write("keys.txt", &k.to_text());
}

pub fn load_places() -> Places {
    Places::from_text(&read("places.txt"))
}

pub fn save_places(p: &Places) {
    write("places.txt", &p.to_text());
}
