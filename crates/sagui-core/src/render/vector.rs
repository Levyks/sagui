//! Coverage fallback for renderers with only solid-color drawing and image support.
//! Retain device-native fast paths for ordinary controls. Complex shapes are lowered
//! to a single tightly cropped RGBA image, so clip order and blending are preserved.
use super::{
    Brush, Color, FillRule, ImageData, PathGeometry, PathOp, Point, Rect, RenderCommand,
    StrokeStyle,
};
use crate::color::{StrokeLineCap, StrokeLineJoin};

/// Largest distance, in device pixels, between a curve and its flattening.
const TOLERANCE: f64 = 0.15;
const MITER_LIMIT: f64 = 4.0;

type Edge = (Point, Point);

/// One contour, already flattened, in device pixels.
struct Polyline {
    pts: Vec<Point>,
    closed: bool,
}

/// Append `p` unless it would make a segment without a direction.
fn push(pts: &mut Vec<Point>, p: Point) {
    if p.x.is_finite() && p.y.is_finite() && pts.last().is_none_or(|&q| (p - q).hypot2() > 1e-12) {
        pts.push(p);
    }
}

fn flatten(path: &PathGeometry, scale: f64) -> Vec<Polyline> {
    let at = |p: Point| Point::new(p.x * scale, p.y * scale);
    let mut out: Vec<Polyline> = Vec::new();
    let mut open = false;
    // Where a segment without a MoveTo starts: the origin, or after Close the
    // start of the closed contour.
    let mut start = Point::ORIGIN;
    for &op in &path.ops {
        match op {
            PathOp::MoveTo(p) => {
                start = at(p);
                out.push(Polyline {
                    pts: Vec::new(),
                    closed: false,
                });
                push(&mut out.last_mut().unwrap().pts, start);
                open = true;
            }
            PathOp::Close => {
                if open && let Some(line) = out.last_mut() {
                    line.closed = true;
                    if line.pts.len() > 1
                        && (line.pts[0] - *line.pts.last().unwrap()).hypot2() < 1e-12
                    {
                        line.pts.pop();
                    }
                }
                open = false;
            }
            _ => {
                if !open {
                    out.push(Polyline {
                        pts: vec![start],
                        closed: false,
                    });
                    open = true;
                }
                let pts = &mut out.last_mut().unwrap().pts;
                let from = pts.last().copied().unwrap_or(start);
                match op {
                    PathOp::LineTo(p) => push(pts, at(p)),
                    PathOp::QuadTo(c, p) => {
                        let (c, p) = (at(c), at(p));
                        curve(pts, from, from.lerp(c, 2. / 3.), p.lerp(c, 2. / 3.), p);
                    }
                    PathOp::CubicTo(c, d, p) => curve(pts, from, at(c), at(d), at(p)),
                    PathOp::MoveTo(_) | PathOp::Close => {}
                }
            }
        }
    }
    out
}

/// Flatten a cubic. The segment count is Wang's bound for [`TOLERANCE`].
fn curve(pts: &mut Vec<Point>, a: Point, b: Point, c: Point, d: Point) {
    let bend = |p: Point, q: Point, r: Point| ((p - q) - (q - r)).hypot();
    let n = (0.75 * bend(a, b, c).max(bend(b, c, d)) / TOLERANCE).sqrt();
    let n = (n.ceil() as usize).clamp(1, 256);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
        push(pts, ab.lerp(bc, t).lerp(bc.lerp(cd, t), t));
    }
}

/// Rectangle with one corner radius, as cubic arcs.
fn rounded(r: Rect, radius: f64) -> PathGeometry {
    let radius = radius.min(r.width() / 2.).min(r.height() / 2.).max(0.);
    // Distance of the control points from the corner itself.
    let k = radius * (1. - 0.552_284_75);
    let p = Point::new;
    PathGeometry::new()
        .move_to(p(r.x0 + radius, r.y0))
        .line_to(p(r.x1 - radius, r.y0))
        .cubic_to(p(r.x1 - k, r.y0), p(r.x1, r.y0 + k), p(r.x1, r.y0 + radius))
        .line_to(p(r.x1, r.y1 - radius))
        .cubic_to(p(r.x1, r.y1 - k), p(r.x1 - k, r.y1), p(r.x1 - radius, r.y1))
        .line_to(p(r.x0 + radius, r.y1))
        .cubic_to(p(r.x0 + k, r.y1), p(r.x0, r.y1 - k), p(r.x0, r.y1 - radius))
        .line_to(p(r.x0, r.y0 + radius))
        .cubic_to(p(r.x0, r.y0 + k), p(r.x0 + k, r.y0), p(r.x0 + radius, r.y0))
        .close()
}

