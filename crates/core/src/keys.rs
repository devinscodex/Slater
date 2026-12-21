//! Keyboard shortcuts as data: chords, the commands they run, the defaults, the
//! reader's own changes, and the rules for changing them. No UI types, so it is
//! tested here; the window turns key presses into `Chord`s and asks `command_for`.
//!
//! Owns: chord text ("Ctrl+Shift+O"), conflicts between commands, and the file
//! format (one `command = chord` line, only for what differs from the default).
//! Does not own: reading key events or drawing the settings page.
//!
//! Invariant: no two commands hold the same chord. `set` refuses a taken chord
//! and says whose it is, so the caller can offer to swap.

use std::collections::BTreeMap;
use std::fmt;

/// What a shortcut can do. The order here is the order in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Command {
    Open,
    CloseTab,
    NextTab,
    PreviousTab,
    ToggleSidebar,
    ShowPages,
    ShowOutline,
    GoToPage,
    ZoomIn,
    ZoomOut,
    FitWidth,
    NextPage,
    PreviousPage,
    FirstPage,
    LastPage,
    Copy,
    Find,
    FindNext,
    FindPrevious,
    Ocr,
    Settings,
}

impl Command {
    pub const ALL: [Command; 21] = [
        Command::Open,
        Command::CloseTab,
        Command::NextTab,
        Command::PreviousTab,
        Command::ToggleSidebar,
        Command::ShowPages,
        Command::ShowOutline,
        Command::GoToPage,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::FitWidth,
        Command::NextPage,
        Command::PreviousPage,
        Command::FirstPage,
        Command::LastPage,
        Command::Copy,
        Command::Find,
        Command::FindNext,
        Command::FindPrevious,
        Command::Ocr,
        Command::Settings,
    ];

    /// Stable name used in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Command::Open => "open",
            Command::CloseTab => "close-tab",
            Command::NextTab => "next-tab",
            Command::PreviousTab => "previous-tab",
            Command::ToggleSidebar => "toggle-sidebar",
            Command::ShowPages => "show-pages",
            Command::ShowOutline => "show-outline",
            Command::GoToPage => "go-to-page",
            Command::ZoomIn => "zoom-in",
            Command::ZoomOut => "zoom-out",
            Command::FitWidth => "fit-width",
            Command::NextPage => "next-page",
            Command::PreviousPage => "previous-page",
            Command::FirstPage => "first-page",
            Command::LastPage => "last-page",
            Command::Copy => "copy",
            Command::Find => "find",
            Command::FindNext => "find-next",
            Command::FindPrevious => "find-previous",
            Command::Ocr => "ocr",
            Command::Settings => "settings",
        }
    }

    /// Name shown in Settings.
    pub fn title(self) -> &'static str {
        match self {
            Command::Open => "Open a file",
            Command::CloseTab => "Close tab",
            Command::NextTab => "Next tab",
            Command::PreviousTab => "Previous tab",
            Command::ToggleSidebar => "Show or hide the side panel",
            Command::ShowPages => "Show pages",
            Command::ShowOutline => "Show outline",
            Command::GoToPage => "Go to page",
            Command::ZoomIn => "Zoom in",
            Command::ZoomOut => "Zoom out",
            Command::FitWidth => "Fit width",
            Command::NextPage => "Next page",
            Command::PreviousPage => "Previous page",
            Command::FirstPage => "First page",
            Command::LastPage => "Last page",
            Command::Copy => "Copy selected text",
            Command::Find => "Find in document",
            Command::FindNext => "Find next",
            Command::FindPrevious => "Find previous",
            Command::Ocr => "Recognize text (OCR)",
            Command::Settings => "Open settings",
        }
    }

    fn default_chord(self) -> Chord {
        let c = |s: &str| Chord::parse(s).expect("built-in chord is valid");
        c(match self {
            Command::Open => "Ctrl+O",
            Command::CloseTab => "Ctrl+W",
            Command::NextTab => "Ctrl+Tab",
            Command::PreviousTab => "Ctrl+Shift+Tab",
            Command::ToggleSidebar => "Ctrl+B",
            Command::ShowPages => "Ctrl+1",
            Command::ShowOutline => "Ctrl+2",
            Command::GoToPage => "Ctrl+G",
            Command::ZoomIn => "Ctrl+=",
            Command::ZoomOut => "Ctrl+-",
            Command::FitWidth => "Ctrl+0",
            Command::NextPage => "PageDown",
            Command::PreviousPage => "PageUp",
            Command::FirstPage => "Home",
            Command::LastPage => "End",
            Command::Copy => "Ctrl+C",
            Command::Find => "Ctrl+F",
            Command::FindNext => "F3",
            Command::FindPrevious => "Shift+F3",
            Command::Ocr => "Ctrl+Shift+R",
            Command::Settings => "Ctrl+,",
        })
    }
}

