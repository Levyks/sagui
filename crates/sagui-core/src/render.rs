use crate::color::{Brush, Color, StrokeStyle};
mod damage;
mod emoji_presentation;
mod icon;
#[cfg(feature = "swash-text")]
pub mod text_service;
mod vector;
use crate::geometry::{Point, Rect, RoundedRect, Size};
#[cfg(test)]
use crate::style::FontWeight;
use crate::style::{FontFamily, FontSpec, Theme};
use crate::tree::Widget;
pub use damage::Damage;
pub use emoji_presentation::{emoji_sequence, is_emoji_presentation};
pub use icon::Icon;
use std::sync::Arc;

/// Winding rule used when filling vector paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// Vector path segment operation.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum PathOp {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CubicTo(Point, Point, Point),
    Close,
}

/// Vector path geometry with fluent builder, bounding box, and point-in-polygon hit testing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PathGeometry {
    pub ops: Vec<PathOp>,
    pub fill_rule: FillRule,
}

impl PathGeometry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fill_rule(mut self, rule: FillRule) -> Self {
        self.fill_rule = rule;
        self
    }

    pub fn move_to(mut self, p: Point) -> Self {
        self.ops.push(PathOp::MoveTo(p));
        self
    }

    pub fn line_to(mut self, p: Point) -> Self {
        self.ops.push(PathOp::LineTo(p));
        self
    }

    pub fn quad_to(mut self, ctrl: Point, to: Point) -> Self {
        self.ops.push(PathOp::QuadTo(ctrl, to));
        self
    }

    pub fn cubic_to(mut self, c1: Point, c2: Point, to: Point) -> Self {
        self.ops.push(PathOp::CubicTo(c1, c2, to));
        self
    }

    pub fn close(mut self) -> Self {
        self.ops.push(PathOp::Close);
        self
    }

    /// Flattens curves into polyline vertices for bounds, hit-testing, and simple backends.
    pub fn flatten_points(&self) -> Vec<Point> {
        let mut pts = Vec::new();
        let mut cur = Point::ORIGIN;
        let mut start = Point::ORIGIN;
        for &op in &self.ops {
            match op {
                PathOp::MoveTo(p) => {
                    cur = p;
                    start = p;
                    pts.push(p);
                }
                PathOp::LineTo(p) => {
                    cur = p;
                    pts.push(p);
                }
                PathOp::QuadTo(c, to) => {
                    for i in 1..=8 {
                        let t = i as f64 / 8.0;
                        let u = 1.0 - t;
                        let x = u * u * cur.x + 2.0 * u * t * c.x + t * t * to.x;
                        let y = u * u * cur.y + 2.0 * u * t * c.y + t * t * to.y;
                        pts.push(Point::new(x, y));
                    }
                    cur = to;
                }
                PathOp::CubicTo(c1, c2, to) => {
                    for i in 1..=10 {
                        let t = i as f64 / 10.0;
                        let u = 1.0 - t;
                        let x = u * u * u * cur.x
                            + 3.0 * u * u * t * c1.x
                            + 3.0 * u * t * t * c2.x
                            + t * t * t * to.x;
                        let y = u * u * u * cur.y
                            + 3.0 * u * u * t * c1.y
                            + 3.0 * u * t * t * c2.y
                            + t * t * t * to.y;
                        pts.push(Point::new(x, y));
                    }
                    cur = to;
                }
                PathOp::Close => {
                    pts.push(start);
                    cur = start;
                }
            }
        }
        pts
    }

    pub fn bounds(&self) -> Rect {
        let pts = self.flatten_points();
        let Some(first) = pts.first() else {
            return Rect::ZERO;
        };
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
        for p in pts.iter().skip(1) {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        Rect::new(x0, y0, x1, y1)
    }

    /// Even-odd ray-casting point-in-path hit test.
    pub fn contains(&self, p: Point) -> bool {
        let pts = self.flatten_points();
        if pts.len() < 3 {
            return false;
        }
        let mut inside = false;
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let (xi, yi) = (pts[i].x, pts[i].y);
            let (xj, yj) = (pts[j].x, pts[j].y);
            let intersect = ((yi > p.y) != (yj > p.y))
                && (p.x < (xj - xi) * (p.y - yi) / (yj - yi + 1e-12) + xi);
            if intersect {
                inside = !inside;
            }
            j = i;
        }
        inside
    }
}

/// CPU-portable image filter pipeline (equivalent to MewUI's `Rendering/Filters/`).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ImageFilter {
    Blur {
        radius: usize,
    },
    DropShadow {
        dx: i32,
        dy: i32,
        radius: usize,
        color: Color,
    },
    ColorMatrix([f32; 20]),
}

