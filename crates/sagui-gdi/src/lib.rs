//! Native Win32 GDI/GDI+ `sagui` renderer backend powered by `tiny-gdi`.
//!
//! Uses Win32 GDI+ for antialiased shapes/rounded rects and native Win32 ClearType
//! (`ExtTextOutW` / `GetTextExtentPoint32W`) for text — zero software font rasterizer
//! overhead and ultra-low RAM usage on Windows.

use sagui_core::color::{Brush, Color, GradientStop, StrokeLineCap, StrokeLineJoin};
use sagui_core::geometry::{Point, Rect, Size};
use sagui_core::render::{
    Damage, FillRule, PathGeometry, PathOp, RenderCommand, RenderList, Renderer, TextMeasurer,
};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use std::sync::Arc;
use tiny_gdi::{
    GdiCanvas, GdiTextMeasurer as NativeTextMeasurer, ITALIC, LineCap, LineJoin, Paint, PathSeg,
    RectF, Rgba, Shape, Stroke,
};

#[inline]
fn to_rgba(c: Color) -> Rgba {
    Rgba::new(c.r, c.g, c.b, c.a)
}

/// Win32 `lfWeight` for each sagui weight.
fn lf_weight(weight: FontWeight) -> u16 {
    weight.value()
}

/// Makes the TTF or OTF file in `bytes` a face of the family `name`, for this
/// process only. Any number of faces can share a name. `false` for a file GDI
/// cannot use.
///
/// GDI draws a variable font at its default weight and thickens it for Bold.
pub fn register_font(name: &str, bytes: &[u8]) -> bool {
    // GDI cuts a family name off at 31 UTF-16 units.
    let mut units = 0;
    let short: String = name
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 31
        })
        .collect();
    sagui_core::fonts::renamed(bytes, &short)
        .is_some_and(|file| tiny_gdi::add_memory_font(name, &file))
}

/// The family name GDI is asked for. `mono` keeps the name an application
/// chose for monospace text while it is used.
#[inline(never)]
fn family_of<'a>(
    family: &'a FontFamily,
    default: &'a str,
    mono: &'a mut Option<Arc<str>>,
) -> &'a str {
    match family {
        FontFamily::System => default,
        FontFamily::Monospace => {
            *mono = sagui_core::fonts::mono_family();
            mono.as_deref().unwrap_or("Consolas")
        }
        FontFamily::Named(name) => name.as_ref(),
    }
}

/// The weight as `tiny-gdi` takes it, which carries italic too.
fn gdi_style(font: &FontSpec) -> u16 {
    lf_weight(font.weight) | if font.italic { ITALIC } else { 0 }
}

#[inline]
fn to_rect_f(r: Rect) -> RectF {
    RectF::new(
        r.x0 as f32,
        r.y0 as f32,
        r.width() as f32,
        r.height() as f32,
    )
}

/// `sagui_core::render::TextMeasurer` backed by Win32 `GetTextExtentPoint32W`.
pub struct GdiTextMeasurer {
    inner: Option<NativeTextMeasurer>,
    default_family: String,
}

impl Default for GdiTextMeasurer {
    fn default() -> Self {
        Self::new()
    }
}

impl GdiTextMeasurer {
    pub fn new() -> Self {
        Self {
            inner: NativeTextMeasurer::new().ok(),
            default_family: "Segoe UI".to_owned(),
        }
    }

    pub fn with_family(family: Option<&str>) -> Self {
        Self {
            inner: match family {
                Some(f) => NativeTextMeasurer::with_family(f).ok(),
                None => NativeTextMeasurer::new().ok(),
            },
            default_family: family.unwrap_or("Segoe UI").to_owned(),
        }
    }
}