/// A key with modifiers. `key` is the key's name as the window reports it
/// ("O", "Tab", "F5", "Comma", ...); "Ctrl+," and "Ctrl+Comma" are the same.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

impl Chord {
    pub fn new(ctrl: bool, shift: bool, alt: bool, key: &str) -> Chord {
        Chord { ctrl, shift, alt, key: key.to_string() }
    }

    /// Parse "Ctrl+Shift+O". Modifier names are case-insensitive; the last
    /// part is the key. Empty or modifier-only text is refused.
    pub fn parse(text: &str) -> Option<Chord> {
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        // "Ctrl++" ends in a literal "+", which split turns into two empty parts.
        let (mods, key) = match parts.as_slice() {
            [m @ .., "", ""] => (m, "Plus"),
            [m @ .., k] => (m, *k),
            [] => return None,
        };
        if key.is_empty() {
            return None;
        }
        let key = normalise_key(key);
        if !valid_key(&key) {
            return None;
        }
        let mut c = Chord::new(false, false, false, &key);
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" => c.ctrl = true,
                "shift" => c.shift = true,
                "alt" | "option" => c.alt = true,
                _ => return None,
            }
        }
        Some(c)
    }

    /// Letters, digits and function keys need no modifier to be unambiguous in
    /// a text field; anything else typed alone is too easy to hit by accident.
    pub fn needs_modifier(&self) -> bool {
        let k = self.key.as_str();
        let function = k.len() > 1 && k.starts_with('F') && k[1..].chars().all(|c| c.is_ascii_digit());
        !(function || matches!(k, "PageUp" | "PageDown" | "Home" | "End"))
    }
}

/// Symbols are stored by the name the window gives them, so both spellings work.
fn normalise_key(k: &str) -> String {
    match k {
        "," => "Comma".into(),
        "." => "Period".into(),
        "=" => "Equals".into(),
        "-" => "Minus".into(),
        "+" => "Plus".into(),
        "/" => "Slash".into(),
        ";" => "Semicolon".into(),
        "'" => "Quote".into(),
        "[" => "OpenBracket".into(),
        "]" => "CloseBracket".into(),
        k if k.len() == 1 => k.to_ascii_uppercase(),
        k => k.to_string(),
    }
}

/// Keys a chord may use: a letter or digit, F1-F24, or a named key.
fn valid_key(k: &str) -> bool {
    const NAMED: [&str; 24] = [
        "Comma", "Period", "Equals", "Minus", "Plus", "Slash", "Semicolon", "Quote", "OpenBracket", "CloseBracket", "Tab", "Escape",
        "Enter", "Space", "Backspace", "Delete", "Home", "End", "PageUp", "PageDown", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight",
    ];
    let one = k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric());
    let f = k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    one || f || NAMED.contains(&k)
}

/// The key as people write it on a key cap.
fn cap(k: &str) -> &str {
    match k {
        "Comma" => ",",
        "Period" => ".",
        "Equals" => "=",
        "Minus" => "-",
        "Plus" => "+",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "OpenBracket" => "[",
        "CloseBracket" => "]",
        k => k,
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{}", cap(&self.key))
    }
}

