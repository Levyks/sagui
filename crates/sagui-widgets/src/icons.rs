//! Shared crisp vector UI icons painted via `PaintCx` (zero font-glyph dependency).

use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::PaintCx;

/// Paints a centered down-pointing chevron (`v`) at `center`.
pub(crate) fn draw_chevron_down(cx: &mut PaintCx<'_>, center: Point, color: Color) {
    cx.draw_line(
        Point::new(center.x - 4.0, center.y - 2.0),
        Point::new(center.x, center.y + 2.2),
        color,
        1.6,
    );
    cx.draw_line(
        Point::new(center.x, center.y + 2.2),
        Point::new(center.x + 4.0, center.y - 2.0),
        color,
        1.6,
    );
}

/// Paints a 3-bar hamburger menu icon centered vertically at `y`, spanning `[x0, x0 + width]`.
pub(crate) fn draw_hamburger(cx: &mut PaintCx<'_>, x0: f64, y: f64, width: f64, color: Color) {
    for dy in [-4.5, 0.0, 4.5] {
        cx.draw_line(
            Point::new(x0, y + dy),
            Point::new(x0 + width, y + dy),
            color,
            1.6,
        );
    }
}

/// Paints a crisp `×` close icon centered at `center`.
pub(crate) fn draw_close_x(cx: &mut PaintCx<'_>, center: Point, half_size: f64, color: Color) {
    cx.draw_line(
        Point::new(center.x - half_size, center.y - half_size),
        Point::new(center.x + half_size, center.y + half_size),
        color,
        1.6,
    );
    cx.draw_line(
        Point::new(center.x + half_size, center.y - half_size),
        Point::new(center.x - half_size, center.y + half_size),
        color,
        1.6,
    );
}

pub(crate) fn disclosure(cx: &mut PaintCx<'_>, c: Point, expanded: bool, color: Color) {
    if expanded {
        draw_chevron_down(cx, c, color);
    } else {
        for dy in [-4., 4.] {
            cx.draw_line(
                Point::new(c.x - 2., c.y + dy),
                Point::new(c.x + 2., c.y),
                color,
                1.6,
            );
        }
    }
}

pub(crate) fn check(
    cx: &mut PaintCx<'_>,
    center: Point,
    state: crate::CheckState,
    disabled: bool,
    hovered: bool,
) {
    use crate::CheckState::*;
    use sagui_core::geometry::{Rect, RoundedRect};
    let t = *cx.theme();
    let p = |x, y| Point::new(center.x + x, center.y + y);
    let rr = RoundedRect::from_rect(
        Rect::new(center.x - 9., center.y - 9., center.x + 9., center.y + 9.),
        4.,
    );
    let fill = if disabled {
        t.border
    } else if hovered {
        t.accent_hover
    } else {
        t.accent
    };
    if state == Unchecked {
        cx.fill_rounded_rect(rr, t.surface_bg);
        cx.stroke_rounded_rect(
            rr,
            if hovered && !disabled {
                t.accent
            } else {
                t.border
            },
            1.5,
        );
    } else {
        cx.fill_rounded_rect(rr, fill);
        let ink = if disabled {
            t.muted_text
        } else {
            t.accent_text
        };
        if state == Mixed {
            cx.draw_line(p(-4., 0.), p(4., 0.), ink, 2.);
        } else {
            cx.draw_line(p(-4.6, 0.2), p(-1.4, 3.3), ink, 2.);
            cx.draw_line(p(-1.4, 3.3), p(4.7, -3.1), ink, 2.);
        }
    }
}