impl TextMeasurer for GdiTextMeasurer {
    fn set_dpi_scale(&mut self, dpi_scale: f64) {
        if let Some(m) = &self.inner {
            m.set_dpi_scale(dpi_scale as f32);
        }
    }

    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        if let Some(m) = &self.inner {
            let sz = m.measure_text(text, font_size as f32);
            Size::new(sz.width as f64, sz.height as f64)
        } else {
            let char_count = text.chars().count() as f64;
            Size::new(char_count * font_size * 0.56, font_size * 1.25)
        }
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        let Some(m) = &self.inner else {
            let per_char = if font.family == FontFamily::Monospace {
                0.6
            } else {
                0.56
            };
            return Size::new(
                text.chars().count() as f64 * font_size * per_char,
                font_size * 1.25,
            );
        };
        m.set_text_spacing(font.spacing, font.tabular);
        let sz = m.measure_text_styled(
            text,
            font_size as f32,
            family_of(&font.family, &self.default_family, &mut None),
            gdi_style(font),
        );
        m.set_text_spacing(0, false);
        Size::new(sz.width as f64, sz.height as f64)
    }

    fn baseline(&self, font_size: f64, font: &FontSpec) -> Option<f64> {
        let m = self.inner.as_ref()?;
        let mut mono = None;
        let family = family_of(&font.family, &self.default_family, &mut mono);
        m.baseline(font_size as f32, family, gdi_style(font))
            .map(f64::from)
    }
}

/// `sagui` renderer backed by an offscreen `tiny-gdi` DIBSection + GDI+ canvas.
pub struct GdiRenderer {
    canvas: Option<GdiCanvas>,
    frame_ready: bool,
    dpi_scale: f32,
    default_family: String,
    /// The parts of a frame that redraws no more, what they are cleared to,
    /// and whether something was drawn into them.
    parts: Option<(Damage, Rgba, bool)>,
}

impl Default for GdiRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl GdiRenderer {
    pub fn new() -> Self {
        Self::with_default_family(None)
    }

    pub fn with_default_family(family: Option<String>) -> Self {
        Self {
            canvas: None,
            frame_ready: false,
            dpi_scale: 1.0,
            default_family: family.unwrap_or_else(|| "Segoe UI".to_owned()),
            parts: None,
        }
    }

    pub fn text_measurer(&self) -> GdiTextMeasurer {
        GdiTextMeasurer::with_family(Some(&self.default_family))
    }

    /// Blits the rendered frame (or just the dirty region from the last frame) to a Win32 `HWND`.
    pub fn present_to_hwnd(&mut self, hwnd: isize) -> bool {
        if !self.frame_ready {
            return false;
        }
        let Some(canvas) = &mut self.canvas else {
            return false;
        };
        let Some((parts, ..)) = self.parts else {
            return canvas.present_to_hwnd(hwnd, None);
        };
        let px = |v: f64| (v * f64::from(self.dpi_scale)).round() as i32;
        parts.rects().iter().all(|r| {
            let (x, y) = (px(r.x0), px(r.y0));
            canvas.present_to_hwnd(hwnd, Some((x, y, px(r.x1) - x, px(r.y1) - y)))
        })
    }

    /// Raw 32bpp BGRA pixel slice of the backing DIBSection (useful for tests/snapshots).
    pub fn pixels_bgra(&self) -> &[u8] {
        self.canvas
            .as_ref()
            .map(GdiCanvas::pixels_bgra)
            .unwrap_or(&[])
    }
}