/// Applies an [`ImageFilter`] to an RGBA [`ImageData`] buffer.
pub fn apply_image_filter(src: &ImageData, filter: &ImageFilter) -> ImageData {
    let (w, h) = (src.width as usize, src.height as usize);
    if w == 0 || h == 0 || src.pixels().is_none() {
        return src.clone();
    }
    match filter {
        ImageFilter::Blur { radius } => {
            let r = (*radius).min(16);
            if r == 0 {
                return src.clone();
            }
            let mut tmp = vec![0u8; w * h * 4];
            let mut out = vec![0u8; w * h * 4];
            let win = (2 * r + 1) as u32;
            // Horizontal box blur
            for y in 0..h {
                for x in 0..w {
                    let mut sum = [0u32; 4];
                    for dx in -(r as isize)..=(r as isize) {
                        let sx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                        let i = (y * w + sx) * 4;
                        for (sum, &channel) in sum.iter_mut().zip(&src.rgba[i..i + 4]) {
                            *sum += channel as u32;
                        }
                    }
                    let o = (y * w + x) * 4;
                    for c in 0..4 {
                        tmp[o + c] = (sum[c] / win) as u8;
                    }
                }
            }
            // Vertical box blur
            for y in 0..h {
                for x in 0..w {
                    let mut sum = [0u32; 4];
                    for dy in -(r as isize)..=(r as isize) {
                        let sy = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                        let i = (sy * w + x) * 4;
                        for (sum, &channel) in sum.iter_mut().zip(&tmp[i..i + 4]) {
                            *sum += channel as u32;
                        }
                    }
                    let o = (y * w + x) * 4;
                    for c in 0..4 {
                        out[o + c] = (sum[c] / win) as u8;
                    }
                }
            }
            ImageData::from_rgba(src.width, src.height, out)
        }
        ImageFilter::ColorMatrix(m) => {
            let mut out = vec![0u8; w * h * 4];
            for i in (0..src.rgba.len()).step_by(4) {
                let r = src.rgba[i] as f32 / 255.0;
                let g = src.rgba[i + 1] as f32 / 255.0;
                let b = src.rgba[i + 2] as f32 / 255.0;
                let a = src.rgba[i + 3] as f32 / 255.0;
                for c in 0..4 {
                    let row = c * 5;
                    let v =
                        m[row] * r + m[row + 1] * g + m[row + 2] * b + m[row + 3] * a + m[row + 4];
                    out[i + c] = (v.clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
            ImageData::from_rgba(src.width, src.height, out)
        }
        ImageFilter::DropShadow {
            dx,
            dy,
            radius,
            color,
        } => {
            let mut shadow = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let sx = x as isize - *dx as isize;
                    let sy = y as isize - *dy as isize;
                    if sx >= 0 && sx < w as isize && sy >= 0 && sy < h as isize {
                        let si = (sy as usize * w + sx as usize) * 4;
                        let sa = (src.rgba[si + 3] as u32 * color.a as u32) / 255;
                        let di = (y * w + x) * 4;
                        shadow[di] = color.r;
                        shadow[di + 1] = color.g;
                        shadow[di + 2] = color.b;
                        shadow[di + 3] = sa as u8;
                    }
                }
            }
            let blurred = apply_image_filter(
                &ImageData::from_rgba(src.width, src.height, shadow),
                &ImageFilter::Blur { radius: *radius },
            );
            let mut out = blurred.rgba.to_vec();
            // Alpha-composite source over blurred shadow
            for i in (0..out.len()).step_by(4) {
                let sa = src.rgba[i + 3] as f32 / 255.0;
                let inv = 1.0 - sa;
                out[i] = (src.rgba[i] as f32 * sa + out[i] as f32 * inv).clamp(0.0, 255.0) as u8;
                out[i + 1] =
                    (src.rgba[i + 1] as f32 * sa + out[i + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                out[i + 2] =
                    (src.rgba[i + 2] as f32 * sa + out[i + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                out[i + 3] =
                    ((sa + (out[i + 3] as f32 / 255.0) * inv) * 255.0).clamp(0.0, 255.0) as u8;
            }
            ImageData::from_rgba(src.width, src.height, out)
        }
    }
}

/// Cached offscreen raster bitmap keyed by `(width, height, version)` (equivalent to MewUI's `BitmapCache`).
#[derive(Debug, Default, Clone)]
pub struct BitmapCache {
    cached: Option<(u32, u32, u64, ImageData)>,
}

impl BitmapCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_render(
        &mut self,
        width: u32,
        height: u32,
        version: u64,
        render: impl FnOnce(u32, u32) -> ImageData,
    ) -> ImageData {
        if let Some((w, h, v, ref img)) = self.cached
            && w == width
            && h == height
            && v == version
        {
            return img.clone();
        }
        let img = render(width, height);
        self.cached = Some((width, height, version, img.clone()));
        img
    }

    pub fn invalidate(&mut self) {
        self.cached = None;
    }
}

/// Per-frame draw primitive statistics (equivalent to MewUI's `RenderPrimitiveStats`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderPrimitiveStats {
    pub total_commands: usize,
    pub fill_rects: usize,
    pub stroke_rects: usize,
    pub lines: usize,
    pub circles: usize,
    pub paths: usize,
    pub images: usize,
    pub texts: usize,
    pub clips: usize,
}

impl RenderPrimitiveStats {
    pub(crate) const fn const_empty() -> Self {
        Self {
            total_commands: 0,
            fill_rects: 0,
            stroke_rects: 0,
            lines: 0,
            circles: 0,
            paths: 0,
            images: 0,
            texts: 0,
            clips: 0,
        }
    }
}

/// Straight-alpha RGBA8 bitmap image (`width * height * 4` bytes).
#[derive(Debug, Clone)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl ImageData {
    /// Byte length of tightly packed RGBA8 pixels, if representable by a slice.
    pub fn byte_len(width: u32, height: u32) -> Option<usize> {
        (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)
            .filter(|&len| len <= isize::MAX as usize)
    }

    /// Validate public dimensions even for values constructed via a struct literal.
    pub fn pixels(&self) -> Option<&[u8]> {
        self.rgba.get(..Self::byte_len(self.width, self.height)?)
    }

    pub fn from_rgba(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Self {
        Self {
            width,
            height,
            rgba: rgba.into(),
        }
    }
}

impl PartialEq for ImageData {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && (Arc::ptr_eq(&self.rgba, &other.rgba) || self.rgba == other.rgba)
    }
}

/// Retained immediate-mode draw command recorded per widget and replayed by backends.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RenderCommand {
    PushClip(Rect),
    PopClip,
    FillRect {
        rect: Rect,
        brush: Brush,
    },
    FillRoundedRect {
        rect: RoundedRect,
        brush: Brush,
    },
    StrokeRect {
        rect: Rect,
        brush: Brush,
        width: f64,
    },
    StrokeRoundedRect {
        rect: RoundedRect,
        brush: Brush,
        width: f64,
    },
    DrawLine {
        p0: Point,
        p1: Point,
        color: Color,
        width: f64,
    },
    FillCircle {
        center: Point,
        radius: f64,
        color: Color,
    },
    StrokeCircle {
        center: Point,
        radius: f64,
        color: Color,
        width: f64,
    },
    FillPath {
        path: PathGeometry,
        brush: Brush,
    },
    StrokePath {
        path: PathGeometry,
        brush: Brush,
        style: StrokeStyle,
    },
    DrawImage {
        rect: Rect,
        image: ImageData,
    },
    DrawText {
        text: String,
        origin: Point,
        font_size: f64,
        font: FontSpec,
        color: Color,
    },
}

impl RenderCommand {
    /// The most that drawing this can touch, generously, for a renderer that
    /// redraws part of a frame. `None` for the clips.
    #[doc(hidden)]
    pub fn reach(&self) -> Option<Rect> {
        let circle = |c: Point, r: f64| Rect::new(c.x - r, c.y - r, c.x + r, c.y + r);
        let points = |ops: &[PathOp]| {
            let mut all: Option<Rect> = None;
            let mut add = |p: Point| {
                let p = Rect::from_points(p, p);
                all = Some(all.map_or(p, |all| all.union(p)));
            };
            for op in ops {
                match *op {
                    PathOp::MoveTo(a) | PathOp::LineTo(a) => add(a),
                    PathOp::QuadTo(a, b) => [a, b].into_iter().for_each(&mut add),
                    PathOp::CubicTo(a, b, c) => [a, b, c].into_iter().for_each(&mut add),
                    PathOp::Close => {}
                }
            }
            all.unwrap_or(Rect::ZERO)
        };
        // What is drawn on, and how far past it the drawing can go.
        let (area, by) = match self {
            Self::PushClip(_) | Self::PopClip => return None,
            Self::FillRect { rect, .. } | Self::DrawImage { rect, .. } => (*rect, 1.),
            Self::FillRoundedRect { rect, .. } => (rect.rect(), 1.),
            Self::StrokeRect { rect, width, .. } => (*rect, width + 1.),
            Self::StrokeRoundedRect { rect, width, .. } => (rect.rect(), width + 1.),
            Self::DrawLine { p0, p1, width, .. } => (Rect::from_points(*p0, *p1), width + 1.),
            Self::FillCircle { center, radius, .. } => (circle(*center, *radius), 1.),
            Self::StrokeCircle {
                center,
                radius,
                width,
                ..
            } => (circle(*center, *radius), width + 1.),
            Self::FillPath { path, .. } => (points(&path.ops), 1.),
            // A sharp corner reaches far past its point.
            Self::StrokePath { path, style, .. } => (points(&path.ops), style.width * 10. + 1.),
            Self::DrawText {
                text,
                origin,
                font_size,
                font,
                ..
            } => {
                let size = *font_size;
                let each = size * (2. + f64::from(font.spacing.max(0)) / 1000.);
                let lines = 1 + text.bytes().filter(|&b| b == b'\n').count();
                let area = Rect::new(
                    origin.x - size,
                    origin.y - size,
                    origin.x + (text.len() as f64 + 1.) * each,
                    origin.y + (lines as f64 + 1.) * size * 2.,
                );
                (area, 0.)
            }
        };
        Some(area.inflate(by, by))
    }

    /// Makes the command `alpha` as opaque. Images are left as they are.
    fn fade(&mut self, alpha: f64) {
        let color = |c: &mut Color| c.a = (f64::from(c.a) * alpha.clamp(0.0, 1.0)).round() as u8;
        let brush = |brush: &mut Brush| match brush {
            Brush::Solid(c) => color(c),
            Brush::LinearGradient(g) => g.stops.iter_mut().for_each(|s| color(&mut s.color)),
            Brush::RadialGradient(g) => g.stops.iter_mut().for_each(|s| color(&mut s.color)),
        };
        match self {
            Self::PushClip(_) | Self::PopClip | Self::DrawImage { .. } => {}
            Self::FillRect { brush: b, .. }
            | Self::StrokeRect { brush: b, .. }
            | Self::FillRoundedRect { brush: b, .. }
            | Self::StrokeRoundedRect { brush: b, .. }
            | Self::FillPath { brush: b, .. }
            | Self::StrokePath { brush: b, .. } => brush(b),
            Self::DrawLine { color: c, .. }
            | Self::FillCircle { color: c, .. }
            | Self::StrokeCircle { color: c, .. }
            | Self::DrawText { color: c, .. } => color(c),
        }
    }

    fn shift_down(&mut self, dy: f64) {
        let rect = |r: &mut Rect| {
            r.y0 += dy;
            r.y1 += dy;
        };
        let brush = |brush: &mut Brush| match brush {
            Brush::Solid(_) => {}
            Brush::LinearGradient(g) => {
                g.start.y += dy;
                g.end.y += dy;
            }
            Brush::RadialGradient(g) => g.center.y += dy,
        };
        let path = |path: &mut PathGeometry| {
            for op in &mut path.ops {
                match op {
                    PathOp::MoveTo(a) | PathOp::LineTo(a) => a.y += dy,
                    PathOp::QuadTo(a, b) => {
                        a.y += dy;
                        b.y += dy;
                    }
                    PathOp::CubicTo(a, b, c) => {
                        a.y += dy;
                        b.y += dy;
                        c.y += dy;
                    }
                    PathOp::Close => {}
                }
            }
        };
        match self {
            Self::PopClip => {}
            Self::PushClip(r) | Self::DrawImage { rect: r, .. } => rect(r),
            Self::FillRect { rect: r, brush: b }
            | Self::StrokeRect {
                rect: r, brush: b, ..
            } => {
                rect(r);
                brush(b);
            }
            Self::FillRoundedRect { rect: r, brush: b }
            | Self::StrokeRoundedRect {
                rect: r, brush: b, ..
            } => {
                *r = *r + crate::geometry::Vec2::new(0.0, dy);
                brush(b);
            }
            Self::DrawLine { p0, p1, .. } => {
                p0.y += dy;
                p1.y += dy;
            }
            Self::FillCircle { center, .. } | Self::StrokeCircle { center, .. } => center.y += dy,
            Self::FillPath { path: p, brush: b }
            | Self::StrokePath {
                path: p, brush: b, ..
            } => {
                path(p);
                brush(b);
            }
            Self::DrawText { origin, .. } => origin.y += dy,
        }
    }
}

/// Recorded command stream for a frame or cached visual subtree.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RenderList {
    commands: Vec<RenderCommand>,
}

