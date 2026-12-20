//! The reader's settings besides shortcuts: a few `key = value` lines. Unknown
//! keys and bad values fall back to the defaults, so an old or hand-edited file
//! never stops the app starting.
//!
//! Owns: the file format and the defaults. Does not own: where the file lives
//! (the window crate decides) or how Settings draws them.

/// Which side panel a file opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// Contents when the file has them, thumbnails when not.
    Auto,
    Pages,
    Outline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub dark_pages: bool,
    pub panel: Panel,
    /// Pages per row for a newly opened file; none is Auto.
    pub per_row: Option<usize>,
    /// Extra detail in the log file.
    pub debug_log: bool,
    /// Theme colour id (see the app's palette); unknown ids use the default.
    pub theme: String,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { dark_pages: true, panel: Panel::Auto, per_row: None, debug_log: false, theme: "verdigris".into() }
    }
}

impl Prefs {
    pub fn to_text(&self) -> String {
        let panel = match self.panel {
            Panel::Auto => "auto",
            Panel::Pages => "pages",
            Panel::Outline => "outline",
        };
        let per_row = self.per_row.map_or("auto".to_string(), |n| n.to_string());
        format!("dark-pages = {}\npanel = {panel}\nper-row = {per_row}\ndebug-log = {}\ntheme = {}\n", self.dark_pages, self.debug_log, self.theme)
    }

    pub fn from_text(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "dark-pages" => p.dark_pages = v.parse().unwrap_or(p.dark_pages),
                "theme" if !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => p.theme = v.to_string(),
                "debug-log" => p.debug_log = v.parse().unwrap_or(p.debug_log),
                "panel" => {
                    p.panel = match v {
                        "pages" => Panel::Pages,
                        "outline" => Panel::Outline,
                        _ => Panel::Auto,
                    }
                }
                "per-row" => p.per_row = v.parse().ok().filter(|n| crate::layout::PER_ROW_CHOICES.contains(n)),
                _ => {}
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let p = Prefs { dark_pages: false, panel: Panel::Outline, per_row: Some(4), debug_log: true, theme: "lagoon".into() };
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        assert_eq!(Prefs::from_text(&Prefs::default().to_text()), Prefs::default());
    }

    #[test]
    fn bad_values_fall_back_to_the_defaults() {
        let p = Prefs::from_text("dark-pages = maybe\nper-row = 3\npanel = sideways\nwhat = 1\n");
        assert_eq!(p, Prefs::default());
    }
}
