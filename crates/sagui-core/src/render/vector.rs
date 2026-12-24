//! Coverage fallback for renderers with only solid-color drawing and image support.
//! Retain device-native fast paths for ordinary controls. Complex shapes are lowered
//! to a single tightly cropped RGBA image, so clip order and blending are preserved.
use super::{
    Brush, Color, FillRule, ImageData, PathGeometry, PathOp, Point, Rect, RenderCommand,
    StrokeStyle,
};
use crate::color::{StrokeLineCap, StrokeLineJoin};
use kurbo::{BezPath, Cap, Join, PathEl, Shape, Stroke};

fn geometry(path: &PathGeometry) -> BezPath {
    let mut out = BezPath::new();
    for &op in &path.ops {
        if out.elements().is_empty() && !matches!(op, PathOp::MoveTo(_)) {
            out.move_to(Point::ORIGIN);
        }
        match op {
            PathOp::MoveTo(p) => out.move_to(p),
            PathOp::LineTo(p) => out.line_to(p),
            PathOp::QuadTo(c, p) => out.quad_to(c, p),
            PathOp::CubicTo(c, d, p) => out.curve_to(c, d, p),
            PathOp::Close => out.close_path(),
        }
    }
    out
}

fn outline(path: BezPath, style: &StrokeStyle, tolerance: f64) -> BezPath {
    if style.width <= 0. || !style.width.is_finite() {
        return BezPath::new();
    }
    let cap = match style.cap {
        StrokeLineCap::Flat => Cap::Butt,
        StrokeLineCap::Square => Cap::Square,
        StrokeLineCap::Round => Cap::Round,
    };
    let join = match style.join {
        StrokeLineJoin::Round => Join::Round,
        StrokeLineJoin::Miter => Join::Miter,
        StrokeLineJoin::Bevel => Join::Bevel,
    };
    let mut stroke = Stroke::new(style.width).with_caps(cap).with_join(join);
    if !style.dash_pattern.is_empty() {
        stroke = stroke.with_dashes(0., style.dash_pattern.iter().map(|d| d.max(tolerance)));
    }
    kurbo::stroke(path, &stroke, &Default::default(), tolerance)
}

fn sample(brush: &Brush, p: Point) -> Color {
    let (t, stops) = match brush {
        Brush::Solid(c) => return *c,
        Brush::LinearGradient(g) => {
            let delta = g.end - g.start;
            (
                (p - g.start).dot(delta) / delta.hypot2().max(f64::EPSILON),
                &g.stops,
            )
        }
        Brush::RadialGradient(g) => (
            (p - g.center).hypot() / g.radius.max(f64::EPSILON),
            &g.stops,
        ),
    };
    let t = t.clamp(0., 1.) as f32;
    let Some(first) = stops.first() else {
        return Color::TRANSPARENT;
    };
    let mut prev = first;
    if t < prev.offset {
        return prev.color;
    }
    for stop in &stops[1..] {
        if t < stop.offset {
            let f = (t - prev.offset) / (stop.offset - prev.offset);
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
            let (a, b) = (prev.color, stop.color);
            return Color::rgba(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a));
        }
        prev = stop;
    }
    prev.color
}

fn edges(path: BezPath, scale: f64) -> Vec<(Point, Point)> {
    let mut edges = vec![];
    let mut first = Point::ORIGIN;
    let mut last = first;
    let mut line = |a: Point, b: Point| {
        if a.y != b.y {
            edges.push((a, b));
        }
    };
    kurbo::flatten(kurbo::Affine::scale(scale) * path, 0.15, |el| match el {
        PathEl::MoveTo(p) => {
            line(last, first);
            first = p;
            last = p;
        }
        PathEl::LineTo(p) => {
            line(last, p);
            last = p;
        }
        PathEl::ClosePath => {
            line(last, first);
            last = first;
        }
        _ => unreachable!("curves have been flattened"),
    });
    line(last, first);
    edges
}