impl RenderList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    // A call, as a copy at each place that draws would also clean the command up there.
    #[inline(never)]
    pub fn push(&mut self, cmd: RenderCommand) {
        self.commands.push(cmd);
    }

    pub fn commands(&self) -> &[RenderCommand] {
        &self.commands
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn extend_from(&mut self, other: &RenderList) {
        self.commands.extend_from_slice(&other.commands);
    }

    /// Moves every command from index `start` on down by `dy`.
    fn fade(&mut self, start: usize, alpha: f64) {
        for command in self.commands.iter_mut().skip(start) {
            command.fade(alpha);
        }
    }

    fn shift_down(&mut self, start: usize, dy: f64) {
        for command in self.commands.iter_mut().skip(start) {
            command.shift_down(dy);
        }
    }

    /// Computes [`RenderPrimitiveStats`] for diagnostics & DevTools overlays.
    pub fn stats(&self) -> RenderPrimitiveStats {
        let mut s = RenderPrimitiveStats {
            total_commands: self.commands.len(),
            ..Default::default()
        };
        for cmd in &self.commands {
            match cmd {
                RenderCommand::FillRect { .. } | RenderCommand::FillRoundedRect { .. } => {
                    s.fill_rects += 1
                }
                RenderCommand::StrokeRect { .. } | RenderCommand::StrokeRoundedRect { .. } => {
                    s.stroke_rects += 1
                }
                RenderCommand::DrawLine { .. } => s.lines += 1,
                RenderCommand::FillCircle { .. } | RenderCommand::StrokeCircle { .. } => {
                    s.circles += 1
                }
                RenderCommand::FillPath { .. } | RenderCommand::StrokePath { .. } => s.paths += 1,
                RenderCommand::DrawImage { .. } => s.images += 1,
                RenderCommand::DrawText { .. } => s.texts += 1,
                RenderCommand::PushClip(_) => s.clips += 1,
                _ => {}
            }
        }
        s
    }
}

