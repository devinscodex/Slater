//! Recently opened files, newest first, kept in `recent.txt` in the data folder
//! (see `log::data_dir`), one path a line. Failing to read or write the list is
//! never an error: the home page just shows fewer files.

use std::path::{Path, PathBuf};

use crate::log;

const MAX: usize = 12;

fn file() -> Option<PathBuf> {
    Some(log::data_dir()?.join("recent.txt"))
}

/// Files that still exist, newest first.
pub fn load() -> Vec<PathBuf> {
    let Some(f) = file() else { return Vec::new() };
    std::fs::read_to_string(f)
        .unwrap_or_default()
        .lines()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .take(MAX)
        .collect()
}

/// Write the list.
pub fn save(list: &[PathBuf]) {
    if let Some(f) = file() {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text: Vec<String> = list.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let _ = std::fs::write(f, text.join("\n"));
    }
}

/// Put `path` at the front of the list and save it.
pub fn add(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(MAX);
    save(list);
}
