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

/// Where a file was left: the page, zoom and layout, so opening it again resumes there.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: String,
    pub page: usize,
    pub zoom: f32,
    pub per_row: usize,
    /// Pages per row followed the zoom (Auto) rather than a chosen count.
    pub auto: bool,
}

/// The files last read, newest first, as one tab-separated line each.
#[derive(Default, Debug, PartialEq)]
pub struct Places {
    pub list: Vec<Place>,
}

/// How many files are remembered.
const MAX_PLACES: usize = 200;

impl Places {
    pub fn get(&self, path: &str) -> Option<&Place> {
        self.list.iter().find(|p| p.path == path)
    }

    /// Record a place, moving it to the front.
    pub fn set(&mut self, place: Place) {
        self.list.retain(|p| p.path != place.path);
        self.list.insert(0, place);
        self.list.truncate(MAX_PLACES);
    }

    pub fn to_text(&self) -> String {
        self.list.iter().map(|p| format!("{}\t{}\t{}\t{}\t{}\n", p.path, p.page, p.zoom, p.per_row, p.auto)).collect()
    }

    /// Lines that do not parse are skipped.
    pub fn from_text(text: &str) -> Places {
        let list = text
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let [path, page, zoom, per_row, auto] = f[..] else { return None };
                let (zoom, per_row): (f32, usize) = (zoom.parse().ok()?, per_row.parse().ok()?);
                if !zoom.is_finite() || zoom <= 0.0 || !crate::layout::PER_ROW_CHOICES.contains(&per_row) {
                    return None;
                }
                Some(Place { path: path.into(), page: page.parse().ok()?, zoom, per_row, auto: auto.parse().ok()? })
            })
            .collect();
        Places { list }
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

    #[test]
    fn places_round_trip_newest_first_and_skip_bad_lines() {
        let mut p = Places::default();
        p.set(Place { path: "a.pdf".into(), page: 3, zoom: 1.5, per_row: 1, auto: true });
        p.set(Place { path: "b.pdf".into(), page: 9, zoom: 0.25, per_row: 8, auto: false });
        p.set(Place { path: "a.pdf".into(), page: 4, zoom: 1.5, per_row: 1, auto: true });
        assert_eq!(p.list[0].path, "a.pdf");
        assert_eq!(p.list.len(), 2);
        let text = p.to_text() + "garbage\nc.pdf\tx\t1\t1\ttrue\nd.pdf\t1\t1\t3\ttrue\n";
        assert_eq!(Places::from_text(&text), p);
        assert_eq!(p.get("b.pdf").unwrap().page, 9);
    }
}