/// Simple text measurement interface used during layout.
pub trait TextMeasurer {
    /// Updates the language used by text engines that support locale-specific measurement.
    fn set_language_tag(&mut self, _language_tag: Option<&str>) {}

    /// Updates the device scale the text will be painted at. Engines with
    /// per-pixel-size hinting (GDI) measure at `font_size * dpi_scale` device pixels
    /// and divide back, so measurement matches what the renderer draws. `UiTree`
    /// forwards its DPI scale here.
    fn set_dpi_scale(&mut self, _dpi_scale: f64) {}

    fn measure_text(&self, text: &str, font_size: f64) -> Size;

    /// Measures `text` drawn with an explicit [`FontSpec`] (matching
    /// [`PaintCx::draw_text_styled`]).
    ///
    /// The default implementation delegates to [`measure_text`](Self::measure_text)
    /// for proportional fonts, approximates [`FontFamily::Monospace`] as a fixed `0.6em`
    /// advance per char, and widens [`FontWeight::Semibold`](crate::style::FontWeight::Semibold) by 3% and
    /// [`FontWeight::Bold`](crate::style::FontWeight::Bold) by 6%; backends with a real font engine override it.
    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        let size = match font.family {
            FontFamily::Monospace => Size::new(
                char_count(text) * font_size * 0.6,
                self.measure_text("Ag", font_size).height,
            ),
            _ => self.measure_text(text, font_size),
        };
        let widen = match font.weight.value() {
            _ if font.family == FontFamily::Monospace => 1.0,
            ..550 => 1.0,
            550..650 => 1.03,
            _ => 1.06,
        };
        let spacing = char_count(text) * font.spacing_at(font_size);
        Size::new(size.width * widen + spacing, size.height)
    }

    /// How far below the top that [`PaintCx::draw_text_styled`] draws at the
    /// baseline of `font` sits, so that runs of different fonts can share one.
    /// `None` when the engine cannot tell, and then nothing is moved.
    fn baseline(&self, _font_size: f64, _font: &FontSpec) -> Option<f64> {
        None
    }
}

