//! Slater's one theme: dark, using Darkline's dark tokens (rune's `theme.json`,
//! v2 background, text and border tokens; a handful of its ~900 values). There
//! is no light theme, no theme picker and no teal: Darkline's accent is its soft
//! violet. "Use dark pages" recolours the page itself instead of the window.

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
/// border-base, white at 10% over the toolbar.
pub const BORDER: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x2d);
pub const TEXT: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
/// text-faint.
pub const MUTED: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
/// Current page outline and checked items.
pub const ACCENT: Color32 = Color32::from_rgb(0xbe, 0xa2, 0xc7);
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
    v.selection.bg_fill = ACCENT.gamma_multiply(0.30);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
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
    ctx.set_visuals(v);
}