/// Why `set` said no.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// The chord already runs another command.
    Taken(Command),
    /// A bare letter or symbol would fire while typing.
    NeedsModifier,
    /// Keys that move around the window (Esc, Tab alone, Enter, ...) stay put.
    Reserved,
}

#[derive(Clone, Debug)]
pub struct Keymap {
    chords: BTreeMap<Command, Option<Chord>>,
}

impl Default for Keymap {
    fn default() -> Keymap {
        Keymap { chords: Command::ALL.iter().map(|&c| (c, Some(c.default_chord()))).collect() }
    }
}

impl Keymap {
    pub fn chord(&self, c: Command) -> Option<&Chord> {
        self.chords.get(&c)?.as_ref()
    }

    pub fn is_default(&self, c: Command) -> bool {
        self.chord(c) == Some(&c.default_chord())
    }

    pub fn command_for(&self, chord: &Chord) -> Option<Command> {
        self.chords.iter().find(|(_, v)| v.as_ref() == Some(chord)).map(|(c, _)| *c)
    }

    /// Give `command` this chord. Refused when it is taken, reserved, or bare.
    pub fn set(&mut self, command: Command, chord: Chord) -> Result<(), Refused> {
        if matches!(chord.key.as_str(), "Escape" | "Enter" | "Space" | "Backspace" | "Delete") && !chord.ctrl && !chord.alt {
            return Err(Refused::Reserved);
        }
        if chord.key == "Tab" && !chord.ctrl && !chord.alt {
            return Err(Refused::Reserved);
        }
        if !chord.ctrl && !chord.alt && chord.needs_modifier() {
            return Err(Refused::NeedsModifier);
        }
        match self.command_for(&chord) {
            Some(other) if other != command => Err(Refused::Taken(other)),
            _ => {
                self.chords.insert(command, Some(chord));
                Ok(())
            }
        }
    }

    /// Give `command` the chord and take it from whoever had it, who goes unbound.
    pub fn swap_in(&mut self, command: Command, chord: Chord) {
        if let Some(other) = self.command_for(&chord) {
            self.chords.insert(other, None);
        }
        self.chords.insert(command, Some(chord));
    }

    pub fn clear(&mut self, command: Command) {
        self.chords.insert(command, None);
    }

    pub fn reset(&mut self, command: Command) {
        let d = command.default_chord();
        // A default another command now holds goes unbound, so the invariant holds.
        if let Some(other) = self.command_for(&d) {
            if other != command {
                self.chords.insert(other, None);
            }
        }
        self.chords.insert(command, Some(d));
    }

    pub fn reset_all(&mut self) {
        *self = Keymap::default();
    }

