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

/// Paints an arrow to the left, `size` wide, at `center`.
pub(crate) fn draw_arrow_left(cx: &mut PaintCx<'_>, center: Point, size: f64, color: Color) {
    let (w, h) = (size * 0.4, size * 0.32);
    let tip = Point::new(center.x - w, center.y);
    let mut line = |to: Point| cx.draw_line(tip, to, color, 1.8);
    line(Point::new(center.x + w, center.y));
    line(Point::new(tip.x + h, center.y - h));
    line(Point::new(tip.x + h, center.y + h));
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

/// [`disclosure`] part of the way from closed (0) to open (1).
pub(crate) fn disclosure_turning(cx: &mut PaintCx<'_>, c: Point, open: f64, color: Color) {
    let at = |from: (f64, f64), to: (f64, f64)| {
        Point::new(
            c.x + from.0 + (to.0 - from.0) * open,
            c.y + from.1 + (to.1 - from.1) * open,
        )
    };
    let tip = at((2.0, 0.0), (0.0, 2.2));
    cx.draw_line(at((-2.0, -4.0), (4.0, -2.0)), tip, color, 1.6);
    cx.draw_line(tip, at((-2.0, 4.0), (-4.0, -2.0)), color, 1.6);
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
