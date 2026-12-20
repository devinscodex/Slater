//! A small log file, so a problem on another machine can be read afterwards.
//! No dependencies: lines are appended to `slater.log`, and the file is cut back
//! to its last half when it passes 512 KB.
//!
//! Where: beside the exe when a `portable.txt` file sits next to it, otherwise
//! `%LOCALAPPDATA%\Slater\` on Windows and `~/.local/state/slater/` elsewhere.
//! A failure to write is ignored: logging must never be the thing that breaks.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 512 * 1024;

/// Extra detail goes to the log only when this is on (Settings > Troubleshooting).
static DEBUG: AtomicBool = AtomicBool::new(false);

static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Folder for settings, logs and caches.
pub fn data_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.txt").exists() {
                return Some(dir.join("slater-data"));
            }
        }
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Slater"))
    } else {
        let base = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
        Some(base.join("slater"))
    }
}

fn path() -> Option<&'static PathBuf> {
    PATH.get_or_init(|| {
        let dir = data_dir()?;
        fs::create_dir_all(&dir).ok()?;
        let file = dir.join("slater.log");
        if fs::metadata(&file).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
            if let Ok(text) = fs::read_to_string(&file) {
                let _ = fs::write(&file, &text[text.len() / 2..]);
            }
        }
        Some(file)
    })
    .as_ref()
}

/// Append one line, stamped with seconds since the Unix epoch.
pub fn line(msg: &str) {
    let Some(file) = path() else { return };
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{secs} {msg}");
    }
}

pub fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}

/// Like `line`, but only when debug logging is on.
pub fn debug(msg: &str) {
    if DEBUG.load(Ordering::Relaxed) {
        line(&format!("debug {msg}"));
    }
}

/// Log panics (with where they happened) before the default handler runs.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        line(&format!("PANIC {info}"));
        default(info);
    }));
}

pub fn location() -> String {
    path().map(|p| p.display().to_string()).unwrap_or_else(|| "(no log file)".into())
}
