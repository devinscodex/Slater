//! Slater's one theme: dark. Colours are Darkline's dark palette (MIT OR
//! Apache-2.0, crates/rune-view/src/theme.rs), with the chrome surfaces derived
//! from its canvas colour. There is no light theme and no theme picker; the "Use
//! dark pages" setting recolours the page itself instead.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const CANVAS: Color32 = Color32::from_rgb(0x14, 0x15, 0x18);
/// Toolbar, tab row and side panel: one step lighter than the canvas.
pub const CHROME: Color32 = Color32::from_rgb(0x1b, 0x1c, 0x20);
/// Hovered chrome controls.
pub const HOVER: Color32 = Color32::from_rgb(0x2a, 0x2c, 0x32);
pub const BORDER: Color32 = Color32::from_rgb(0x2e, 0x30, 0x36);
pub const TEXT: Color32 = Color32::from_rgb(0xee, 0xf0, 0xf4);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa0, 0xab);
/// Darkline's dark accent (teal): focus ring, current page, checked items.
pub const ACCENT: Color32 = Color32::from_rgb(0x2d, 0xd4, 0xbf);

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = CHROME;
    v.window_fill = CHROME;
    v.extreme_bg_color = CANVAS;
    v.faint_bg_color = CHROME;
    v.override_text_color = Some(TEXT);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
        w.bg_fill = CHROME;
        w.weak_bg_fill = CHROME;
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = CornerRadius::same(4);
    }
    v.widgets.hovered.bg_fill = HOVER;
    v.widgets.hovered.weak_bg_fill = HOVER;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.corner_radius = CornerRadius::same(4);
    v.widgets.active.bg_fill = HOVER;
    v.widgets.active.weak_bg_fill = HOVER;
    v.widgets.active.corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(8);
    ctx.set_visuals(v);
}