impl TextMeasurer for Box<dyn TextMeasurer> {
    fn set_language_tag(&mut self, language_tag: Option<&str>) {
        (**self).set_language_tag(language_tag);
    }

    fn set_dpi_scale(&mut self, dpi_scale: f64) {
        (**self).set_dpi_scale(dpi_scale);
    }

    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        (**self).measure_text(text, font_size)
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        (**self).measure_text_styled(text, font_size, font)
    }

    fn baseline(&self, font_size: f64, font: &FontSpec) -> Option<f64> {
        (**self).baseline(font_size, font)
    }
}

/// One copy of the count, which is long when it is inlined.
#[inline(never)]
fn char_count(text: &str) -> f64 {
    text.chars().count() as f64
}

/// Fast approximate text measurer used as a default when no font engine is plugged in.
#[derive(Debug, Default, Clone, Copy)]
pub struct ApproximateTextMeasurer;

impl TextMeasurer for ApproximateTextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        Size::new(char_count(text) * font_size * 0.56, font_size * 1.25)
    }
}

/// Shared empty diagnostics snapshot used when a `PaintCx` is built outside a tree
/// paint pass (tests, custom tooling).
static DEFAULT_THEME: Theme = Theme::sagui();

static EMPTY_STATS: crate::diagnostics::FramePerformanceStats =
    crate::diagnostics::FramePerformanceStats::const_empty();

/// How far the shadow of [`PaintCx::draw_floating`] reaches past its bounds.
pub const FLOATING_SHADOW: f64 = 6.0;

/// Context passed to widgets during `paint`; records commands into a `RenderList`.
pub struct PaintCx<'a> {
    list: &'a mut RenderList,
    dpi_scale: f64,
    theme: &'a Theme,
    diagnostics: &'a crate::diagnostics::FramePerformanceStats,
    /// The tree's time, or `None` where nothing moves.
    clock: Option<web_time::Duration>,
    /// How soon another frame was asked for.
    moving: Option<web_time::Duration>,
    move_children: Option<MoveChild>,
    /// The tree's, lent for the time of a paint.
    measurer: Option<&'a dyn TextMeasurer>,
}

fn move_and_fade_child(
    out: &mut RenderList,
    start: usize,
    parent: &dyn Widget,
    index: usize,
) -> f64 {
    let alpha = parent.child_paint_alpha(index);
    if alpha < 1.0 {
        out.fade(start, alpha);
    }
    move_child(out, start, parent, index)
}

/// Draws the child at `index`, whose commands start at `start`, as far down as
/// its parent says, and returns that distance.
pub(crate) type MoveChild = fn(&mut RenderList, usize, &dyn Widget, usize) -> f64;

fn move_child(out: &mut RenderList, start: usize, parent: &dyn Widget, index: usize) -> f64 {
    let dy = parent.child_paint_offset(index);
    if dy != 0.0 {
        out.shift_down(start, dy);
    }
    dy
}

impl<'a> PaintCx<'a> {
    pub fn new(list: &'a mut RenderList, dpi_scale: f64) -> Self {
        Self {
            list,
            dpi_scale,
            theme: &DEFAULT_THEME,
            diagnostics: &EMPTY_STATS,
            clock: None,
            moving: None,
            move_children: None,
            measurer: None,
        }
    }

    /// Lends the tree's measurer.
    pub(crate) fn with_measurer(mut self, measurer: &'a dyn TextMeasurer) -> Self {
        self.measurer = Some(measurer);
        self
    }

