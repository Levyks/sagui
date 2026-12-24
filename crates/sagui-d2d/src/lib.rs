//! Native Win32 Direct2D + DirectWrite GPU renderer backend for `sagui`.
//!
//! Uses built-in Windows `d2d1.dll` and `dwrite.dll` for hardware-accelerated
//! antialiased rounded rectangles, clipping, and ClearType text with a tiny binary
//! and low RAM footprint.

#[cfg(windows)]
mod win32 {
    use rustc_hash::FxHashMap;
    use sagui_core::color::{Brush, Color, StrokeLineCap, StrokeLineJoin, StrokeStyle};
    use sagui_core::geometry::{Point, Rect, Size};
    use sagui_core::render::{
        FillRule, FrameError, PathGeometry, PathOp, RenderCommand, RenderList, Renderer,
        TextMeasurer,
    };
    use sagui_core::style::{FontFamily, FontSpec, FontWeight};
    use std::cell::RefCell;
    use windows::Foundation::Numerics::Vector2 as D2D_POINT_2F;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
        D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
        D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_ALTERNATE, D2D1_FILL_MODE_WINDING, D2D1_GRADIENT_STOP,
        D2D1_PIXEL_FORMAT,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_FLAT,
        D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_SQUARE, D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID,
        D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
        D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
        D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_BEVEL, D2D1_LINE_JOIN_MITER_OR_BEVEL,
        D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
        D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
        D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
        D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1CreateFactory,
        ID2D1Brush, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry, ID2D1RenderTarget,
        ID2D1SolidColorBrush, ID2D1StrokeStyle,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_WORD_WRAPPING_NO_WRAP,
        DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    };
    use windows::core::{HSTRING, Interface};

    #[inline]
    fn to_d2d_color(c: Color) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: c.r as f32 / 255.0,
            g: c.g as f32 / 255.0,
            b: c.b as f32 / 255.0,
            a: c.a as f32 / 255.0,
        }
    }

    #[inline]
    fn to_d2d_rect(r: Rect) -> D2D_RECT_F {
        D2D_RECT_F {
            left: r.x0 as f32,
            top: r.y0 as f32,
            right: r.x1 as f32,
            bottom: r.y1 as f32,
        }
    }

    fn create_text_format(
        dwrite: &IDWriteFactory,
        family_name: &str,
        font_size: f32,
        (weight, italic): (FontWeight, bool),
        language_tag: &str,
    ) -> Option<IDWriteTextFormat> {
        let family = HSTRING::from(family_name);
        let locale = HSTRING::from(language_tag);
        // DirectWrite picks Bold itself when a family has no Semibold face.
        // handles every FontWeight
        let weight = match weight {
            FontWeight::Normal => DWRITE_FONT_WEIGHT_NORMAL,
            FontWeight::Semibold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            FontWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
            _ => {
                debug_assert!(false, "a new FontWeight is not handled here");
                DWRITE_FONT_WEIGHT_NORMAL
            }
        };
        let fmt = unsafe {
            dwrite
                .CreateTextFormat(
                    &family,
                    None,
                    weight,
                    // DirectWrite slants a family with no italic face.
                    if italic {
                        DWRITE_FONT_STYLE_ITALIC
                    } else {
                        DWRITE_FONT_STYLE_NORMAL
                    },
                    DWRITE_FONT_STRETCH_NORMAL,
                    font_size.max(1.0),
                    &locale,
                )
                .ok()?
        };
        unsafe {
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        Some(fmt)
    }

    /// Family, size in tenths, weight and italic.
    type FormatKey = (String, u32, (FontWeight, bool));

    /// `sagui_core::render::TextMeasurer` backed by DirectWrite (`IDWriteTextLayout`).
    pub struct D2dTextMeasurer {
        dwrite: Option<IDWriteFactory>,
        default_family: String,
        language_tag: String,
        formats: RefCell<FxHashMap<FormatKey, IDWriteTextFormat>>,
    }

    impl Default for D2dTextMeasurer {
        fn default() -> Self {
            Self::new()
        }
    }

    impl D2dTextMeasurer {
        pub fn new() -> Self {
            Self::with_family(None)
        }

        pub fn with_family(family: Option<&str>) -> Self {
            Self::with_family_and_locale(family, "en-US")
        }

        pub fn with_family_and_locale(family: Option<&str>, language_tag: &str) -> Self {
            let dwrite: Option<IDWriteFactory> =
                unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok() };
            Self {
                dwrite,
                default_family: family.unwrap_or("Segoe UI").to_owned(),
                language_tag: language_tag.to_owned(),
                formats: RefCell::new(FxHashMap::default()),
            }
        }
    }

    impl TextMeasurer for D2dTextMeasurer {
        fn set_language_tag(&mut self, language_tag: Option<&str>) {
            let language_tag = language_tag.unwrap_or("en-US");
            if language_tag != self.language_tag {
                self.language_tag = language_tag.to_owned();
                self.formats.get_mut().clear();
            }
        }

        fn measure_text(&self, text: &str, font_size: f64) -> Size {
            let style = (FontWeight::Normal, false);
            self.measure_with(text, font_size, &self.default_family, style)
        }

        fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
            let family = match &font.family {
                FontFamily::System => self.default_family.as_str(),
                FontFamily::Monospace => "Consolas",
                FontFamily::Named(n) => n.as_ref(),
            };
            self.measure_with(text, font_size, family, (font.weight, font.italic))
        }

        fn baseline(&self, font_size: f64, font: &FontSpec) -> Option<f64> {
            let family = match &font.family {
                FontFamily::System => self.default_family.as_str(),
                FontFamily::Monospace => "Consolas",
                FontFamily::Named(n) => n.as_ref(),
            };
            let dwrite = self.dwrite.as_ref()?;
            let format = create_text_format(
                dwrite,
                family,
                font_size as f32,
                (font.weight, font.italic),
                &self.language_tag,
            )?;
            let wide: Vec<u16> = "Ag".encode_utf16().collect();
            let mut lines = [Default::default()];
            let mut count = 0;
            unsafe {
                let layout = dwrite
                    .CreateTextLayout(&wide, &format, 100_000.0, 100_000.0)
                    .ok()?;
                layout.GetLineMetrics(Some(&mut lines), &mut count).ok()?;
            }
            let line: windows::Win32::Graphics::DirectWrite::DWRITE_LINE_METRICS = lines[0];
            Some(f64::from(line.baseline))
        }
    }

    impl D2dTextMeasurer {
        fn measure_with(
            &self,
            text: &str,
            font_size: f64,
            family: &str,
            style: (FontWeight, bool),
        ) -> Size {
            if text.is_empty() {
                return Size::new(0.0, font_size * 1.3);
            }
            let Some(dwrite) = &self.dwrite else {
                return Size::new(
                    text.chars().count() as f64 * font_size * 0.56,
                    font_size * 1.25,
                );
            };
            let key = (
                family.to_owned(),
                (font_size * 10.0).round().max(10.0) as u32,
                style,
            );
            let fmt = {
                let mut cache = self.formats.borrow_mut();
                if let Some(existing) = cache.get(&key) {
                    existing.clone()
                } else if let Some(created) =
                    create_text_format(dwrite, family, font_size as f32, style, &self.language_tag)
                {
                    if cache.len() >= 128 {
                        cache.clear();
                    }
                    cache.insert(key, created.clone());
                    created
                } else {
                    return Size::new(
                        text.chars().count() as f64 * font_size * 0.56,
                        font_size * 1.25,
                    );
                }
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = unsafe { dwrite.CreateTextLayout(&wide, &fmt, 100_000.0, 100_000.0) };
            if let Ok(layout) = layout {
                let mut metrics = Default::default();
                if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
                    return Size::new(
                        metrics.widthIncludingTrailingWhitespace as f64,
                        (metrics.height as f64).max(font_size * 1.2),
                    );
                }
            }
            Size::new(
                text.chars().count() as f64 * font_size * 0.56,
                font_size * 1.25,
            )
        }
    }

    /// Hardware-accelerated Direct2D + DirectWrite `sagui` renderer targeting an `HWND`.
    pub struct D2dRenderer {
        factory: ID2D1Factory,
        dwrite: IDWriteFactory,
        hwnd: HWND,
        rt: Option<windows::Win32::Graphics::Direct2D::ID2D1RenderTarget>,
        /// The target of a renderer without a window.
        #[cfg(feature = "offscreen")]
        capture: Option<windows::Win32::Graphics::Imaging::IWICBitmap>,
        brush: Option<ID2D1SolidColorBrush>,
        default_family: String,
        language_tag: String,
        formats: FxHashMap<FormatKey, IDWriteTextFormat>,
        width: u32,
        height: u32,
        dpi_scale: f64,
        failure: Option<FrameError>,
    }

    impl D2dRenderer {
        pub fn new(hwnd: isize, width: u32, height: u32) -> Result<Self, String> {
            Self::with_default_family(hwnd, width, height, None)
        }

        pub fn with_default_family(
            hwnd: isize,
            width: u32,
            height: u32,
            family: Option<String>,
        ) -> Result<Self, String> {
            Self::with_default_family_and_locale(hwnd, width, height, family, "en-US")
        }

        pub fn with_default_family_and_locale(
            hwnd: isize,
            width: u32,
            height: u32,
            family: Option<String>,
            language_tag: &str,
        ) -> Result<Self, String> {
            let factory: ID2D1Factory =
                unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

            let mut renderer = Self {
                factory,
                dwrite,
                hwnd: HWND(hwnd as *mut _),
                rt: None,
                #[cfg(feature = "offscreen")]
                capture: None,
                brush: None,
                default_family: family.unwrap_or_else(|| "Segoe UI".to_owned()),
                language_tag: language_tag.to_owned(),
                formats: FxHashMap::default(),
                width: width.max(1),
                height: height.max(1),
                dpi_scale: 1.0,
                failure: None,
            };
            renderer.ensure_target()?;
            Ok(renderer)
        }

        /// A renderer without a window, whose frames [`pixels_bgra`](Self::pixels_bgra)
        /// reads back. Initializes COM on the calling thread if nothing has yet.
        #[cfg(feature = "offscreen")]
        pub fn offscreen(width: u32, height: u32, family: Option<String>) -> Result<Self, String> {
            use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
            // Fails when the thread already has COM in the other mode, which works too.
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            Self::with_default_family(0, width, height, family)
        }

        /// The last frame of an [`offscreen`](Self::offscreen) renderer, 4 bytes
        /// a pixel with premultiplied alpha, rows from the top. Empty for a
        /// renderer which has a window.
        #[cfg(feature = "offscreen")]
        pub fn pixels_bgra(&self) -> Vec<u8> {
            let Some(bitmap) = &self.capture else {
                return Vec::new();
            };
            let mut out = vec![0; self.width as usize * self.height as usize * 4];
            let copied = unsafe { bitmap.CopyPixels(std::ptr::null(), self.width * 4, &mut out) };
            if copied.is_err() {
                out.clear();
            }
            out
        }

        pub fn set_language_tag(&mut self, language_tag: &str) {
            if language_tag != self.language_tag {
                self.language_tag = language_tag.to_owned();
                self.formats.clear();
            }
        }

        #[cfg(test)]
        pub(super) fn release_for_test(&mut self) {
            self.brush = None;
            self.rt = None;
        }

        fn ensure_target(&mut self) -> Result<(), String> {
            if self.rt.is_some() {
                return Ok(());
            }
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0 * self.dpi_scale as f32,
                dpiY: 96.0 * self.dpi_scale as f32,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: self.width.max(1),
                    height: self.height.max(1),
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let window_target =
                || -> Result<windows::Win32::Graphics::Direct2D::ID2D1RenderTarget, String> {
                    let rt = unsafe { self.factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) }
                        .map_err(|e| format!("CreateHwndRenderTarget failed: {e}"))?;
                    Ok(rt.into())
                };
            #[cfg(feature = "offscreen")]
            let rt = if self.hwnd.0.is_null() {
                use windows::Win32::{Graphics::Imaging::*, System::Com::*};
                // The same draw code, into a bitmap which can be read back.
                let imaging: IWICImagingFactory = unsafe {
                    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                }
                .map_err(|e| e.to_string())?;
                let bitmap = unsafe {
                    imaging.CreateBitmap(
                        self.width,
                        self.height,
                        &GUID_WICPixelFormat32bppPBGRA,
                        WICBitmapCacheOnLoad,
                    )
                }
                .map_err(|e| e.to_string())?;
                let mut props = rt_props;
                props.pixelFormat.alphaMode = D2D1_ALPHA_MODE_PREMULTIPLIED;
                let target = unsafe { self.factory.CreateWicBitmapRenderTarget(&bitmap, &props) }
                    .map_err(|e| e.to_string())?;
                self.capture = Some(bitmap);
                target
            } else {
                window_target()?
            };
            #[cfg(not(feature = "offscreen"))]
            let rt = window_target()?;
            unsafe {
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            }
            let brush = unsafe { rt.CreateSolidColorBrush(&to_d2d_color(Color::WHITE), None) }
                .map_err(|e| format!("CreateSolidColorBrush failed: {e}"))?;
            self.rt = Some(rt);
            self.brush = Some(brush);
            Ok(())
        }

        fn get_text_format(
            &mut self,
            family: &str,
            font_size: f32,
            style: (FontWeight, bool),
        ) -> Option<IDWriteTextFormat> {
            let key = (
                family.to_owned(),
                (font_size * 10.0).round().max(10.0) as u32,
                style,
            );
            if let Some(fmt) = self.formats.get(&key) {
                return Some(fmt.clone());
            }
            let created =
                create_text_format(&self.dwrite, family, font_size, style, &self.language_tag)?;
            if self.formats.len() >= 128 {
                self.formats.clear();
            }
            self.formats.insert(key, created.clone());
            Some(created)
        }

        /// The brush to draw `paint` with, or `None` when there is nothing to
        /// see. `solid` is reused for plain colors.
        fn paint(
            &mut self,
            rt: &ID2D1RenderTarget,
            solid: &ID2D1SolidColorBrush,
            paint: &Brush,
        ) -> Option<ID2D1Brush> {
            // handles every Brush
            let stops = match paint {
                Brush::Solid(color) => {
                    if color.a == 0 {
                        return None;
                    }
                    unsafe { solid.SetColor(&to_d2d_color(*color)) };
                    return solid.cast().ok();
                }
                Brush::LinearGradient(g) => &g.stops,
                Brush::RadialGradient(g) => &g.stops,
                _ => {
                    debug_assert!(false, "a new Brush is not handled here");
                    return None;
                }
            };
            if stops.is_empty() {
                return None;
            }
            let stops: Vec<D2D1_GRADIENT_STOP> = stops
                .iter()
                .map(|s| D2D1_GRADIENT_STOP {
                    position: s.offset,
                    color: to_d2d_color(s.color),
                })
                .collect();
            let at = |p: Point| D2D_POINT_2F {
                x: p.x as f32,
                y: p.y as f32,
            };
            let made: windows::core::Result<ID2D1Brush> = unsafe {
                rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                    // handles every Brush
                    .and_then(|stops| match paint {
                        Brush::RadialGradient(g) => rt
                            .CreateRadialGradientBrush(
                                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                                    center: at(g.center),
                                    gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                                    radiusX: g.radius as f32,
                                    radiusY: g.radius as f32,
                                },
                                None,
                                &stops,
                            )?
                            .cast(),
                        Brush::LinearGradient(g) => rt
                            .CreateLinearGradientBrush(
                                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                    startPoint: at(g.start),
                                    endPoint: at(g.end),
                                },
                                None,
                                &stops,
                            )?
                            .cast(),
                        Brush::Solid(_) => solid.cast(),
                        _ => {
                            debug_assert!(false, "a new Brush is not handled here");
                            solid.cast()
                        }
                    })
            };
            if made.is_err() {
                self.failure = Some(FrameError::Retry("Direct2D gradient brush"));
            }
            made.ok()
        }

        /// `path` as Direct2D takes it, without points which are not finite.
        /// With `dots`, a contour of a single point gets a line of no length,
        /// so that round caps show it.
        fn geometry(
            &mut self,
            path: &PathGeometry,
            rule: FillRule,
            dots: bool,
        ) -> Option<ID2D1PathGeometry> {
            let at = |p: Point| D2D_POINT_2F {
                x: p.x as f32,
                y: p.y as f32,
            };
            let made = unsafe {
                self.factory.CreatePathGeometry().and_then(|geometry| {
                    let sink = geometry.Open()?;
                    sink.SetFillMode(if rule == FillRule::EvenOdd {
                        D2D1_FILL_MODE_ALTERNATE
                    } else {
                        D2D1_FILL_MODE_WINDING
                    });
                    // Where a segment without a MoveTo starts: the origin, or
                    // after Close the start of the closed contour.
                    let (mut start, mut open, mut empty) = (Point::ORIGIN, false, false);
                    let begin = |p: Point| sink.BeginFigure(at(p), D2D1_FIGURE_BEGIN_FILLED);
                    let end = |empty: bool, start: Point, how| {
                        if empty && dots {
                            sink.AddLine(at(start));
                        }
                        sink.EndFigure(how);
                    };
                    for &op in &path.ops {
                        let (a, b, to) = match op {
                            PathOp::MoveTo(p) | PathOp::LineTo(p) => (p, p, p),
                            PathOp::QuadTo(c, p) => (c, c, p),
                            PathOp::CubicTo(c, d, p) => (c, d, p),
                            PathOp::Close => (start, start, start),
                        };
                        if !(a.is_finite() && b.is_finite() && to.is_finite()) {
                            continue;
                        }
                        match op {
                            PathOp::MoveTo(_) => {
                                if open {
                                    end(empty, start, D2D1_FIGURE_END_OPEN);
                                }
                                (start, open, empty) = (to, true, true);
                                begin(to);
                                continue;
                            }
                            PathOp::Close => {
                                if open {
                                    end(empty, start, D2D1_FIGURE_END_CLOSED);
                                    open = false;
                                }
                                continue;
                            }
                            _ => {}
                        }
                        if !open {
                            begin(start);
                            open = true;
                        }
                        empty = false;
                        match op {
                            PathOp::QuadTo(..) => {
                                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                                    point1: at(a),
                                    point2: at(to),
                                });
                            }
                            PathOp::CubicTo(..) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: at(a),
                                point2: at(b),
                                point3: at(to),
                            }),
                            _ => sink.AddLine(at(to)),
                        }
                    }
                    if open {
                        end(empty, start, D2D1_FIGURE_END_OPEN);
                    }
                    sink.Close()?;
                    Ok(geometry)
                })
            };
            if made.is_err() {
                self.failure = Some(FrameError::Retry("Direct2D path geometry"));
            }
            made.ok()
        }

        /// Caps, joins and dashes. `None` would be flat caps and miters which
        /// are cut off at the limit instead of beveled.
        fn stroke_style(&self, style: &StrokeStyle) -> Option<ID2D1StrokeStyle> {
            let cap = match style.cap {
                StrokeLineCap::Flat => D2D1_CAP_STYLE_FLAT,
                StrokeLineCap::Round => D2D1_CAP_STYLE_ROUND,
                StrokeLineCap::Square => D2D1_CAP_STYLE_SQUARE,
            };
            // Direct2D counts dashes in stroke widths, and an odd pattern twice
            // over has the meaning of swapping dashes and gaps on every repeat.
            let pattern = &style.dash_pattern;
            let dashes: Vec<f32> = (0..1 + pattern.len() % 2)
                .flat_map(|_| pattern)
                .map(|d| (d.max(0.15 / self.dpi_scale) / style.width) as f32)
                .collect();
            let properties = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: cap,
                endCap: cap,
                dashCap: cap,
                lineJoin: match style.join {
                    StrokeLineJoin::Miter => D2D1_LINE_JOIN_MITER_OR_BEVEL,
                    StrokeLineJoin::Round => D2D1_LINE_JOIN_ROUND,
                    StrokeLineJoin::Bevel => D2D1_LINE_JOIN_BEVEL,
                },
                miterLimit: 4.0,
                dashStyle: if dashes.is_empty() {
                    D2D1_DASH_STYLE_SOLID
                } else {
                    D2D1_DASH_STYLE_CUSTOM
                },
                dashOffset: 0.0,
            };
            let dashes = (!dashes.is_empty()).then_some(dashes.as_slice());
            unsafe { self.factory.CreateStrokeStyle(&properties, dashes).ok() }
        }
    }

    impl Renderer for D2dRenderer {
        fn begin_frame(&mut self, width: u32, height: u32, dpi_scale: f64, clear: Color) {
            self.begin_frame_dirty(width, height, dpi_scale, clear, None);
        }

        fn begin_frame_dirty(
            &mut self,
            width: u32,
            height: u32,
            dpi_scale: f64,
            clear: Color,
            _dirty: Option<Rect>,
        ) {
            let (w, h) = (width.max(1), height.max(1));
            self.dpi_scale = dpi_scale.max(0.5);
            self.failure = None;
            if (self.width, self.height) != (w, h) {
                if let Some(rt) = &self.rt
                    && rt
                        .cast::<ID2D1HwndRenderTarget>()
                        .and_then(|window| unsafe {
                            window.Resize(&D2D_SIZE_U {
                                width: w,
                                height: h,
                            })
                        })
                        .is_err()
                {
                    // Never draw a resized scene into the old, unusable target.
                    self.brush = None;
                    self.rt = None;
                }
                self.width = w;
                self.height = h;
            }
            if self.ensure_target().is_err() {
                self.failure = Some(FrameError::Retry("Direct2D target recreation"));
                return;
            }
            let rt = self.rt.as_ref().unwrap();
            let dpi = 96. * self.dpi_scale as f32;
            unsafe {
                rt.SetDpi(dpi, dpi);
                rt.BeginDraw();
                // The HWND target has no RETAIN_CONTENTS guarantee. Always
                // clear and replay the full scene, including after occlusion.
                rt.Clear(Some(&to_d2d_color(clear)));
            }
        }

        fn replay(&mut self, list: &RenderList) {
            let (Some(rt), Some(brush)) = (self.rt.clone(), self.brush.clone()) else {
                return;
            };
            for cmd in list.commands() {
                // handles every RenderCommand
                match cmd {
                    RenderCommand::PushClip(rect) => unsafe {
                        rt.PushAxisAlignedClip(&to_d2d_rect(*rect), D2D1_ANTIALIAS_MODE_ALIASED);
                    },
                    RenderCommand::PopClip => unsafe {
                        rt.PopAxisAlignedClip();
                    },
                    RenderCommand::FillRect { rect, brush: b } => {
                        let Some(brush) = self.paint(&rt, &brush, b) else {
                            continue;
                        };
                        unsafe {
                            rt.FillRectangle(&to_d2d_rect(*rect), &brush);
                        }
                    }
                    RenderCommand::FillRoundedRect { rect, brush: b } => {
                        let Some(brush) = self.paint(&rt, &brush, b) else {
                            continue;
                        };
                        let rad = rect.radii().top_left as f32;
                        let rr = D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(rect.rect()),
                            radiusX: rad,
                            radiusY: rad,
                        };
                        unsafe {
                            rt.FillRoundedRectangle(&rr, &brush);
                        }
                    }
                    RenderCommand::StrokeRect {
                        rect,
                        brush: b,
                        width,
                    } => {
                        if *width <= 0.0 {
                            continue;
                        }
                        let Some(brush) = self.paint(&rt, &brush, b) else {
                            continue;
                        };
                        let half = *width * 0.5;
                        let inset = rect.inset(-half);
                        unsafe {
                            rt.DrawRectangle(&to_d2d_rect(inset), &brush, *width as f32, None);
                        }
                    }
                    RenderCommand::StrokeRoundedRect {
                        rect,
                        brush: b,
                        width,
                    } => {
                        if *width <= 0.0 {
                            continue;
                        }
                        let Some(brush) = self.paint(&rt, &brush, b) else {
                            continue;
                        };
                        let half = *width * 0.5;
                        let inset = rect.rect().inset(-half);
                        let rad = (rect.radii().top_left - half).max(0.0) as f32;
                        let rr = D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(inset),
                            radiusX: rad,
                            radiusY: rad,
                        };
                        unsafe {
                            rt.DrawRoundedRectangle(&rr, &brush, *width as f32, None);
                        }
                    }
                    RenderCommand::DrawLine {
                        p0,
                        p1,
                        color,
                        width,
                    } => {
                        if color.a == 0 || *width <= 0.0 {
                            continue;
                        }
                        unsafe {
                            brush.SetColor(&to_d2d_color(*color));
                            rt.DrawLine(
                                D2D_POINT_2F {
                                    x: p0.x as f32,
                                    y: p0.y as f32,
                                },
                                D2D_POINT_2F {
                                    x: p1.x as f32,
                                    y: p1.y as f32,
                                },
                                &brush,
                                *width as f32,
                                None,
                            );
                        }
                    }
                    RenderCommand::FillCircle {
                        center,
                        radius,
                        color,
                    } => {
                        if color.a == 0 || *radius <= 0.0 {
                            continue;
                        }
                        let ellipse = D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: center.x as f32,
                                y: center.y as f32,
                            },
                            radiusX: *radius as f32,
                            radiusY: *radius as f32,
                        };
                        unsafe {
                            brush.SetColor(&to_d2d_color(*color));
                            rt.FillEllipse(&ellipse, &brush);
                        }
                    }
                    RenderCommand::StrokeCircle {
                        center,
                        radius,
                        color,
                        width,
                    } => {
                        if color.a == 0 || *radius <= 0.0 || *width <= 0.0 {
                            continue;
                        }
                        let ellipse = D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: center.x as f32,
                                y: center.y as f32,
                            },
                            radiusX: *radius as f32,
                            radiusY: *radius as f32,
                        };
                        unsafe {
                            brush.SetColor(&to_d2d_color(*color));
                            rt.DrawEllipse(&ellipse, &brush, *width as f32, None);
                        }
                    }
                    RenderCommand::FillPath { path, brush: b } => {
                        let Some(brush) = self.paint(&rt, &brush, b) else {
                            continue;
                        };
                        let Some(shape) = self.geometry(path, path.fill_rule, false) else {
                            continue;
                        };
                        unsafe { rt.FillGeometry(&shape, &brush, None) };
                    }
                    RenderCommand::StrokePath {
                        path,
                        brush: b,
                        style,
                    } => {
                        if style.width <= 0.0 {
                            continue;
                        }
                        let Some(brush) = self.paint(&rt, &brush, b) else {
                            continue;
                        };
                        let dots = style.cap == StrokeLineCap::Round;
                        let Some(shape) = self.geometry(path, FillRule::NonZero, dots) else {
                            continue;
                        };
                        let pen = self.stroke_style(style);
                        let width = style.width as f32;
                        unsafe { rt.DrawGeometry(&shape, &brush, width, pen.as_ref()) };
                    }
                    RenderCommand::DrawImage { rect, image } => {
                        if image.width == 0 || image.height == 0 {
                            continue;
                        }
                        let Some(stride) = image.width.checked_mul(4) else {
                            continue;
                        };
                        let Some(pixels) = image.pixels() else {
                            continue;
                        };
                        let expected = pixels.len();
                        let mut premul = vec![0u8; expected];
                        for (dst, src) in premul
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(pixels.as_chunks::<4>().0)
                        {
                            let a = src[3] as u32;
                            dst[0] = ((src[0] as u32 * a) / 255) as u8;
                            dst[1] = ((src[1] as u32 * a) / 255) as u8;
                            dst[2] = ((src[2] as u32 * a) / 255) as u8;
                            dst[3] = src[3];
                        }
                        let props = D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.0,
                            dpiY: 96.0,
                        };
                        let bmp = unsafe {
                            rt.CreateBitmap(
                                D2D_SIZE_U {
                                    width: image.width,
                                    height: image.height,
                                },
                                Some(premul.as_ptr().cast()),
                                stride,
                                &props,
                            )
                        };
                        if let Ok(bmp) = bmp {
                            let dst = to_d2d_rect(*rect);
                            unsafe {
                                rt.DrawBitmap(
                                    &bmp,
                                    Some(&dst),
                                    1.0,
                                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                    None,
                                );
                            }
                        } else {
                            self.failure = Some(FrameError::Retry("Direct2D image creation"));
                        }
                    }
                    RenderCommand::DrawText {
                        text,
                        origin,
                        font_size,
                        font,
                        color,
                    } => {
                        if text.is_empty() || color.a == 0 {
                            continue;
                        }
                        let family = match &font.family {
                            FontFamily::System => self.default_family.clone(),
                            FontFamily::Monospace => "Consolas".to_owned(),
                            FontFamily::Named(n) => n.to_string(),
                        };
                        let style = (font.weight, font.italic);
                        let Some(fmt) = self.get_text_format(&family, *font_size as f32, style)
                        else {
                            self.failure = Some(FrameError::Failed("DirectWrite text format"));
                            continue;
                        };
                        let wide: Vec<u16> = text.encode_utf16().collect();
                        let layout_rect = D2D_RECT_F {
                            left: origin.x as f32,
                            top: origin.y as f32,
                            right: origin.x as f32 + 4096.0,
                            bottom: origin.y as f32 + (*font_size as f32 * 2.0),
                        };
                        unsafe {
                            brush.SetColor(&to_d2d_color(*color));
                            rt.DrawText(
                                &wide,
                                &fmt,
                                &layout_rect,
                                &brush,
                                // A leaning letter reaches past the left
                                // edge of the layout box.
                                if font.italic {
                                    D2D1_DRAW_TEXT_OPTIONS_NONE
                                } else {
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP
                                },
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                    _ => debug_assert!(false, "a new RenderCommand is not handled here"),
                }
            }
        }

        fn frame_status(&self) -> Result<(), FrameError> {
            self.failure.clone().map_or(Ok(()), Err)
        }

        fn end_frame(&mut self) {
            let Some(rt) = &self.rt else {
                return;
            };
            if unsafe { rt.EndDraw(None, None) }.is_err() {
                self.failure = Some(FrameError::Retry("Direct2D EndDraw"));
                self.rt = None;
                self.brush = None;
            }
        }
    }
}

