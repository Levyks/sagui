//! The strings and the geometry that do not need a browser, so they are tested without one.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use sagui_core::geometry::{Point, Rect};
use sagui_core::render::{PathOp, RenderCommand};
use sagui_core::style::{FontFamily, FontWeight};

const SANS: &str = "system-ui,-apple-system,\"Segoe UI\",Roboto,sans-serif";
const MONO: &str = "ui-monospace,Consolas,Menlo,\"DejaVu Sans Mono\",monospace";

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The family list that `FontFamily::System` stands for: the application's font
/// bytes, else its chosen family, always backed by the system UI font.
/// `app_font` is the family the application's bytes are registered under.
pub fn system_families(family: Option<&str>, app_font: Option<&str>) -> String {
    match app_font.or(family) {
        Some(name) => format!("{},{SANS}", quoted(name)),
        None => SANS.to_owned(),
    }
}

/// The family list that `FontFamily::Monospace` stands for.
pub fn mono_families(family: Option<&str>) -> String {
    match family {
        Some(name) => format!("{},{MONO}", quoted(name)),
        None => MONO.to_owned(),
    }
}

/// A CSS `font` shorthand.
pub fn font(
    system: &str,
    family: &FontFamily,
    weight: FontWeight,
    italic: bool,
    size: f64,
) -> String {
    let weight = weight.value();
    // The browser slants a family with no italic face.
    let style = if italic { "italic " } else { "" };
    let weight = format_args!("{style}{weight}");
    match family {
        FontFamily::System => format!("{weight} {size}px {system}"),
        FontFamily::Monospace => {
            let mono = mono_families(sagui_core::fonts::mono_family().as_deref());
            format!("{weight} {size}px {mono}")
        }
        FontFamily::Named(name) => format!("{weight} {size}px {},{system}", quoted(name)),
    }
}

/// `rect` grown outwards to whole device pixels, still in logical units.
pub fn pixel_aligned(rect: Rect, scale: f64) -> Rect {
    Rect::new(
        (rect.x0 * scale).floor() / scale,
        (rect.y0 * scale).floor() / scale,
        (rect.x1 * scale).ceil() / scale,
        (rect.y1 * scale).ceil() / scale,
    )
}

/// An area that holds everything `command` paints, or `None` for the clip commands.
/// Text is not measured for this, so its area is generous and open to the right.
pub fn bounds(command: &RenderCommand) -> Option<Rect> {
    let disc = |p: Point, r: f64| Rect::new(p.x - r, p.y - r, p.x + r, p.y + r);
    // handles every RenderCommand
    Some(match command {
        RenderCommand::PushClip(_) | RenderCommand::PopClip => return None,
        RenderCommand::FillRect { rect, .. }
        | RenderCommand::StrokeRect { rect, .. }
        | RenderCommand::DrawImage { rect, .. } => rect.inflate(1.0, 1.0),
        RenderCommand::FillRoundedRect { rect, .. }
        | RenderCommand::StrokeRoundedRect { rect, .. } => rect.rect().inflate(1.0, 1.0),
        RenderCommand::DrawLine { p0, p1, width, .. } => {
            Rect::from_points(*p0, *p1).inflate(width + 1.0, width + 1.0)
        }
        RenderCommand::FillCircle { center, radius, .. } => disc(*center, radius + 1.0),
        RenderCommand::StrokeCircle {
            center,
            radius,
            width,
            ..
        } => disc(*center, radius + width + 1.0),
        RenderCommand::FillPath { path, .. } => path_bounds(&path.ops, 1.0),
        // Miters reach up to the miter limit times half the width.
        RenderCommand::StrokePath { path, style, .. } => {
            path_bounds(&path.ops, style.width * 2.0 + 1.0)
        }
        RenderCommand::DrawText {
            origin, font_size, ..
        } => Rect::new(
            origin.x - font_size,
            origin.y - font_size,
            f64::INFINITY,
            origin.y + font_size * 2.5,
        ),
        _ => {
            debug_assert!(false, "a new RenderCommand is not handled here");
            Rect::new(
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::INFINITY,
            )
        }
    })
}

/// The box of the control points, which holds the curves too.
fn path_bounds(ops: &[PathOp], reach: f64) -> Rect {
    let mut area = Rect::new(
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut add = |p: Point| {
        area = Rect::new(
            area.x0.min(p.x),
            area.y0.min(p.y),
            area.x1.max(p.x),
            area.y1.max(p.y),
        );
    };
    // A path may start with a segment, which then starts at the origin.
    if !matches!(ops.first(), Some(PathOp::MoveTo(_))) {
        add(Point::ORIGIN);
    }
    for &op in ops {
        // handles every PathOp
        match op {
            PathOp::MoveTo(p) | PathOp::LineTo(p) => add(p),
            PathOp::QuadTo(a, b) => [a, b].into_iter().for_each(&mut add),
            PathOp::CubicTo(a, b, c) => [a, b, c].into_iter().for_each(&mut add),
            PathOp::Close => {}
            _ => debug_assert!(false, "a new PathOp is not handled here"),
        }
    }
    area.inflate(reach, reach)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sagui_core::render::PathGeometry;

    #[test]
    fn font_bytes_win_over_a_family_and_system_fonts_back_both() {
        assert_eq!(system_families(None, None), SANS);
        assert!(system_families(Some("Inter"), None).starts_with("\"Inter\",system-ui"));
        assert!(system_families(Some("Inter"), Some("mine")).starts_with("\"mine\",system-ui"));
    }

    #[test]
    fn font_shorthand_carries_weight_size_and_family() {
        let shorthand = |family: &FontFamily, weight, size| font("x", family, weight, false, size);
        assert_eq!(
            shorthand(&FontFamily::System, FontWeight::Semibold, 13.5),
            "600 13.5px x"
        );
        assert!(
            shorthand(&FontFamily::Monospace, FontWeight::Bold, 12.0)
                .starts_with("700 12px ui-monospace")
        );
        assert_eq!(
            shorthand(&FontFamily::named("A \"B\""), FontWeight::Normal, 10.0),
            "400 10px \"A \\\"B\\\"\",x"
        );
    }

    #[test]
    fn italic_leads_the_shorthand_and_keeps_weight_and_family() {
        let font = |italic| font("x", &FontFamily::System, FontWeight::Bold, italic, 12.0);
        assert_eq!(font(true), "italic 700 12px x");
        assert_eq!(font(false), "700 12px x");
    }

    #[test]
    fn clips_grow_to_whole_device_pixels() {
        let rect = pixel_aligned(Rect::new(1.0, 1.0, 2.0, 2.0), 1.25);
        assert_eq!(rect, Rect::new(0.8, 0.8, 2.4, 2.4));
    }

    #[test]
    fn path_bounds_include_control_points_and_the_implicit_start() {
        let path = PathGeometry::new().line_to(Point::new(10.0, 20.0));
        assert_eq!(path_bounds(&path.ops, 0.0), Rect::new(0.0, 0.0, 10.0, 20.0));
        let path = PathGeometry::new()
            .move_to(Point::new(5.0, 5.0))
            .quad_to(Point::new(30.0, -2.0), Point::new(9.0, 9.0));
        assert_eq!(
            path_bounds(&path.ops, 1.0),
            Rect::new(4.0, -3.0, 31.0, 10.0)
        );
    }
}
