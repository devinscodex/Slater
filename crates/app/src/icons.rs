//! Small line icons, drawn with the painter in the current text colour so they
//! follow the theme and need no image files. The shapes are Darkline's (its
//! 16-unit icon set, drawn on a 16 x 16 grid), redrawn here as painter calls.

use eframe::egui::{Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Menu,
    Sidebar,
    /// One page per row.
    PageOne,
    /// Two pages per row: an open book.
    PageTwo,
    /// Four or more pages per row: a 2 x 2 grid.
    PageGrid,
    Plus,
    Minus,
    Close,
    Sliders,
    Appearance,
    Keyboard,
    Help,
    Info,
    ArrowLeft,
    ArrowRight,
    Reset,
}

const SIZE: f32 = 30.0;

/// A flat square icon button; highlights on hover, and `selected` shows it pressed.
pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, selected: bool) -> Response {
    icon_button_sized(ui, icon, tip, selected, SIZE)
}

pub fn icon_button_sized(ui: &mut Ui, icon: Icon, tip: &str, selected: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact_selectable(&resp, selected && icon != Icon::Sidebar);
        if resp.hovered() || (selected && icon != Icon::Sidebar) {
            ui.painter().rect_filled(rect, 6.0, v.weak_bg_fill);
        }
        let color = if selected || resp.hovered() { crate::theme::TEXT } else { crate::theme::SECONDARY };
        paint(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat((size * 0.6).max(14.0))), color, selected);
    }
    resp.on_hover_text(tip)
}

/// Draw `icon` into `r` (square). `on` fills the sidebar icon's panel half.
pub fn paint(ui: &Ui, icon: Icon, r: Rect, color: Color32, on: bool) {
    let p = ui.painter();
    let k = r.width() / 16.0;
    let at = |x: f32, y: f32| Pos2::new(r.left() + x * k, r.top() + y * k);
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), Vec2::new(w * k, h * k));
    let s = Stroke::new((1.2 * k).max(1.0), color);
    let line = |a: (f32, f32), b: (f32, f32)| p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    let outline = |x: f32, y: f32, w: f32, h: f32, round: f32| p.rect_stroke(rect(x, y, w, h), round * k, s, StrokeKind::Middle);
    match icon {
        Icon::Menu => {
            for y in [4.5, 8.0, 11.5] {
                line((2.0, y), (14.0, y));
            }
        }
        Icon::Sidebar => {
            if on {
                p.rect_filled(rect(1.5, 2.5, 4.7, 11.0), 1.0 * k, color.gamma_multiply(0.25));
            }
            outline(1.5, 2.5, 13.0, 11.0, 1.5);
            line((6.2, 2.5), (6.2, 13.5));
        }
        Icon::PageOne => {
            outline(4.5, 2.5, 7.0, 11.0, 1.0);
        }
        Icon::PageTwo => {
            outline(1.5, 3.5, 6.0, 9.0, 1.0);
            outline(8.5, 3.5, 6.0, 9.0, 1.0);
        }
        Icon::PageGrid => {
            for (x, y) in [(2.5, 1.5), (9.0, 1.5), (2.5, 8.5), (9.0, 8.5)] {
                outline(x, y, 4.5, 6.0, 0.75);
            }
        }
        Icon::Plus => {
            line((2.5, 8.0), (13.5, 8.0));
            line((8.0, 2.5), (8.0, 13.5));
        }
        Icon::Minus => {
            line((2.5, 8.0), (13.5, 8.0));
        }
        Icon::Close => {
            line((4.5, 4.5), (11.5, 11.5));
            line((11.5, 4.5), (4.5, 11.5));
        }
        Icon::Sliders => {
            line((1.5, 4.5), (8.0, 4.5));
            line((13.0, 4.5), (14.5, 4.5));
            line((1.5, 11.5), (3.0, 11.5));
            line((8.0, 11.5), (14.5, 11.5));
            p.circle_stroke(at(10.5, 4.5), 2.0 * k, s);
            p.circle_stroke(at(5.5, 11.5), 2.0 * k, s);
        }
        Icon::Appearance => {
            for (a, b) in [((1.5, 4.5), (4.5, 1.5)), ((1.5, 14.5), (14.5, 1.5)), ((11.5, 14.5), (14.5, 11.5)), ((1.5, 9.5), (9.5, 1.5)), ((6.5, 14.5), (14.5, 6.5))] {
                line(a, b);
            }
        }
        Icon::Keyboard => {
            outline(1.5, 3.5, 13.0, 9.0, 1.5);
            for x in [4.0, 6.5, 9.0, 11.5] {
                line((x, 6.2), (x + 0.1, 6.2));
            }
            line((4.0, 9.8), (12.0, 9.8));
        }
        Icon::Help => {
            p.circle_stroke(at(8.0, 8.0), 6.5 * k, s);
            line((6.2, 6.3), (6.4, 5.6));
            line((6.4, 5.6), (8.0, 5.0));
            line((8.0, 5.0), (9.5, 5.8));
            line((9.5, 5.8), (9.6, 7.0));
            line((9.6, 7.0), (8.0, 8.2));
            line((8.0, 8.2), (8.0, 9.2));
            line((8.0, 11.0), (8.0, 11.1));
        }
        Icon::Info => {
            outline(2.0, 2.0, 12.0, 12.0, 0.0);
            line((6.1, 7.3), (7.1, 7.3));
            line((7.1, 7.3), (7.1, 11.0));
            line((7.1, 5.0), (7.1, 5.1));
        }
        Icon::ArrowLeft => {
            line((12.5, 8.0), (3.5, 8.0));
            line((7.0, 4.5), (3.5, 8.0));
            line((7.0, 11.5), (3.5, 8.0));
        }
        Icon::ArrowRight => {
            line((3.5, 8.0), (12.5, 8.0));
            line((9.0, 4.5), (12.5, 8.0));
            line((9.0, 11.5), (12.5, 8.0));
        }
        Icon::Reset => {
            line((2.5, 6.5), (11.5, 6.5));
            line((12.5, 7.5), (12.5, 10.5));
            line((12.5, 11.5), (8.5, 11.5));
            line((5.5, 3.5), (2.5, 6.5));
            line((2.5, 6.5), (5.5, 9.5));
        }
    }
}