/// Add a polygon's edges. A stroke is the union of many small polygons, so
/// each one is wound the same way and filled with the non-zero rule.
fn polygon(edges: &mut Vec<Edge>, pts: &[Point], reorient: bool) {
    let Some(&last) = pts.last() else {
        return;
    };
    let mut from = last;
    let mut area = 0.;
    for &p in pts {
        area += from.x * p.y - p.x * from.y;
        from = p;
    }
    let flip = reorient && area < 0.;
    from = last;
    for &p in pts {
        edges.push(if flip { (p, from) } else { (from, p) });
        from = p;
    }
}

fn disc(edges: &mut Vec<Edge>, center: Point, radius: f64) {
    let step = 2. * (1. - (TOLERANCE / radius).min(1.)).acos();
    let n = ((std::f64::consts::TAU / step).ceil() as usize).clamp(8, 256);
    let pts: Vec<Point> = (0..n)
        .map(|i| {
            let (sin, cos) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            Point::new(center.x + radius * cos, center.y + radius * sin)
        })
        .collect();
    polygon(edges, &pts, true);
}

/// Cut a contour into its "on" pieces. Lengths alternate on and off, and an
/// odd-length pattern swaps the two on every repeat.
fn dash(line: &Polyline, pattern: &[f64]) -> Vec<Polyline> {
    let mut pieces: Vec<Vec<Point>> = Vec::new();
    let (mut index, mut on, mut left) = (0, true, pattern[0]);
    let Some(&first) = line.pts.first() else {
        return Vec::new();
    };
    let mut piece = vec![first];
    let mut from = first;
    let wrap = line.closed.then_some(first);
    for to in line.pts.iter().skip(1).copied().chain(wrap) {
        let length = (to - from).hypot();
        let mut at = 0.;
        // Bounded so that absurd coordinates cannot stall a frame.
        while length - at > left && pieces.len() < 100_000 {
            at += left;
            let cut = from.lerp(to, at / length);
            if on {
                push(&mut piece, cut);
                pieces.push(std::mem::take(&mut piece));
            } else {
                piece.push(cut);
            }
            index = (index + 1) % pattern.len();
            on = !on;
            left = pattern[index];
        }
        left -= length - at;
        if on {
            push(&mut piece, to);
        }
        from = to;
    }
    let mut closed = false;
    if on && !piece.is_empty() {
        match pieces.first_mut() {
            // The dash running through the start of a closed contour is one.
            Some(head) if line.closed && head[0] == first => {
                piece.extend_from_slice(&head[1..]);
                *head = piece;
            }
            None => {
                closed = line.closed;
                if closed {
                    piece.pop();
                }
                pieces.push(piece);
            }
            _ => pieces.push(piece),
        }
    }
    pieces
        .into_iter()
        .map(|pts| Polyline { pts, closed })
        .collect()
}

/// The area covered by stroking one contour: a quad per segment plus joins and
/// caps. `width` is in device pixels.
fn stroke_line(edges: &mut Vec<Edge>, line: &Polyline, width: f64, style: &StrokeStyle) {
    let (pts, half) = (&line.pts, width / 2.);
    let n = pts.len();
    if n < 2 {
        // A zero-length contour is a dot with round caps and nothing otherwise.
        if n == 1 && style.cap == StrokeLineCap::Round {
            disc(edges, pts[0], half);
        }
        return;
    }
    let segments = if line.closed { n } else { n - 1 };
    let direction = |i: usize| (pts[(i + 1) % n] - pts[i]).normalize();
    for i in 0..segments {
        let (mut a, mut b, d) = (pts[i], pts[(i + 1) % n], direction(i));
        if !line.closed && style.cap == StrokeLineCap::Square {
            if i == 0 {
                a -= d * half;
            }
            if i == segments - 1 {
                b += d * half;
            }
        }
        let side = kurbo::Vec2::new(-d.y, d.x) * half;
        polygon(edges, &[a + side, b + side, b - side, a - side], true);
    }
    if !line.closed && style.cap == StrokeLineCap::Round {
        disc(edges, pts[0], half);
        disc(edges, pts[n - 1], half);
    }
    let joins = if line.closed { 0..n } else { 1..n - 1 };
    for i in joins {
        let (v, before, after) = (pts[i], direction((i + n - 1) % n), direction(i));
        let cos = before.dot(after);
        // Flattened curves meet at tiny angles where a miter is exact enough.
        if style.join == StrokeLineJoin::Round && cos < 0.9 {
            disc(edges, v, half);
            continue;
        }
        let outer = if before.cross(after) > 0. {
            -half
        } else {
            half
        };
        let n0 = kurbo::Vec2::new(-before.y, before.x) * outer;
        let n1 = kurbo::Vec2::new(-after.y, after.x) * outer;
        let miter =
            style.join != StrokeLineJoin::Bevel && 1. + cos >= 2. / (MITER_LIMIT * MITER_LIMIT);
        if miter {
            let tip = v + (n0 + n1) * (1. / (1. + cos));
            polygon(edges, &[v, v + n0, tip, v + n1], true);
        } else {
            polygon(edges, &[v, v + n0, v + n1], true);
        }
    }
}