// Integrate exact horizontal spans at four vertical sample points per pixel.
// Separate moves implicitly close the previous fill contour. Stroke outlines
// have already been expanded by kurbo, including caps, joins and dash phase.
fn rasterize(
    path: BezPath,
    rule: FillRule,
    brush: &Brush,
    scale: f64,
    width: u32,
    height: u32,
) -> RenderCommand {
    let pixels = path
        .bounding_box()
        .scale_from_origin(scale)
        .expand()
        .intersect(Rect::new(0., 0., width.into(), height.into()));
    let w = pixels.width() as u32;
    let h = pixels.height() as u32;
    let mut bytes = vec![0; ImageData::byte_len(w, h).expect("validated frame extent")];
    if w > 0 && h > 0 {
        let edges = edges(path, scale);
        let mut events = Vec::with_capacity(edges.len());
        let mut coverage = vec![0.; w as usize];
        for row in 0..h as usize {
            let y = pixels.y0 + row as f64;
            coverage.fill(0.);
            for sub in 0..4 {
                let mid = y + (sub as f64 + 0.5) * 0.25;
                events.clear();
                for &(a, b) in &edges {
                    if (a.y <= mid) == (b.y <= mid) {
                        continue;
                    }
                    let x = a.x + (b.x - a.x) * (mid - a.y) / (b.y - a.y) - pixels.x0;
                    events.push((x.clamp(0., w as f64), if a.y < b.y { 1 } else { -1 }));
                }
                events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0i32;
                let mut left = 0.0;
                for &(x, delta) in &events {
                    let inside = match rule {
                        FillRule::NonZero => winding != 0,
                        FillRule::EvenOdd => winding % 2 != 0,
                    };
                    if inside && left < x {
                        for (col, pixel) in coverage
                            .iter_mut()
                            .enumerate()
                            .take(x.ceil() as usize)
                            .skip(left as usize)
                        {
                            let start = col as f64;
                            *pixel += (x.min(start + 1.) - left.max(start)) * 0.25;
                        }
                    }
                    left = x;
                    winding += delta;
                }
            }
            for (col, &amount) in coverage.iter().enumerate() {
                if amount == 0. {
                    continue;
                }
                let c = sample(
                    brush,
                    Point::new((pixels.x0 + col as f64 + 0.5) / scale, (y + 0.5) / scale),
                );
                let i = (row * w as usize + col) * 4;
                bytes[i..i + 4].copy_from_slice(&[
                    c.r,
                    c.g,
                    c.b,
                    (c.a as f64 * amount).round() as u8,
                ]);
            }
        }
    }
    RenderCommand::DrawImage {
        rect: pixels.scale_from_origin(1. / scale),
        image: ImageData::from_rgba(w, h, bytes),
    }
}

impl RenderCommand {
    /// Lower complex vector commands for backends without native path/gradient support.
    /// Returns None for commands that can be submitted directly.
    pub fn raster_fallback(&self, width: u32, height: u32, scale: f64) -> Option<Self> {
        let tolerance = 0.15 / scale;
        let rule = FillRule::NonZero;
        let (path, brush, rule) = match self {
            Self::FillPath { path, brush } => (geometry(path), brush, path.fill_rule),
            Self::StrokePath { path, brush, style } => {
                (outline(geometry(path), style, tolerance), brush, rule)
            }
            Self::FillRect { rect, brush } if !matches!(brush, Brush::Solid(_)) => {
                (rect.to_path(tolerance), brush, rule)
            }
            Self::FillRoundedRect { rect, brush } if !matches!(brush, Brush::Solid(_)) => {
                (rect.to_path(tolerance), brush, rule)
            }
            Self::StrokeRect { rect, brush, width } if !matches!(brush, Brush::Solid(_)) => {
                let center = rect.inset(-width * 0.5);
                (
                    outline(
                        center.to_path(tolerance),
                        &StrokeStyle::solid(*width),
                        tolerance,
                    ),
                    brush,
                    rule,
                )
            }
            Self::StrokeRoundedRect { rect, brush, width } if !matches!(brush, Brush::Solid(_)) => {
                let center = rect
                    .rect()
                    .inset(-width * 0.5)
                    .to_rounded_rect((rect.radii().top_left - width * 0.5).max(0.));
                (
                    outline(
                        center.to_path(tolerance),
                        &StrokeStyle::solid(*width),
                        tolerance,
                    ),
                    brush,
                    rule,
                )
            }
            _ => return None,
        };
        Some(rasterize(path, rule, brush, scale, width, height))
    }
}

#[test]
fn fallback_preserves_holes_gradients_dashes_and_bounds() {
    use crate::color::GradientStop;
    let path = PathGeometry::new()
        .move_to(Point::new(1., 1.))
        .line_to(Point::new(19., 1.))
        .line_to(Point::new(19., 19.))
        .line_to(Point::new(1., 19.))
        .close()
        .move_to(Point::new(6., 6.))
        .line_to(Point::new(14., 6.))
        .line_to(Point::new(14., 14.))
        .line_to(Point::new(6., 14.))
        .close()
        .fill_rule(FillRule::EvenOdd);
    let brush = Brush::linear(
        Point::new(1., 1.),
        Point::new(19., 1.),
        vec![
            GradientStop::new(0., Color::BLACK),
            GradientStop::new(1., Color::WHITE),
        ],
    );
    let cmd = RenderCommand::FillPath { path, brush };
    let RenderCommand::DrawImage { image, rect } = cmd.raster_fallback(24, 24, 1.).unwrap() else {
        unreachable!()
    };
    assert_eq!(rect, Rect::new(1., 1., 19., 19.));
    assert_eq!(image.rgba[(9 * 18 + 9) * 4 + 3], 0);
    assert!(image.rgba[4] < image.rgba[16 * 4]);
    let path = PathGeometry::new()
        .move_to(Point::new(0., 1.))
        .line_to(Point::new(10., 1.));
    let cmd = RenderCommand::StrokePath {
        path,
        brush: Color::WHITE.into(),
        style: StrokeStyle::dashed(2., vec![2., 2.]),
    };
    let RenderCommand::DrawImage { image, .. } = cmd.raster_fallback(10, 2, 1.).unwrap() else {
        unreachable!()
    };
    assert_eq!((image.rgba[3], image.rgba[11]), (255, 0));
}
