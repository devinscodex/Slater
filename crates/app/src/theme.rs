//! Slater's one theme: dark, using Darkline's dark tokens (rune's `theme.json`,
//! v2 background, text and border tokens; a handful of its ~900 values). There
//! is no light theme, no theme picker and no teal: Darkline's accent is its soft
//! violet. "Use dark pages" recolours the page itself instead of the window.

use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

/// bg-deep: behind the pages, the title row and the side panel.
pub const CANVAS: Color32 = Color32::from_rgb(0x08, 0x08, 0x08);
/// The active tab.
pub const TAB: Color32 = Color32::from_rgb(0x21, 0x21, 0x21);
/// bg-base: the toolbar.
pub const CHROME: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
/// layer-01: menus and popups.
pub const MENU: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);
/// Hovered controls (Darkline layer-02).
pub const HOVER: Color32 = Color32::from_rgb(0x2e, 0x2e, 0x2e);
/// text-muted, for secondary labels.
pub const SECONDARY: Color32 = Color32::from_rgb(0xae, 0xae, 0xae);
/// The side panel width, as Darkline's.
pub const SIDEBAR_W: f32 = 260.0;
/// A selected row: white at 10% over the panel (Darkline's overlay-pressed).
pub const PRESSED: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
/// border-base, white at 10% over the toolbar.
pub const BORDER: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x2d);
pub const TEXT: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
/// text-faint.
pub const MUTED: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
/// Theme colours, Darkline's: (id, name, primary in dark, accent in dark). The
/// primary fills switches; the accent marks the selection, the current page and focus.
pub const PALETTE: [(&str, &str, [u8; 3], [u8; 3]); 10] = [
    ("black-and-white", "Black and white", [0xfa, 0xfa, 0xfa], [0x8c, 0x8c, 0x8c]),
    ("verdigris", "Verdigris", [0x00, 0x6f, 0x53], [0x3f, 0xcf, 0xa4]),
    ("harbor", "Harbor", [0x2c, 0x61, 0x94], [0x8c, 0xc3, 0xfc]),
    ("lagoon", "Lagoon", [0x00, 0x6c, 0x70], [0x77, 0xcf, 0xd3]),
    ("sage", "Sage", [0x38, 0x6a, 0x4b], [0x97, 0xcd, 0xa9]),
    ("lavender", "Lavender", [0x5d, 0x52, 0x92], [0xbc, 0xb3, 0xfa]),
    ("rose", "Rose", [0x83, 0x48, 0x60], [0xea, 0xa7, 0xc0]),
    ("clay", "Clay", [0x86, 0x4c, 0x36], [0xed, 0xac, 0x93]),
    ("slate", "Slate", [0x4f, 0x5f, 0x74], [0xad, 0xc0, 0xd8]),
    ("heather", "Heather", [0x6d, 0x52, 0x76], [0xd0, 0xb1, 0xd9]),
];

/// Index into `PALETTE` of the colour in use.
static CHOSEN: AtomicUsize = AtomicUsize::new(1);

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Pick a theme colour by id (unknown ids give Verdigris, the default).
pub fn choose(id: &str) {
    let i = PALETTE.iter().position(|p| p.0 == id).unwrap_or(1);
    CHOSEN.store(i, Ordering::Relaxed);
}

/// Marks the selection, the current page and focus.
pub fn accent() -> Color32 {
    rgb(PALETTE[CHOSEN.load(Ordering::Relaxed)].3)
}

/// Fills checked switches.
pub fn primary() -> Color32 {
    rgb(PALETTE[CHOSEN.load(Ordering::Relaxed)].2)
}
/// A dark page: what black and white pixels become (Darkline's page is #18181a).
pub const PAGE_BLACK_TO: [u8; 3] = [0xc9, 0xc9, 0xcb];
pub const PAGE_WHITE_TO: [u8; 3] = [0x18, 0x18, 0x1a];

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = CHROME;
    v.window_fill = MENU;
    v.extreme_bg_color = CANVAS;
    v.faint_bg_color = CHROME;
    v.override_text_color = Some(TEXT);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.selection.bg_fill = accent().gamma_multiply(0.30);
    v.selection.stroke = Stroke::new(1.0, accent());
    v.hyperlink_color = accent();
    for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
        w.bg_fill = CHROME;
        w.weak_bg_fill = CHROME;
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = CornerRadius::same(4);
    }
    for w in [&mut v.widgets.hovered, &mut v.widgets.active] {
        w.bg_fill = HOVER;
        w.weak_bg_fill = HOVER;
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = CornerRadius::same(4);
    }
    // Scroll bars as in Darkline: a thin overlay pill with no track, 6 px wide,
    // swelling to 10 px under the pointer, invisible until the view is scrolled.
    ctx.all_styles_mut(|st| {
        let sc = &mut st.spacing.scroll;
        *sc = egui::style::ScrollStyle::floating();
        sc.floating_width = 6.0;
        sc.bar_width = 10.0;
        sc.bar_inner_margin = 2.0;
        sc.bar_outer_margin = 2.0;
        sc.handle_min_length = 32.0;
        sc.active_handle_opacity = 0.8;
        sc.interact_handle_opacity = 1.0;
    });
    v.menu_corner_radius = CornerRadius::same(8);
    // Ctrl+plus, Ctrl+minus and Ctrl+0 are Slater's own commands (they zoom the
    // page, and can be changed in Settings), not egui's whole-interface zoom.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_visuals(v);
}
