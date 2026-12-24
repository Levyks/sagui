//! Native Win32 GDI/GDI+ `sagui` renderer backend powered by `tiny-gdi`.
//!
//! Uses Win32 GDI+ for antialiased shapes/rounded rects and native Win32 ClearType
//! (`DrawTextW` / `GetTextExtentPoint32W`) for text — zero software font rasterizer
//! overhead and ultra-low RAM usage on Windows.

use sagui_core::color::Color;
use sagui_core::geometry::{Rect, Size};
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use tiny_gdi::{GdiCanvas, GdiTextMeasurer as NativeTextMeasurer, RectF, Rgba};

#[inline]
fn to_rgba(c: Color) -> Rgba {
    Rgba::new(c.r, c.g, c.b, c.a)
}

/// Win32 `lfWeight` for each sagui weight.
fn lf_weight(weight: FontWeight) -> u16 {
    match weight {
        FontWeight::Normal => 400,
        FontWeight::Semibold => 600,
        FontWeight::Bold => 700,
    }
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
        let family = match &font.family {
            FontFamily::System => self.default_family.as_str(),
            FontFamily::Monospace => "Consolas",
            FontFamily::Named(n) => n.as_ref(),
        };
        let sz = m.measure_text_styled(text, font_size as f32, family, lf_weight(font.weight));
        Size::new(sz.width as f64, sz.height as f64)
    }
}

/// `sagui` renderer backed by an offscreen `tiny-gdi` DIBSection + GDI+ canvas.
pub struct GdiRenderer {
    canvas: Option<GdiCanvas>,
    frame_ready: bool,
    dpi_scale: f32,
    default_family: String,
    last_dirty_px: Option<(i32, i32, i32, i32)>,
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
            last_dirty_px: None,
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
        if let Some(canvas) = &mut self.canvas {
            canvas.present_to_hwnd(hwnd, self.last_dirty_px)
        } else {
            false
        }
    }

    /// Raw 32bpp BGRA pixel slice of the backing DIBSection (useful for tests/snapshots).
    pub fn pixels_bgra(&self) -> &[u8] {
        self.canvas
            .as_ref()
            .map(GdiCanvas::pixels_bgra)
            .unwrap_or(&[])
    }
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
        dirty: Option<Rect>,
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

        if !reallocated
            && !dpi_changed
            && let Some(dirty_rect) = dirty
        {
            let x0 = (dirty_rect.x0 as f32 * scale).floor() as i32;
            let y0 = (dirty_rect.y0 as f32 * scale).floor() as i32;
            let x1 = (dirty_rect.x1 as f32 * scale).ceil() as i32;
            let y1 = (dirty_rect.y1 as f32 * scale).ceil() as i32;
            self.last_dirty_px = Some((
                x0,
                y0,
                x1.saturating_sub(x0).max(0),
                y1.saturating_sub(y0).max(0),
            ));
            canvas.push_clip(to_rect_f(dirty_rect));
            canvas.clear(to_rgba(clear));
            return;
        }

        self.last_dirty_px = None;
        canvas.clear(to_rgba(clear));
    }

    fn replay(&mut self, list: &RenderList) {
        if !self.frame_ready {
            return;
        }
        let Some(canvas) = &mut self.canvas else {
            return;
        };
        for cmd in list.commands() {
            let lowered =
                cmd.raster_fallback(canvas.width(), canvas.height(), f64::from(self.dpi_scale));
            let cmd = lowered.as_ref().unwrap_or(cmd);
            match cmd {
                RenderCommand::FillRect { rect, brush } => {
                    let color = brush.primary_color();
                    canvas.fill_rect(to_rect_f(*rect), to_rgba(color));
                }
                RenderCommand::FillRoundedRect { rect, brush } => {
                    let color = brush.primary_color();
                    let radius = rect.radii().top_left as f32;
                    canvas.fill_rounded_rect(to_rect_f(rect.rect()), radius, to_rgba(color));
                }
                RenderCommand::StrokeRect { rect, brush, width } => {
                    let color = brush.primary_color();
                    canvas.stroke_rect(to_rect_f(*rect), to_rgba(color), *width as f32);
                }
                RenderCommand::StrokeRoundedRect { rect, brush, width } => {
                    let color = brush.primary_color();
                    let radius = rect.radii().top_left as f32;
                    canvas.stroke_rounded_rect(
                        to_rect_f(rect.rect()),
                        radius,
                        to_rgba(color),
                        *width as f32,
                    );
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
                RenderCommand::FillPath { .. } | RenderCommand::StrokePath { .. } => {
                    unreachable!("vector fallback must lower path commands")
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
                    let family = match &font.family {
                        FontFamily::System => self.default_family.as_str(),
                        FontFamily::Monospace => "Consolas",
                        FontFamily::Named(n) => n.as_ref(),
                    };
                    canvas.draw_text_styled(
                        text,
                        origin.x as f32,
                        origin.y as f32,
                        *font_size as f32,
                        family,
                        lf_weight(font.weight),
                        to_rgba(*color),
                    );
                }
                RenderCommand::PushClip(rect) => {
                    canvas.push_clip(to_rect_f(*rect));
                }
                RenderCommand::PopClip => {
                    canvas.pop_clip();
                }
            }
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

    fn end_frame(&mut self) {
        if let Some(canvas) = &mut self.canvas {
            canvas.reset_clip();
            canvas.flush();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use sagui_core::geometry::{Point, RoundedRect};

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
            Some(Rect::new(0.0, 0.0, 50.0, 50.0)),
        );
        renderer.replay(&list);
        renderer.end_frame();
        assert_eq!(renderer.last_dirty_px, Some((0, 0, 50, 50)));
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
