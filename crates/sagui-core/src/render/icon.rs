//! Vector icons as a compact opcode stream.

use super::{FillRule, PaintCx, PathGeometry};
use crate::color::{Color, StrokeLineCap, StrokeLineJoin, StrokeStyle};
use crate::geometry::{Point, Rect, Vec2};

/// Side of the square grid icons are drawn on.
const GRID: f64 = 24.0;
/// Stroke width in DIP of an icon drawn 16 DIP large. It scales with the size.
const STROKE_AT_16: f64 = 1.5;

/// A vector icon on a 24-unit grid, stroked unless its data says otherwise.
///
/// The data is a stream of operations. Each starts with one byte: the low four
/// bits are 0 move (1 point), 1 line (1 point), 2 quadratic curve (control,
/// end), 3 cubic curve (2 controls, end) or 4 close (no points). Bit 0x10
/// (x) and bit 0x20 (y) let [`PaintCx::draw_icon`] move the operation's end
/// point by up to half a device pixel so that straight strokes stay sharp.
/// Set the bit on every point that shares the coordinate, or leave all clear.
/// The points follow as `x, y` byte pairs in tenths of a unit, `0..=240`.
///
///
/// Two more operations, followed by one byte and no points, change how what
/// comes after them is painted. 5 strokes it, the byte being the width in
/// tenths of a unit, where 20 is the normal width. 6 fills it, with the nonzero
/// rule for 0 and the even-odd rule for 1.
///
/// Data that ends early or has an unknown operation is drawn up to that point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon {
    data: &'static [u8],
}

impl Icon {
    /// An icon from its operation stream. See the type for the format.
    pub const fn from_data(data: &'static [u8]) -> Self {
        Self { data }
    }
}

/// The offset that puts an edge of a stroke `width` device pixels wide, centred
/// at `at`, on a pixel boundary. Never more than half a pixel.
fn snap(at: f64, width: f64) -> f64 {
    let half = width / 2.0;
    let low = (at - half).round() + half - at;
    let high = (at + half).round() - half - at;
    if low.abs() <= high.abs() { low } else { high }
}

fn decode(data: &[u8], origin: Point, unit: f64, width: f64, scale: f64) -> (PathGeometry, &[u8]) {
    let mut path = PathGeometry::new();
    // No operation that adds to the path averages under two bytes.
    path.ops.reserve_exact(data.len() / 2);
    // Current point's and subpath start's snapping offsets.
    let (mut off, mut start_off) = (Vec2::ZERO, Vec2::ZERO);
    let mut rest = data;
    while let Some((&head, tail)) = rest.split_first() {
        let points = match head & 0x0F {
            0 | 1 => 1,
            2 => 2,
            3 => 3,
            4 => 0,
            _ => break,
        };
        let Some((bytes, tail)) = tail.split_at_checked(points * 2) else {
            break;
        };
        rest = tail;
        if points == 0 {
            path = path.close();
            off = start_off;
            continue;
        }
        let at = |i: usize| {
            origin + Vec2::new(f64::from(bytes[i * 2]), f64::from(bytes[i * 2 + 1])) * (unit / 10.0)
        };
        let end = at(points - 1);
        let next = Vec2::new(
            if head & 0x10 != 0 {
                snap(end.x * scale, width * scale) / scale
            } else {
                0.0
            },
            if head & 0x20 != 0 {
                snap(end.y * scale, width * scale) / scale
            } else {
                0.0
            },
        );
        // Control points move with their neighbour, which keeps tangents.
        path = match head & 0x0F {
            0 => {
                start_off = next;
                path.move_to(end + next)
            }
            1 => path.line_to(end + next),
            2 => path.quad_to(at(0) + (off + next) * 0.5, end + next),
            _ => path.cubic_to(at(0) + off, at(1) + next, end + next),
        };
        off = next;
    }
    (path, rest)
}