#[cfg(windows)]
pub use win32::{D2dRenderer, D2dTextMeasurer};

#[cfg(not(windows))]
mod stub {
    use sagui_core::color::Color;
    use sagui_core::geometry::Size;
    use sagui_core::render::{RenderList, Renderer, TextMeasurer};

    #[derive(Default)]
    pub struct D2dTextMeasurer;
    impl D2dTextMeasurer {
        pub fn new() -> Self {
            Self
        }
        pub fn with_family(_: Option<&str>) -> Self {
            Self
        }
        pub fn with_family_and_locale(_: Option<&str>, _: &str) -> Self {
            Self
        }
    }
    impl TextMeasurer for D2dTextMeasurer {
        fn measure_text(&self, text: &str, font_size: f64) -> Size {
            Size::new(
                text.chars().count() as f64 * font_size * 0.56,
                font_size * 1.25,
            )
        }
    }

    pub struct D2dRenderer;
    impl D2dRenderer {
        pub fn new(_hwnd: isize, _width: u32, _height: u32) -> Result<Self, String> {
            Err("sagui-d2d requires Windows".to_owned())
        }
    }
    impl Renderer for D2dRenderer {
        fn begin_frame(&mut self, _w: u32, _h: u32, _dpi: f64, _clear: Color) {}
        fn replay(&mut self, _list: &RenderList) {}
        fn end_frame(&mut self) {}
        fn frame_status(&self) -> Result<(), sagui_core::render::FrameError> {
            Err(sagui_core::render::FrameError::Unsupported(
                "Direct2D requires Windows",
            ))
        }
    }
}

