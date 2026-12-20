//! Small hand-drawn icons for toolbar buttons. Drawn with the painter in the
//! current text colour so they follow the theme and need no image files.

use eframe::egui::{self, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Menu,
    Sidebar,
    Grid,
    Plus,
    Minus,
    Close,
}

const SIZE: f32 = 30.0;

/// A flat square icon button; highlights on hover, and `selected` shows it pressed.
pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, selected: bool) -> Response {
    icon_button_sized(ui, icon, tip, selected, SIZE)
}

pub fn icon_button_sized(ui: &mut Ui, icon: Icon, tip: &str, selected: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact_selectable(&resp, selected);
        if resp.hovered() || selected {
            ui.painter().rect_filled(rect, 4.0, v.weak_bg_fill);
        }
        draw(ui, icon, rect.shrink(size * 0.27), Stroke::new(1.5, v.fg_stroke.color));
    }
    resp.on_hover_text(tip)
}

fn draw(ui: &Ui, icon: Icon, r: Rect, s: Stroke) {
    let p = ui.painter();
    let c = r.center();
    match icon {
        Icon::Menu => {
            for dy in [-4.5, 0.0, 4.5] {
                p.line_segment([Pos2::new(r.left(), c.y + dy), Pos2::new(r.right(), c.y + dy)], s);
            }
        }
        Icon::Sidebar => {
            p.rect_stroke(r, 2.0, s, egui::StrokeKind::Inside);
            let x = r.left() + r.width() * 0.38;
            p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], s);
        }
        Icon::Grid => {
            let w = r.width() * 0.42;
            for (ox, oy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let min = Pos2::new(r.left() + ox * (r.width() - w), r.top() + oy * (r.height() - w));
                p.rect_stroke(Rect::from_min_size(min, Vec2::splat(w)), 1.0, s, egui::StrokeKind::Inside);
            }
        }
        Icon::Plus => {
            p.line_segment([Pos2::new(r.left(), c.y), Pos2::new(r.right(), c.y)], s);
            p.line_segment([Pos2::new(c.x, r.top()), Pos2::new(c.x, r.bottom())], s);
        }
        Icon::Close => {
            p.line_segment([r.left_top(), r.right_bottom()], s);
            p.line_segment([r.right_top(), r.left_bottom()], s);
        }
        Icon::Minus => {
            p.line_segment([Pos2::new(r.left(), c.y), Pos2::new(r.right(), c.y)], s);
        }
    }
}