fn filled(path: &PathGeometry, scale: f64) -> Vec<Edge> {
    let mut edges = Vec::new();
    for line in flatten(path, scale) {
        polygon(&mut edges, &line.pts, false);
    }
    edges
}

fn stroked(path: &PathGeometry, style: &StrokeStyle, scale: f64) -> Vec<Edge> {
    let mut edges = Vec::new();
    let width = style.width * scale;
    if width <= 0. || !width.is_finite() {
        return edges;
    }
    let pattern: Vec<f64> = style
        .dash_pattern
        .iter()
        .map(|d| (d * scale).max(TOLERANCE))
        .collect();
    for line in flatten(path, scale) {
        if pattern.is_empty() {
            stroke_line(&mut edges, &line, width, style);
        } else {
            for piece in dash(&line, &pattern) {
                stroke_line(&mut edges, &piece, width, style);
            }
        }
    }
    edges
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

// Integrate exact horizontal spans at four vertical sample points per pixel.
// Every contour is implicitly closed. Strokes arrive as filled polygons.
fn rasterize(
    mut edges: Vec<Edge>,
    rule: FillRule,
    brush: &Brush,
    scale: f64,
    width: u32,
    height: u32,
) -> RenderCommand {
    let mut bounds: Option<Rect> = None;
    for &(a, b) in &edges {
        let edge = Rect::from_points(a, b);
        bounds = Some(bounds.map_or(edge, |all| all.union(edge)));
    }
    let pixels = bounds.unwrap_or(Rect::ZERO).expand().intersect(Rect::new(
        0.,
        0.,
        width.into(),
        height.into(),
    ));
    let w = pixels.width() as u32;
    let h = pixels.height() as u32;
    let mut bytes = vec![0; ImageData::byte_len(w, h).expect("validated frame extent")];
    if w > 0 && h > 0 {
        edges.retain(|(a, b)| a.y != b.y);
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
                // An insertion sort: edges arrive nearly ordered along the
                // contour, and it costs a fraction of the code of `sort`.
                for i in 1..events.len() {
                    let mut j = i;
                    while j > 0 && events[j - 1].0 > events[j].0 {
                        events.swap(j - 1, j);
                        j -= 1;
                    }
                }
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
        let rule = FillRule::NonZero;
        let solid = |width: &f64| StrokeStyle::solid(*width);
        let (edges, brush, rule) = match self {
            Self::FillPath { path, brush } => (filled(path, scale), brush, path.fill_rule),
            Self::StrokePath { path, brush, style } => (stroked(path, style, scale), brush, rule),
            Self::FillRect { rect, brush } if !matches!(brush, Brush::Solid(_)) => {
                (filled(&rounded(*rect, 0.), scale), brush, rule)
            }
            Self::FillRoundedRect { rect, brush } if !matches!(brush, Brush::Solid(_)) => {
                let path = rounded(rect.rect(), rect.radii().top_left);
                (filled(&path, scale), brush, rule)
            }
            Self::StrokeRect {
                rect,
                brush,
                width: line,
            } if !matches!(brush, Brush::Solid(_)) => {
                let center = rounded(rect.inset(-line * 0.5), 0.);
                (stroked(&center, &solid(line), scale), brush, rule)
            }
            Self::StrokeRoundedRect {
                rect,
                brush,
                width: line,
            } if !matches!(brush, Brush::Solid(_)) => {
                let radius = rect.radii().top_left - line * 0.5;
                let center = rounded(rect.rect().inset(-line * 0.5), radius);
                (stroked(&center, &solid(line), scale), brush, rule)
            }
            _ => return None,
        };
        Some(rasterize(edges, rule, brush, scale, width, height))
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