#[cfg(not(windows))]
pub use stub::{D2dRenderer, D2dTextMeasurer};

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use sagui_core::render::TextMeasurer;

    #[test]
    fn directwrite_text_measurer_accepts_a_language_change() {
        let mut measurer = D2dTextMeasurer::with_family_and_locale(None, "en-US");
        assert!(measurer.measure_text("December", 14.0).width > 0.0);
        measurer.set_language_tag(Some("pt-BR"));
        assert!(measurer.measure_text("março", 14.0).width > 0.0);
        assert!(measurer.measure_text("março", 14.0).height >= 14.0);
    }

    #[test]
    fn directwrite_text_measurer_measures_proportional_widths() {
        let measurer = D2dTextMeasurer::new();
        let narrow = measurer.measure_text("iii", 14.0);
        let wide = measurer.measure_text("WWW", 14.0);
        assert!(
            wide.width > narrow.width,
            "WWW ({}) should be wider than iii ({})",
            wide.width,
            narrow.width
        );
        assert!(wide.height >= 14.0);
    }

    #[test]
    fn directwrite_measures_italic_apart_from_normal_in_either_order() {
        use sagui_core::style::FontSpec;
        let normal = FontSpec::default();
        let italic = normal.clone().italic();
        let width = |m: &D2dTextMeasurer, spec: &FontSpec| {
            m.measure_text_styled("The quick brown fox jumps over 0123456789", 40., spec)
                .width
        };
        let (a, b) = (
            width(&D2dTextMeasurer::new(), &normal),
            width(&D2dTextMeasurer::new(), &italic),
        );
        assert!(a != b, "Segoe UI Italic has its own advances: {a}");
        for (first, second) in [(&normal, &italic), (&italic, &normal)] {
            let shared = D2dTextMeasurer::new();
            width(&shared, first);
            assert_eq!(width(&shared, second), if second.italic { b } else { a });
        }
    }

    #[test]
    fn directwrite_semibold_is_a_real_face_or_bold() {
        use sagui_core::style::{FontFamily, FontSpec, FontWeight};
        let measurer = D2dTextMeasurer::new();
        let width = |family: FontFamily, weight| {
            let spec = FontSpec::new(family, weight);
            measurer
                .measure_text_styled("The quick brown fox jumps over 0123456789", 40., &spec)
                .width
        };
        let semibold = width(FontFamily::System, FontWeight::Semibold);
        assert!(width(FontFamily::System, FontWeight::Normal) < semibold);
        assert!(semibold < width(FontFamily::System, FontWeight::Bold));
        for family in [FontFamily::Monospace, FontFamily::named("Arial")] {
            assert_eq!(
                width(family.clone(), FontWeight::Semibold),
                width(family.clone(), FontWeight::Bold),
                "{family:?}"
            );
        }
    }
}