    /// Only what differs from the defaults, one `id = chord` (or `id = none`) per line.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for &c in &Command::ALL {
            if self.is_default(c) {
                continue;
            }
            match self.chord(c) {
                Some(ch) => out.push_str(&format!("{} = {}\n", c.id(), ch)),
                None => out.push_str(&format!("{} = none\n", c.id())),
            }
        }
        out
    }

    /// Read `to_text`'s output over the defaults. Unknown commands, bad chords
    /// and lines that would give one chord to two commands are skipped, so a
    /// hand-edited file can never leave the map inconsistent.
    pub fn from_text(text: &str) -> Keymap {
        let mut map = Keymap::default();
        let mut wanted = Vec::new();
        for line in text.lines() {
            let Some((id, value)) = line.split_once('=') else { continue };
            let Some(&cmd) = Command::ALL.iter().find(|c| c.id() == id.trim()) else { continue };
            match value.trim() {
                "none" => wanted.push((cmd, None)),
                v => {
                    if let Some(ch) = Chord::parse(v) {
                        wanted.push((cmd, Some(ch)));
                    }
                }
            }
        }
        // Unbind every command the file mentions first, then bind: a swap in the
        // file (A takes B's default, B takes A's) must not look like a clash.
        for (cmd, _) in &wanted {
            map.chords.insert(*cmd, None);
        }
        for (cmd, ch) in wanted {
            if let Some(ch) = ch {
                if map.command_for(&ch).is_none() {
                    map.chords.insert(cmd, Some(ch));
                }
            }
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    #[test]
    fn chords_parse_and_print_both_spellings() {
        assert_eq!(c("ctrl+shift+o").to_string(), "Ctrl+Shift+O");
        assert_eq!(c("Ctrl+,"), c("Ctrl+Comma"));
        assert_eq!(c("Ctrl+,").to_string(), "Ctrl+,");
        assert_eq!(c("Ctrl++").key, "Plus");
        assert!(Chord::parse("Ctrl+").is_none());
        assert!(Chord::parse("Hyper+O").is_none());
    }

    #[test]
    fn defaults_have_no_clashes() {
        let m = Keymap::default();
        for &a in &Command::ALL {
            let ch = m.chord(a).unwrap();
            assert_eq!(m.command_for(ch), Some(a), "{} clashes", a.id());
        }
    }

    #[test]
    fn a_taken_chord_is_refused_and_names_its_owner() {
        let mut m = Keymap::default();
        assert_eq!(m.set(Command::CloseTab, c("Ctrl+O")), Err(Refused::Taken(Command::Open)));
        assert!(m.is_default(Command::CloseTab));
    }

    #[test]
    fn swap_in_unbinds_the_previous_owner() {
        let mut m = Keymap::default();
        m.swap_in(Command::CloseTab, c("Ctrl+O"));
        assert_eq!(m.command_for(&c("Ctrl+O")), Some(Command::CloseTab));
        assert!(m.chord(Command::Open).is_none());
    }

    #[test]
    fn bare_letters_and_reserved_keys_are_refused() {
        let mut m = Keymap::default();
        assert_eq!(m.set(Command::Open, c("Q")), Err(Refused::NeedsModifier));
        assert_eq!(m.set(Command::Open, c("Escape")), Err(Refused::Reserved));
        assert_eq!(m.set(Command::Open, c("Tab")), Err(Refused::Reserved));
        assert_eq!(m.set(Command::Open, c("F5")), Ok(()));
        // Page keys work bare, as in every reader; but a held-back one is still unique.
        assert_eq!(m.set(Command::Open, c("PageDown")), Err(Refused::Taken(Command::NextPage)));
    }

    #[test]
    fn only_changes_are_saved_and_they_round_trip() {
        let mut m = Keymap::default();
        assert_eq!(m.to_text(), "");
        m.set(Command::Open, c("Ctrl+Shift+O")).unwrap();
        m.clear(Command::GoToPage);
        let back = Keymap::from_text(&m.to_text());
        assert_eq!(back.chord(Command::Open), Some(&c("Ctrl+Shift+O")));
        assert!(back.chord(Command::GoToPage).is_none());
        assert!(back.is_default(Command::ZoomIn));
    }

    #[test]
    fn a_hand_edited_file_cannot_make_two_commands_share_a_chord() {
        let m = Keymap::from_text("open = Ctrl+W\nclose-tab = Ctrl+W\nnonsense = Ctrl+Q\nzoom-in = ???\n");
        assert_eq!(m.chord(Command::Open), Some(&c("Ctrl+W")));
        assert!(m.chord(Command::CloseTab).is_none());
        assert!(m.is_default(Command::ZoomIn));
    }

    #[test]
    fn two_commands_may_trade_chords_in_the_file() {
        let m = Keymap::from_text("open = Ctrl+W\nclose-tab = Ctrl+O\n");
        assert_eq!(m.chord(Command::Open), Some(&c("Ctrl+W")));
        assert_eq!(m.chord(Command::CloseTab), Some(&c("Ctrl+O")));
    }

    #[test]
    fn reset_takes_the_default_back_from_a_command_that_holds_it() {
        let mut m = Keymap::default();
        m.swap_in(Command::CloseTab, c("Ctrl+O"));
        m.reset(Command::Open);
        assert!(m.is_default(Command::Open));
        assert!(m.chord(Command::CloseTab).is_none());
    }
}