    /// The size of `text` drawn with [`draw_text_styled`](Self::draw_text_styled),
    /// to centre or right-align it. A context made outside a tree's paint only
    /// estimates.
    ///
    /// ```
    /// # use sagui_core::{color::Color, geometry::Point, render::PaintCx, style::FontSpec};
    /// fn centred(cx: &mut PaintCx<'_>, text: &str, at: Point) {
    ///     let font = FontSpec::default();
    ///     let size = cx.measure_text_styled(text, 13.0, &font);
    ///     let origin = Point::new(at.x - size.width / 2.0, at.y - size.height / 2.0);
    ///     cx.draw_text_styled(text, origin, 13.0, font, Color::BLACK);
    /// }
    /// ```
    pub fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        self.measurer
            .unwrap_or(&ApproximateTextMeasurer)
            .measure_text_styled(text, font_size, font)
    }

    /// The tree's time and whether it lets things move.
    pub(crate) fn with_clock(mut self, now: web_time::Duration, motion: bool) -> Self {
        self.clock = motion.then_some(now);
        self
    }

    /// How soon this paint asked for another frame, if it did.
    pub(crate) fn frame_wait(&self) -> Option<web_time::Duration> {
        self.moving
    }

    /// Asks to be painted again in about `wait`, for a movement too slow to
    /// need every frame, such as a pulse: the window wakes no sooner than the
    /// shortest wait that anything in view asks for. It is `false`, and asks
    /// for nothing, where nothing moves (reduced motion): hold still then.
    /// Movement by [`progress`](Self::progress) is drawn on every frame.
    ///
    /// ```ignore
    /// if cx.repaint_after(Duration::from_millis(50)) {
    ///     let phase = cx.now().as_secs_f64().fract();
    /// }
    /// ```
    pub fn repaint_after(&mut self, wait: web_time::Duration) -> bool {
        if self.clock.is_none() {
            return false;
        }
        self.moving = Some(self.moving.map_or(wait, |other| other.min(wait)));
        true
    }

    /// Says that some children are to be drawn away from where they were laid
    /// out, so that [`Widget::child_paint_offset`](crate::tree::Widget) is asked
    /// for each of them. Holds until the widget is painted again.
    /// Like [`move_children`](Self::move_children) for children that also fade:
    /// each is drawn as strongly as [`Widget::child_paint_alpha`] says.
    #[doc(hidden)]
    pub fn move_and_fade_children(&mut self) {
        self.move_children = Some(move_and_fade_child);
    }

    /// Says that some children are to be drawn away from where they were laid out,
    /// so that [`Widget::child_paint_offset`](crate::tree::Widget)
    /// is asked for each of them. Holds until the widget is painted again.
    pub fn move_children(&mut self) {
        // Handed over as a function, so that a program without such a widget
        // does not carry the code that moves drawing commands.
        self.move_children = Some(move_child);
    }

    pub(crate) fn moves_children(&self) -> Option<MoveChild> {
        self.move_children
    }

    /// The time on the tree's clock. Zero with reduced motion.
    pub fn now(&self) -> web_time::Duration {
        self.clock.unwrap_or_default()
    }

    /// How far a movement that started at `since` and lasts `duration` has got,
    /// from 0 to 1. Below 1 the widget is painted again on the next frame. It is
    /// always 1 with reduced motion. See [`Transition`](crate::animation::Transition).
    pub fn progress(&mut self, since: web_time::Duration, duration: web_time::Duration) -> f64 {
        let Some(now) = self.clock else { return 1.0 };
        let elapsed = now.saturating_sub(since);
        if elapsed >= duration {
            return 1.0;
        }
        self.moving = Some(web_time::Duration::ZERO);
        elapsed.as_secs_f64() / duration.as_secs_f64()
    }

    /// A context which draws into `list` with `theme`, at `dpi_scale` physical pixels per DIP.
    pub fn with_theme(list: &'a mut RenderList, dpi_scale: f64, theme: &'a Theme) -> Self {
        Self {
            list,
            dpi_scale,
            theme,
            diagnostics: &EMPTY_STATS,
            clock: None,
            moving: None,
            move_children: None,
            measurer: None,
        }
    }

    /// Attaches the tree's published frame diagnostics snapshot. The tree sets this
    /// during every paint pass so diagnostics widgets read one coherent completed
    /// frame without touching the reactive graph.
    pub fn with_diagnostics(
        mut self,
        diagnostics: &'a crate::diagnostics::FramePerformanceStats,
    ) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    /// Last fully completed frame's performance snapshot (empty outside tree painting).
    pub fn diagnostics(&self) -> &crate::diagnostics::FramePerformanceStats {
        self.diagnostics
    }

    /// The theme of the widget being painted.
    #[inline]
    pub fn theme(&self) -> &'a Theme {
        self.theme
    }

    #[inline]
    /// Paints what `draw` paints at `alpha` of its strength, for something that comes or
    /// goes. Pictures keep theirs.
    pub fn faded(&mut self, alpha: f64, draw: impl FnOnce(&mut Self)) {
        let start = self.list.commands.len();
        draw(self);
        if alpha < 1.0 {
            self.list.fade(start, alpha);
        }
    }

    pub fn dpi_scale(&self) -> f64 {
        self.dpi_scale
    }

    pub fn fill_rect(&mut self, rect: Rect, brush: impl Into<Brush>) {
        self.list.push(RenderCommand::FillRect {
            rect,
            brush: brush.into(),
        });
    }

    pub fn fill_rounded_rect(&mut self, rect: RoundedRect, brush: impl Into<Brush>) {
        self.list.push(RenderCommand::FillRoundedRect {
            rect,
            brush: brush.into(),
        });
    }

    pub fn stroke_rect(&mut self, rect: Rect, brush: impl Into<Brush>, width: f64) {
        self.list.push(RenderCommand::StrokeRect {
            rect,
            brush: brush.into(),
            width,
        });
    }

    /// The surface of a menu, dropdown, tooltip, toast or dialog: raised fill, faint
    /// outline and a shadow made of offset rounded rectangles, without blur. The
    /// shadow reaches [`FLOATING_SHADOW`] past `bounds`.
    pub fn draw_floating(&mut self, bounds: Rect) {
        self.draw_floating_with(bounds, self.theme.floating.radius);
    }

    /// [`draw_floating`](Self::draw_floating) with corners of `radius`, for a sheet.
    #[doc(hidden)]
    pub fn draw_floating_with(&mut self, bounds: Rect, radius: f32) {
        let c = self.theme.colors;
        // Widest and faintest first. Each layer adds to the ones under it.
        for (spread, drop, share) in [(3.0, 3.0, 5), (1.5, 2.0, 4), (0.5, 1.0, 3)] {
            let shape = Rect::new(
                bounds.x0 - spread,
                bounds.y0 - spread + drop,
                bounds.x1 + spread,
                bounds.y1 + spread + drop,
            );
            let color = c.shadow.with_alpha(c.shadow.a / share / 2);
            self.fill_rounded_rect(
                RoundedRect::from_rect(shape, f64::from(radius) + spread),
                color,
            );
        }
        let shape = RoundedRect::from_rect(bounds, f64::from(radius));
        self.fill_rounded_rect(shape, c.surface_raised);
        self.stroke_rounded_rect(shape, c.hairline, 1.0);
    }

    pub fn stroke_rounded_rect(&mut self, rect: RoundedRect, brush: impl Into<Brush>, width: f64) {
        self.list.push(RenderCommand::StrokeRoundedRect {
            rect,
            brush: brush.into(),
            width,
        });
    }

    pub fn draw_line(&mut self, p0: Point, p1: Point, color: Color, width: f64) {
        self.list.push(RenderCommand::DrawLine {
            p0,
            p1,
            color,
            width,
        });
    }

    pub fn fill_circle(&mut self, center: Point, radius: f64, color: Color) {
        self.list.push(RenderCommand::FillCircle {
            center,
            radius,
            color,
        });
    }

    pub fn stroke_circle(&mut self, center: Point, radius: f64, color: Color, width: f64) {
        self.list.push(RenderCommand::StrokeCircle {
            center,
            radius,
            color,
            width,
        });
    }

    pub fn draw_image(&mut self, rect: Rect, image: ImageData) {
        self.list.push(RenderCommand::DrawImage { rect, image });
    }

    pub fn fill_path(&mut self, path: PathGeometry, brush: impl Into<Brush>) {
        self.list.push(RenderCommand::FillPath {
            path,
            brush: brush.into(),
        });
    }

    pub fn stroke_path(&mut self, path: PathGeometry, brush: impl Into<Brush>, style: StrokeStyle) {
        self.list.push(RenderCommand::StrokePath {
            path,
            brush: brush.into(),
            style,
        });
    }

    pub fn draw_text(
        &mut self,
        text: impl Into<String>,
        origin: Point,
        font_size: f64,
        color: Color,
    ) {
        self.draw_text_styled(text, origin, font_size, FontSpec::default(), color);
    }

    pub fn draw_text_styled(
        &mut self,
        text: impl Into<String>,
        origin: Point,
        font_size: f64,
        font: FontSpec,
        color: Color,
    ) {
        self.list.push(RenderCommand::DrawText {
            text: text.into(),
            origin,
            font_size,
            font,
            color,
        });
    }

    pub fn with_clip(&mut self, rect: Rect, f: impl FnOnce(&mut Self)) {
        self.list.push(RenderCommand::PushClip(rect));
        f(self);
        self.list.push(RenderCommand::PopClip);
    }
}