#[cfg(all(windows, test))]
#[test]
fn hidden_target_resizes_and_recovers_after_release() {
    use sagui_core::{
        color::Color,
        geometry::Rect,
        render::{Frame, FrameRenderer, RenderList},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            windows_sys::w!("sagui test"),
            WS_POPUP,
            0,
            0,
            64,
            48,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    let mut renderer = D2dRenderer::new(hwnd as isize, 64, 48).unwrap();
    let scene = RenderList::new();
    for (w, h, scale) in [(64, 48, 1.), (64, 48, 1.25), (32, 24, 1.), (64, 48, 1.)] {
        let frame = Frame {
            width: w,
            height: h,
            scale,
            damage: Some(Rect::new(0., 0., 8., 8.)),
            clear: Color::WHITE,
            list: &scene,
        };
        renderer.render(frame).unwrap();
        renderer.release_for_test();
        renderer.render(frame).unwrap();
    }
    drop(renderer);
    unsafe {
        DestroyWindow(hwnd);
    }
}

#[cfg(all(windows, test, feature = "conformance"))]
mod conformance;
#[cfg(all(windows, test, feature = "conformance"))]
mod vectors;

#[cfg(all(windows, test, feature = "offscreen"))]
#[test]
fn offscreen_frames_can_be_read_back_at_any_size() {
    use sagui_core::{
        color::Color,
        geometry::Rect,
        render::{Frame, FrameRenderer, RenderCommand, RenderList},
    };
    let mut scene = RenderList::new();
    scene.push(RenderCommand::FillRect {
        rect: Rect::new(0., 0., 4., 4.),
        brush: Color::from_hex(0xff0000).into(),
    });
    let mut renderer = D2dRenderer::offscreen(16, 8, None).unwrap();
    for (width, height) in [(16, 8), (32, 16)] {
        let frame = Frame {
            width,
            height,
            scale: 1.,
            damage: None,
            clear: Color::WHITE,
            list: &scene,
        };
        renderer.render(frame).unwrap();
        let pixels = renderer.pixels_bgra();
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        assert_eq!(pixels[..4], [0, 0, 255, 255]);
        assert_eq!(pixels[pixels.len() - 4..], [255, 255, 255, 255]);
    }
}