impl PaintCx<'_> {
    /// Draws `icon` in the largest square centred in `rect`, strokes with round
    /// caps and joins. The stroke is 1.5 DIP wide at 16 DIP and scales with the
    /// size. Straight strokes are snapped to device pixels, assuming the
    /// window's origin is on one.
    pub fn draw_icon(&mut self, icon: Icon, rect: Rect, color: Color) {
        let size = rect.width().min(rect.height());
        if !(size > 0.0 && size.is_finite()) {
            return;
        }
        let normal = STROKE_AT_16 * size / 16.0;
        let origin = rect.center() - Vec2::new(size, size) * 0.5;
        let mut data = icon.data;
        // The width of a stroke, or the rule of a fill.
        let (mut width, mut fill) = (normal, None);
        let mut first = true;
        loop {
            // A fill has no width to snap: its edges go on pixel boundaries.
            let snapped = if fill.is_some() { 0.0 } else { width };
            let (path, rest) = decode(data, origin, size / GRID, snapped, self.dpi_scale());
            let next = match *rest {
                [kind @ (5 | 6), value, ref tail @ ..] => Some((kind, value, tail)),
                _ => None,
            };
            // Plain data is one stroke, even when it is empty.
            if !path.ops.is_empty() || (first && next.is_none()) {
                if let Some(rule) = fill {
                    self.fill_path(path.fill_rule(rule), color);
                } else {
                    let mut style = StrokeStyle::solid(width);
                    style.cap = StrokeLineCap::Round;
                    style.join = StrokeLineJoin::Round;
                    self.stroke_path(path, color, style);
                }
            }
            let Some((kind, value, tail)) = next else {
                break;
            };
            if kind == 5 {
                (width, fill) = (normal * f64::from(value) / 20.0, None);
            } else {
                fill = Some(if value == 0 {
                    FillRule::NonZero
                } else {
                    FillRule::EvenOdd
                });
            }
            data = tail;
            first = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{PathOp, RenderCommand, RenderList};

    fn draw(data: &'static [u8], rect: Rect, scale: f64) -> (Vec<PathOp>, StrokeStyle) {
        let mut list = RenderList::new();
        PaintCx::new(&mut list, scale).draw_icon(Icon::from_data(data), rect, Color::WHITE);
        match list.commands() {
            [RenderCommand::StrokePath { path, style, .. }] => (path.ops.clone(), style.clone()),
            other => panic!("expected one stroke, got {other:?}"),
        }
    }

    const SQUARE: &[u8] = &[
        0, 0, 0, 1, 240, 0, 2, 240, 240, 120, 240, 3, 0, 1, 2, 3, 4, 5, 4,
    ];

    #[test]
    fn every_operation_is_scaled_into_the_centred_square() {
        let (ops, style) = draw(SQUARE, Rect::new(10.0, 0.0, 70.0, 48.0), 1.0);
        let p = Point::new;
        assert_eq!(
            ops,
            [
                PathOp::MoveTo(p(16.0, 0.0)),
                PathOp::LineTo(p(64.0, 0.0)),
                PathOp::QuadTo(p(64.0, 48.0), p(40.0, 48.0)),
                PathOp::CubicTo(p(16.0, 0.2), p(16.4, 0.6000000000000001), p(16.8, 1.0)),
                PathOp::Close,
            ]
        );
        assert_eq!(style.width, 4.5);
        assert_eq!(style.cap, StrokeLineCap::Round);
        assert_eq!(style.join, StrokeLineJoin::Round);
    }

    #[test]
    fn flagged_strokes_have_an_edge_on_a_device_pixel() {
        // A horizontal line at y = 5 units and a vertical one at x = 5 units.
        const CROSS: &[u8] = &[0x20, 20, 50, 0x21, 220, 50, 0x10, 50, 20, 0x11, 50, 220];
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (ops, style) = draw(CROSS, Rect::new(8.0, 8.0, 24.0, 24.0), scale);
            let [
                PathOp::MoveTo(a),
                PathOp::LineTo(b),
                PathOp::MoveTo(c),
                PathOp::LineTo(d),
            ] = ops[..]
            else {
                panic!("{ops:?}")
            };
            assert_eq!((a.y, c.x), (b.y, d.x), "lines stay straight");
            for centre in [a.y, c.x] {
                let edge = (centre - style.width / 2.0) * scale;
                let other = (centre + style.width / 2.0) * scale;
                let off = |v: f64| (v - v.round()).abs();
                assert!(off(edge) < 1e-9 || off(other) < 1e-9, "{scale}: {centre}");
                let ideal = 8.0 + 5.0 * 16.0 / 24.0;
                assert!((centre - ideal).abs() * scale <= 0.5);
            }
        }
    }

    #[test]
    fn controls_follow_their_snapped_end_points() {
        // A corner: the tangents are horizontal at the start, vertical at the end.
        const CORNER: &[u8] = &[0x20, 100, 30, 0x13, 150, 30, 210, 90, 210, 140];
        let (ops, _) = draw(CORNER, Rect::new(0.0, 0.0, 16.0, 16.0), 1.0);
        let [PathOp::MoveTo(a), PathOp::CubicTo(c1, c2, b)] = ops[..] else {
            panic!("{ops:?}")
        };
        assert_eq!(c1.y, a.y);
        assert_eq!(c2.x, b.x);
    }

    #[test]
    fn broken_data_stops_without_panicking() {
        let (ops, _) = draw(&[0, 1, 1, 1, 2], Rect::new(0.0, 0.0, 16.0, 16.0), 1.0);
        assert_eq!(ops.len(), 1);
        let (ops, _) = draw(&[9, 1, 1], Rect::new(0.0, 0.0, 16.0, 16.0), 1.0);
        assert!(ops.is_empty());
    }

    #[test]
    fn a_style_operation_changes_what_follows() {
        const MIXED: &[u8] = &[
            0, 0, 0, 1, 240, 0, // a stroke of the normal width
            5, 10, 0, 0, 10, 1, 240, 10, // one half as wide
            6, 1, 0, 0, 20, 1, 240, 20, 1, 240, 40, 4, // an even-odd fill
        ];
        let mut list = RenderList::new();
        PaintCx::new(&mut list, 1.0).draw_icon(
            Icon::from_data(MIXED),
            Rect::new(0.0, 0.0, 16.0, 16.0),
            Color::WHITE,
        );
        let [
            RenderCommand::StrokePath { style: normal, .. },
            RenderCommand::StrokePath { style: thin, .. },
            RenderCommand::FillPath { path, .. },
        ] = list.commands()
        else {
            panic!("{:?}", list.commands())
        };
        assert_eq!((normal.width, thin.width), (1.5, 0.75));
        assert_eq!(path.fill_rule, FillRule::EvenOdd);
    }

    #[test]
    fn an_empty_rectangle_draws_nothing() {
        let mut list = RenderList::new();
        PaintCx::new(&mut list, 1.0).draw_icon(
            Icon::from_data(SQUARE),
            Rect::new(0.0, 0.0, 0.0, 16.0),
            Color::WHITE,
        );
        assert!(list.is_empty());
    }
}