/// One ordered, complete display list. Extent is physical pixels. All drawing
/// coordinates, clips and optional damage are logical DIPs. Colors and images are
/// straight-alpha sRGBA. Targets may conservatively repaint the entire frame.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub clear: Color,
    /// What changed since the last frame, or `None` for all of it.
    pub damage: Option<Damage>,
    pub list: &'a RenderList,
}

/// Only a successful frame acknowledges damage. On target loss, retry with a full frame.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FrameError {
    Invalid(&'static str),
    Unsupported(&'static str),
    /// The backing surface must be recreated before resubmission.
    TargetLost,
    /// Wait for a visibility change before requesting another redraw.
    Occluded,
    Retry(&'static str),
    Failed(&'static str),
}
impl FrameError {
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Retry(_) | Self::TargetLost)
    }
}
impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, detail) = match self {
            Self::Occluded => return f.write_str("window occluded"),
            Self::TargetLost => return f.write_str("render target lost"),
            Self::Invalid(m) => ("invalid frame", m),
            Self::Unsupported(m) => ("unsupported operation", m),
            Self::Retry(m) => ("transient render failure", m),
            Self::Failed(m) => ("render failure", m),
        };
        write!(f, "{kind}: {detail}")
    }
}
impl std::error::Error for FrameError {}