/// Hands `brush` to `draw` as the canvas takes it.
#[inline(never)]
fn with_paint(brush: &Brush, draw: &mut dyn FnMut(&Paint<'_>)) {
    let convert = |stops: &[GradientStop]| -> Vec<(f32, Rgba)> {
        stops.iter().map(|s| (s.offset, to_rgba(s.color))).collect()
    };
    let at = |p: Point| (p.x as f32, p.y as f32);
    // handles every Brush
    match brush {
        Brush::Solid(color) => draw(&Paint::Solid(to_rgba(*color))),
        Brush::LinearGradient(g) => draw(&Paint::Linear {
            from: at(g.start),
            to: at(g.end),
            stops: &convert(&g.stops),
        }),
        Brush::RadialGradient(g) => draw(&Paint::Radial {
            center: at(g.center),
            radius: g.radius as f32,
            stops: &convert(&g.stops),
        }),
        _ => {
            debug_assert!(false, "a new Brush is not handled here");
            draw(&Paint::Solid(to_rgba(brush.primary_color())))
        }
    }
}

/// A rectangle which the canvas cannot take with a plain color.
#[inline(never)]
fn fill_rect(canvas: &mut GdiCanvas, rect: Rect, radius: f64, brush: &Brush) {
    let shape = Shape::Rect {
        rect: to_rect_f(rect),
        radius: radius as f32,
    };
    with_paint(brush, &mut |paint| canvas.fill_shape(&shape, paint));
}

/// The same, for a border of `width` inside `rect`.
#[inline(never)]
fn stroke_rect(canvas: &mut GdiCanvas, rect: Rect, radius: f64, brush: &Brush, width: f64) {
    let shape = Shape::Rect {
        rect: to_rect_f(rect.inset(-width * 0.5)),
        radius: (radius - width * 0.5).max(0.0) as f32,
    };
    let stroke = Stroke {
        width: width as f32,
        cap: LineCap::Flat,
        join: LineJoin::Miter,
        dashes: &[],
    };
    with_paint(brush, &mut |paint| {
        canvas.stroke_shape(&shape, paint, &stroke)
    });
}

/// `path` with every contour begun by a `Move`, without points which are not
/// finite. With `dots`, a contour of a single point gets a tiny line, so that
/// round caps show it.
///
/// GDI+ begins the dashes of a closed figure some way along it, so with
/// `dashed`, half the stroke width, `Close` becomes a line back to the start and
/// that far again along the first segment, which joins the dash running through.
fn segments(path: &PathGeometry, dots: bool, dashed: Option<f32>) -> Vec<PathSeg> {
    let mut segs = Vec::with_capacity(path.ops.len() + 1);
    // Where a segment without a MoveTo starts: the origin, or after Close the
    // start of the closed contour.
    let (mut start, mut open, mut empty) = (Point::ORIGIN, false, false);
    // The first segment of the contour.
    let mut first = 0;
    let dot = |segs: &mut Vec<PathSeg>, at: Point| {
        // GDI+ drops a line with no length at all.
        segs.push(PathSeg::Line(at.x as f32 + 0.01, at.y as f32));
    };
    for &op in &path.ops {
        // handles every PathOp
        let (a, b, to) = match op {
            PathOp::MoveTo(p) | PathOp::LineTo(p) => (p, p, p),
            PathOp::QuadTo(c, p) => (c, c, p),
            PathOp::CubicTo(c, d, p) => (c, d, p),
            PathOp::Close => (start, start, start),
            _ => {
                debug_assert!(false, "a new PathOp is not handled here");
                continue;
            }
        };
        if !(a.is_finite() && b.is_finite() && to.is_finite()) {
            continue;
        }
        if let PathOp::MoveTo(_) = op {
            if empty && dots {
                dot(&mut segs, start);
            }
            (start, open, empty) = (to, true, true);
            segs.push(PathSeg::Move(to.x as f32, to.y as f32));
            first = segs.len();
            continue;
        }
        if op == PathOp::Close {
            if open {
                if empty && dots {
                    dot(&mut segs, start);
                }
                let Some(overlap) = dashed else {
                    segs.push(PathSeg::Close);
                    (open, empty) = (false, false);
                    continue;
                };
                let (x, y) = (start.x as f32, start.y as f32);
                let next = match segs.get(first) {
                    Some(&PathSeg::Line(x, y)) => Some((x, y)),
                    Some(&PathSeg::Cubic(p)) => Some((p[0], p[1])),
                    _ => None,
                };
                segs.push(PathSeg::Line(x, y));
                if let Some((nx, ny)) = next {
                    let by = overlap / (nx - x).hypot(ny - y).max(overlap);
                    segs.push(PathSeg::Line(x + (nx - x) * by, y + (ny - y) * by));
                }
                (open, empty) = (false, false);
            }
            continue;
        }
        if !open {
            segs.push(PathSeg::Move(start.x as f32, start.y as f32));
            first = segs.len();
            open = true;
        }
        empty &= a == start && b == start && to == start;
        match op {
            PathOp::QuadTo(..) => {
                // The same curve as a cubic, from wherever the contour is.
                let from = match segs.last() {
                    Some(&PathSeg::Move(x, y) | &PathSeg::Line(x, y)) => (x, y),
                    Some(&PathSeg::Cubic(p)) => (p[4], p[5]),
                    _ => (start.x as f32, start.y as f32),
                };
                let (cx, cy) = (a.x as f32, a.y as f32);
                let (x, y) = (to.x as f32, to.y as f32);
                let near = |from: f32, c: f32| from + (c - from) * (2.0 / 3.0);
                segs.push(PathSeg::Cubic([
                    near(from.0, cx),
                    near(from.1, cy),
                    near(x, cx),
                    near(y, cy),
                    x,
                    y,
                ]));
            }
            PathOp::CubicTo(..) => segs.push(PathSeg::Cubic(
                [a.x, a.y, b.x, b.y, to.x, to.y].map(|v| v as f32),
            )),
            _ => segs.push(PathSeg::Line(to.x as f32, to.y as f32)),
        }
    }
    if empty && dots {
        dot(&mut segs, start);
    }
    segs
}

impl Renderer for GdiRenderer {
    fn begin_frame(&mut self, width: u32, height: u32, dpi_scale: f64, clear: Color) {
        self.begin_frame_dirty(width, height, dpi_scale, clear, None);
    }

    fn begin_frame_dirty(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        clear: Color,
        dirty: Option<Damage>,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        let scale = dpi_scale.max(0.5) as f32;
        self.frame_ready = false;

        let reallocated = match &mut self.canvas {
            Some(c) => match c.resize(w, h, scale) {
                Ok(changed) => changed,
                Err(_) => return,
            },
            None => {
                self.canvas = GdiCanvas::new(w, h, scale).ok();
                true
            }
        };

        let Some(canvas) = &mut self.canvas else {
            return;
        };
        let dpi_changed = self.dpi_scale != scale;
        self.frame_ready = true;
        self.dpi_scale = scale;
        canvas.reset_clip();
        self.parts = dirty
            .filter(|_| !reallocated && !dpi_changed)
            .map(|d| (d.snapped(f64::from(scale)), to_rgba(clear), false));

        let Some((parts, ..)) = self.parts else {
            canvas.clear(to_rgba(clear));
            return;
        };
        for &part in parts.rects() {
            canvas.push_clip(to_rect_f(part));
            canvas.clear(to_rgba(clear));
            canvas.reset_clip();
        }
    }

    fn replay(&mut self, list: &RenderList) {
        if !self.frame_ready {
            return;
        }
        let Some((parts, clear, drawn)) = self.parts else {
            return self.draw(list, None);
        };
        for &part in parts.rects() {
            let Some(canvas) = &mut self.canvas else {
                return;
            };
            canvas.push_clip(to_rect_f(part));
            // Parts which share a pixel do not draw over each other.
            if !drawn {
                canvas.clear(clear);
            }
            self.draw(list, Some(part));
            if let Some(canvas) = &mut self.canvas {
                canvas.reset_clip();
            }
        }
        self.parts = Some((parts, clear, true));
    }

    fn end_frame(&mut self) {
        if let Some(canvas) = &mut self.canvas {
            canvas.reset_clip();
            canvas.flush();
        }
    }

    fn frame_status(&self) -> Result<(), sagui_core::render::FrameError> {
        if self.frame_ready {
            Ok(())
        } else {
            Err(sagui_core::render::FrameError::Retry(
                "GDI canvas resize or allocation",
            ))
        }
    }
}

impl GdiRenderer {
    /// Draws the list inside the clip, or with `part` what can touch it.
    fn draw(&mut self, list: &RenderList, part: Option<Rect>) {
        let Some(canvas) = &mut self.canvas else {
            return;
        };
        for cmd in list.commands() {
            if let Some(part) = part
                && let Some(reach) = cmd.reach()
                && !(part.x0 < reach.x1
                    && part.x1 > reach.x0
                    && part.y0 < reach.y1
                    && part.y1 > reach.y0)
            {
                continue;
            }
            // handles every RenderCommand
            match cmd {
                RenderCommand::FillRect {
                    rect,
                    brush: Brush::Solid(color),
                } => {
                    canvas.fill_rect(to_rect_f(*rect), to_rgba(*color));
                }
                RenderCommand::FillRoundedRect {
                    rect,
                    brush: Brush::Solid(color),
                } => {
                    let radius = rect.radii().top_left as f32;
                    canvas.fill_rounded_rect(to_rect_f(rect.rect()), radius, to_rgba(*color));
                }
                RenderCommand::StrokeRect {
                    rect,
                    brush: Brush::Solid(color),
                    width,
                } => {
                    canvas.stroke_rect(to_rect_f(*rect), to_rgba(*color), *width as f32);
                }
                RenderCommand::StrokeRoundedRect {
                    rect,
                    brush: Brush::Solid(color),
                    width,
                } => {
                    let radius = rect.radii().top_left as f32;
                    canvas.stroke_rounded_rect(
                        to_rect_f(rect.rect()),
                        radius,
                        to_rgba(*color),
                        *width as f32,
                    );
                }
                RenderCommand::FillRect { rect, brush } => {
                    fill_rect(canvas, *rect, 0.0, brush);
                }
                RenderCommand::FillRoundedRect { rect, brush } => {
                    fill_rect(canvas, rect.rect(), rect.radii().top_left, brush);
                }
                RenderCommand::StrokeRect { rect, brush, width } => {
                    stroke_rect(canvas, *rect, 0.0, brush, *width);
                }
                RenderCommand::StrokeRoundedRect { rect, brush, width } => {
                    stroke_rect(canvas, rect.rect(), rect.radii().top_left, brush, *width);
                }
                RenderCommand::FillPath { path, brush } => {
                    let segs = segments(path, false, None);
                    let shape = Shape::Path {
                        segs: &segs,
                        even_odd: path.fill_rule == FillRule::EvenOdd,
                    };
                    with_paint(brush, &mut |paint| canvas.fill_shape(&shape, paint));
                }
                RenderCommand::StrokePath { path, brush, style } => {
                    let segs = segments(
                        path,
                        style.cap == StrokeLineCap::Round,
                        (!style.dash_pattern.is_empty()).then_some(style.width as f32 * 0.5),
                    );
                    let shape = Shape::Path {
                        segs: &segs,
                        even_odd: false,
                    };
                    let dashes: Vec<f32> = style.dash_pattern.iter().map(|d| *d as f32).collect();
                    let stroke = Stroke {
                        width: style.width as f32,
                        cap: match style.cap {
                            StrokeLineCap::Flat => LineCap::Flat,
                            StrokeLineCap::Round => LineCap::Round,
                            StrokeLineCap::Square => LineCap::Square,
                        },
                        join: match style.join {
                            StrokeLineJoin::Miter => LineJoin::Miter,
                            StrokeLineJoin::Round => LineJoin::Round,
                            StrokeLineJoin::Bevel => LineJoin::Bevel,
                        },
                        dashes: &dashes,
                    };
                    with_paint(brush, &mut |paint| {
                        canvas.stroke_shape(&shape, paint, &stroke)
                    });
                }
                RenderCommand::DrawLine {
                    p0,
                    p1,
                    color,
                    width,
                } => {
                    canvas.draw_line(
                        p0.x as f32,
                        p0.y as f32,
                        p1.x as f32,
                        p1.y as f32,
                        to_rgba(*color),
                        *width as f32,
                    );
                }
                RenderCommand::FillCircle {
                    center,
                    radius,
                    color,
                } => {
                    canvas.fill_circle(
                        center.x as f32,
                        center.y as f32,
                        *radius as f32,
                        to_rgba(*color),
                    );
                }
                RenderCommand::StrokeCircle {
                    center,
                    radius,
                    color,
                    width,
                } => {
                    canvas.stroke_circle(
                        center.x as f32,
                        center.y as f32,
                        *radius as f32,
                        to_rgba(*color),
                        *width as f32,
                    );
                }
                RenderCommand::DrawImage { rect, image } => {
                    canvas.draw_image_rgba(
                        to_rect_f(*rect),
                        image.width,
                        image.height,
                        &image.rgba,
                    );
                }
                RenderCommand::DrawText {
                    text,
                    origin,
                    font_size,
                    font,
                    color,
                } => {
                    let mut mono = None;
                    let family = family_of(&font.family, &self.default_family, &mut mono);
                    canvas.set_text_spacing(font.spacing, font.tabular);
                    canvas.draw_text_styled(
                        text,
                        origin.x as f32,
                        origin.y as f32,
                        *font_size as f32,
                        family,
                        gdi_style(font),
                        to_rgba(*color),
                    );
                    canvas.set_text_spacing(0, false);
                }
                RenderCommand::PushClip(rect) => {
                    canvas.push_clip(to_rect_f(*rect));
                }
                RenderCommand::PopClip => {
                    canvas.pop_clip();
                }
                _ => debug_assert!(false, "a new RenderCommand is not handled here"),
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use sagui_core::geometry::RoundedRect;

    /// Rightmost device-pixel column with ink after painting `text` at `dpi`.
    #[cfg(windows)]
    fn ink_right(text: &str, size: f32, family: &str, weight: u16, dpi: f32) -> f64 {
        let mut canvas = GdiCanvas::new(1600, 80, dpi).expect("canvas");
        canvas.clear(Rgba::new(255, 255, 255, 255));
        canvas.draw_text_styled(
            text,
            0.0,
            0.0,
            size,
            family,
            weight,
            Rgba::new(0, 0, 0, 255),
        );
        canvas.flush();
        let (w, h) = (canvas.width() as usize, canvas.height() as usize);
        let px = canvas.pixels_bgra();
        let mut right = 0;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                if px[i] < 160 || px[i + 1] < 160 || px[i + 2] < 160 {
                    right = right.max(x + 1);
                }
            }
        }
        right as f64
    }

    /// Measuring must use the same hinted pixel size GDI paints with: at 125% the
    /// measured advance of a long mixed string lands on the painted ink (old fixed-2x
    /// measuring drifted by several device pixels).
    #[cfg(windows)]
    #[test]
    fn measured_width_matches_painted_ink_at_125_percent() {
        let text = "afds AFDS Wiggly 0123 <soap:Body id='x'> afds afds afds afds afds";
        let dpi = 1.25;
        let mut m = GdiTextMeasurer::with_family(Some("Segoe UI"));
        m.set_dpi_scale(dpi);
        for (family, weight) in [
            (FontFamily::System, FontWeight::Normal),
            (FontFamily::System, FontWeight::Semibold),
            (FontFamily::System, FontWeight::Bold),
            (FontFamily::Monospace, FontWeight::Normal),
            (FontFamily::Monospace, FontWeight::Semibold),
        ] {
            let spec = FontSpec::new(family.clone(), weight);
            let measured = m.measure_text_styled(text, 13.0, &spec).width * dpi;
            let name = if family == FontFamily::Monospace {
                "Consolas"
            } else {
                "Segoe UI"
            };
            let ink = ink_right(text, 13.0, name, lf_weight(weight), dpi as f32);
            assert!(
                (ink - measured).abs() <= 2.0,
                "{spec:?}: ink right {ink}px vs measured {measured}px"
            );
        }
        // Per-char accumulation (MultiLineTextBox caret offsets) equals the run width.
        let per_char: f64 = text
            .chars()
            .map(|c| m.measure_text(&c.to_string(), 13.0).width)
            .sum();
        let whole = m.measure_text(text, 13.0).width;
        assert!((per_char - whole).abs() < 1e-3, "{per_char} vs {whole}");
    }

    #[test]
    fn gdi_renderer_replays_render_list_and_dirty_rect() {
        let mut renderer = GdiRenderer::new();
        let mut list = RenderList::new();
        list.push(RenderCommand::FillRoundedRect {
            rect: RoundedRect::from_rect(Rect::new(10.0, 10.0, 70.0, 40.0), 6.0),
            brush: sagui_core::color::Brush::Solid(Color::rgb(30, 120, 230)),
        });
        list.push(RenderCommand::DrawText {
            text: "GDI".to_string(),
            origin: Point::new(20.0, 18.0),
            font_size: 14.0,
            font: Default::default(),
            color: Color::WHITE,
        });

        renderer.begin_frame(120, 60, 1.0, Color::WHITE);
        renderer.replay(&list);
        renderer.end_frame();
        assert_eq!(renderer.pixels_bgra().len(), 120 * 60 * 4);

        // Partial dirty repaint inside (0, 0, 50, 50)
        renderer.begin_frame_dirty(
            120,
            60,
            1.0,
            Color::WHITE,
            Some(Rect::new(0.0, 0.0, 50.0, 50.0).into()),
        );
        renderer.replay(&list);
        renderer.end_frame();
        let (parts, ..) = renderer.parts.unwrap();
        assert_eq!(parts.rects(), [Rect::new(0.0, 0.0, 50.0, 50.0)]);
    }
}

#[cfg(all(windows, test))]
#[test]
fn rejected_resize_does_not_consume_the_last_frame() {
    use sagui_core::render::{Frame, FrameRenderer};
    let scene = RenderList::new();
    let mut renderer = GdiRenderer::new();
    let good = Frame {
        width: 20,
        height: 20,
        scale: 1.,
        damage: None,
        clear: Color::WHITE,
        list: &scene,
    };
    renderer.render(good).unwrap();
    let pixels = renderer.pixels_bgra().to_vec();
    let invalid = Frame {
        width: 1 << 29,
        ..good
    };
    assert!(matches!(
        renderer.render(invalid),
        Err(sagui_core::render::FrameError::Invalid(_))
    ));
    // The row fits, but the DIB would exceed the DWORD capacity. Tiny-gdi
    // rejects it before any native allocation and preserves the old canvas.
    let oversized = Frame {
        width: 65536,
        height: 65536,
        ..good
    };
    assert!(renderer.render(oversized).is_err());
    assert_eq!(renderer.pixels_bgra(), pixels);
    renderer
        .render(Frame {
            clear: Color::BLACK,
            ..good
        })
        .unwrap();
    assert_ne!(renderer.pixels_bgra(), pixels);
}

/// GDI synthesizes a weight that a family lacks, so Semibold has to ask for the
/// real "... Semibold" face and otherwise use Bold.
#[cfg(all(windows, test))]
#[test]
fn semibold_is_a_real_face_or_bold() {
    let mut m = GdiTextMeasurer::new();
    m.set_dpi_scale(1.);
    let width = |family: FontFamily, weight| {
        m.measure_text_styled(
            "The quick brown fox jumps over 0123456789",
            40.,
            &FontSpec::new(family, weight),
        )
        .width
    };
    let named = |name: &'static str| FontFamily::named(name);
    let semibold = width(FontFamily::System, FontWeight::Semibold);
    // GDI can round the first measurement of a freshly realized font by a
    // pixel; Bold is some 40px wider, so that does not blur the faces.
    let face = width(named("Segoe UI Semibold"), FontWeight::Semibold);
    assert!((semibold - face).abs() <= 1., "{semibold} vs {face}");
    assert!(width(FontFamily::System, FontWeight::Normal) < semibold);
    assert!(semibold < width(FontFamily::System, FontWeight::Bold));
    for family in [FontFamily::Monospace, named("Arial")] {
        assert_eq!(
            width(family.clone(), FontWeight::Semibold),
            width(family.clone(), FontWeight::Bold),
            "{family:?}"
        );
    }
}