impl Frame<'_> {
    pub fn validate(&self) -> Result<(), FrameError> {
        if self.width == 0
            || self.height == 0
            || self.width > i32::MAX as u32 / 4
            || self.height > i32::MAX as u32
            || ImageData::byte_len(self.width, self.height).is_none()
        {
            return Err(FrameError::Invalid("extent"));
        }
        if !self.scale.is_finite() || self.scale <= 0. || self.scale > f32::MAX as f64 {
            return Err(FrameError::Invalid("DPI scale"));
        }
        if self
            .width
            .checked_mul(4)
            .and_then(|stride| stride.checked_mul(self.height))
            .is_none()
        {
            return Err(FrameError::Unsupported(
                "frame exceeds 32-bit byte capacity",
            ));
        }
        if self
            .damage
            .is_some_and(|d| !d.rects().iter().all(|r| r.is_finite()))
        {
            return Err(FrameError::Invalid("damage"));
        }
        let mut depth = 0usize;
        for command in self.list.commands() {
            match command {
                RenderCommand::PushClip(rect) => {
                    if !rect.is_finite() {
                        return Err(FrameError::Invalid("clip"));
                    }
                    depth += 1;
                }
                RenderCommand::PopClip => {
                    depth = depth
                        .checked_sub(1)
                        .ok_or(FrameError::Invalid("unmatched PopClip"))?
                }
                RenderCommand::StrokePath { style, .. }
                    if !style.width.is_finite()
                        || style.width < 0.0
                        || style
                            .dash_pattern
                            .iter()
                            .any(|d| !d.is_finite() || *d <= 0.0) =>
                {
                    return Err(FrameError::Invalid("path stroke or dash pattern"));
                }
                RenderCommand::DrawText {
                    font_size, origin, ..
                } if !origin.is_finite() || !font_size.is_finite() || *font_size < 0.0 => {
                    return Err(FrameError::Invalid("text origin or size"));
                }
                RenderCommand::DrawImage { image, .. }
                    if image.pixels().is_none() || image.width > i32::MAX as u32 / 4 =>
                {
                    return Err(FrameError::Invalid("truncated RGBA image"));
                }
                RenderCommand::FillRoundedRect { rect, .. }
                | RenderCommand::StrokeRoundedRect { rect, .. }
                    if rect.radii().as_single_radius().is_none() =>
                {
                    return Err(FrameError::Unsupported("asymmetric corner radii"));
                }
                _ => {}
            }
        }
        if depth != 0 {
            return Err(FrameError::Invalid("unmatched PushClip"));
        }
        Ok(())
    }
}

/// Fallible submission used by hosts and offscreen renderers. Window presenters
/// must additionally report failures after rasterization (for example BitBlt).
pub trait FrameRenderer {
    fn render(&mut self, frame: Frame<'_>) -> Result<(), FrameError>;
}

/// Low-level three-phase interface for recorders and CPU/native drawing contexts.
/// Use [FrameRenderer] for complete validated frames and error reporting.
pub trait Renderer {
    fn begin_frame(&mut self, width: u32, height: u32, dpi_scale: f64, clear: Color);

    /// Optional partial-frame start clipped to `dirty` (in logical DIPs).
    /// Backends that preserve their backbuffer (e.g. `sagui-sw`, `sagui-gdi`) override this to
    /// clear and rasterize only pixels inside its rectangles; swapchain GPU backends default to full frame.
    fn begin_frame_dirty(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        clear: Color,
        _dirty: Option<Damage>,
    ) {
        self.begin_frame(width, height, dpi_scale, clear);
    }

    fn replay(&mut self, list: &RenderList);
    fn end_frame(&mut self);
    /// Backend-specific failures from the last completed frame.
    fn frame_status(&self) -> Result<(), FrameError> {
        Ok(())
    }
}

impl<R: Renderer + ?Sized> FrameRenderer for R {
    fn render(&mut self, frame: Frame<'_>) -> Result<(), FrameError> {
        frame.validate()?;
        self.begin_frame_dirty(
            frame.width,
            frame.height,
            frame.scale,
            frame.clear,
            frame.damage,
        );
        self.replay(frame.list);
        self.end_frame();
        self.frame_status()
    }
}

#[test]
fn malformed_frames_are_rejected_before_drawing() {
    let mut list = RenderList::new();
    let check = |list: &RenderList| {
        Frame {
            width: 1,
            height: 1,
            scale: 1.,
            clear: Color::TRANSPARENT,
            damage: None,
            list,
        }
        .validate()
    };
    list.push(RenderCommand::PopClip);
    assert!(check(&list).is_err());
    list.clear();
    list.push(RenderCommand::PushClip(Rect::ZERO));
    assert!(check(&list).is_err());
    list.push(RenderCommand::PopClip);
    assert!(check(&list).is_ok());
    list.push(RenderCommand::DrawImage {
        rect: Rect::ZERO,
        image: ImageData::from_rgba(3, 3, Vec::<u8>::new()),
    });
    assert!(check(&list).is_err());
}

#[test]
fn approximate_measurer_widens_semibold_less_than_bold() {
    let width = |weight| {
        ApproximateTextMeasurer
            .measure_text_styled("Settings", 10., &FontSpec::new(FontFamily::System, weight))
            .width
    };
    let normal = width(FontWeight::Normal);
    assert!((width(FontWeight::Semibold) - normal * 1.03).abs() < 1e-9);
    assert!((width(FontWeight::Bold) - normal * 1.06).abs() < 1e-9);
}
