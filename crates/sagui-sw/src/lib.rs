//! Cross-platform CPU software renderer backend for `sagui` via `tiny-skia`, `swash`, and `softbuffer`.

mod fallback_font;

use rustc_hash::FxHashMap;
use sagui_core::color::{Brush, Color};
use sagui_core::geometry::{Rect, RoundedRect, Size};
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use std::sync::Arc;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use tiny_skia::{
    Color as SkColor, FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

pub use softbuffer;

/// Lightweight handle to raw TTF/OTF font bytes (parsed lazily on demand by `swash`).
#[derive(Clone)]
pub struct FontData {
    bytes: Arc<[u8]>,
    offset: u32,
    key: swash::CacheKey,
}

impl FontData {
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        Self::from_arc(bytes.into())
    }

    pub fn from_arc(bytes: Arc<[u8]>) -> Option<Self> {
        let font = FontRef::from_index(&bytes, 0)?;
        let offset = font.offset;
        let key = font.key;
        Some(Self { bytes, offset, key })
    }

    #[inline]
    pub fn as_ref(&self) -> FontRef<'_> {
        FontRef {
            data: &self.bytes,
            offset: self.offset,
            key: self.key,
        }
    }
}

/// Loads a default system sans-serif UI font (Windows/macOS/Linux).
#[cfg(not(target_arch = "wasm32"))]
pub fn load_default_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/Library/Fonts/Arial.ttf",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    ];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(font) = FontData::from_bytes(bytes) {
                return Some(font);
            }
        }
    }
    None
}

/// On WebAssembly there is no local filesystem; pass a TTF via `App::font_bytes(...)`.
#[cfg(target_arch = "wasm32")]
pub fn load_default_system_font() -> Option<FontData> {
    None
}

/// Loads a system bold sans-serif font (best effort).
#[cfg(not(target_arch = "wasm32"))]
pub fn load_bold_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/SFNS.ttf",
        "/Library/Fonts/Arial Bold.ttf",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(font) = FontData::from_bytes(bytes) {
                return Some(font);
            }
        }
    }
    None
}

#[cfg(target_arch = "wasm32")]
pub fn load_bold_system_font() -> Option<FontData> {
    None
}

/// Loads a system monospace font (best effort).
#[cfg(not(target_arch = "wasm32"))]
pub fn load_monospace_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\cour.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Monaco.ttf",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(font) = FontData::from_bytes(bytes) {
                return Some(font);
            }
        }
    }
    None
}

#[cfg(target_arch = "wasm32")]
pub fn load_monospace_system_font() -> Option<FontData> {
    None
}

/// `TextMeasurer` backed by `swash` (lazy per-glyph metrics, no eager whole-font expansion).
#[derive(Clone)]
pub struct SwashTextMeasurer {
    font: Option<FontData>,
    /// Lazily loaded system monospace font (same one `SoftwareRenderer` draws
    /// `FontFamily::Monospace` with); `Some(None)` = not available.
    mono: std::sync::Arc<std::sync::OnceLock<Option<FontData>>>,
    /// Lazily loaded system bold font (same as `SoftwareRenderer` uses for bold).
    bold: std::sync::Arc<std::sync::OnceLock<Option<FontData>>>,
}

impl SwashTextMeasurer {
    pub fn new(font: Option<FontData>) -> Self {
        Self {
            font,
            mono: Default::default(),
            bold: Default::default(),
        }
    }

    fn measure_with(font: Option<&FontData>, text: &str, font_size: f64) -> Size {
        let Some(font_data) = font else {
            let char_count = text.chars().count() as f64;
            return Size::new(
                char_count * fallback_font::char_advance(font_size),
                font_size * 1.25,
            );
        };

        let font = font_data.as_ref();
        let px = font_size as f32;
        let charmap = font.charmap();
        let glyph_metrics = font.glyph_metrics(&[]).scale(px);
        let metrics = font.metrics(&[]).scale(px);

        let mut width = 0.0_f32;
        for ch in text.chars() {
            let gid = charmap.map(ch);
            width += glyph_metrics.advance_width(gid);
        }

        let line_height = (metrics.ascent + metrics.descent + metrics.leading).max(px * 1.2);
        Size::new(width as f64, line_height as f64)
    }
}

impl TextMeasurer for SwashTextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        Self::measure_with(self.font.as_ref(), text, font_size)
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        if font.family == FontFamily::Monospace {
            let mono = self.mono.get_or_init(load_monospace_system_font);
            // Same fallback as `SoftwareRenderer::resolve_font`.
            return Self::measure_with(mono.as_ref().or(self.font.as_ref()), text, font_size);
        }
        if font.weight == FontWeight::Bold {
            let bold = self.bold.get_or_init(load_bold_system_font);
            return Self::measure_with(bold.as_ref().or(self.font.as_ref()), text, font_size);
        }
        self.measure_text(text, font_size)
    }
}

struct CachedGlyph {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    data: Box<[u8]>,
}

type ClipMaskKey = (u32, u32, u64, u64, u64, u64, u64);

/// Software 2D renderer using `tiny-skia` + `swash`.
pub struct SoftwareRenderer {
    pixmap: Pixmap,
    dpi_scale: f64,
    font: Option<FontData>,
    bold_font: Option<FontData>,
    mono_font: Option<FontData>,
    scale_cx: ScaleContext,
    glyph_cache: FxHashMap<(u64, u16, u16), Option<CachedGlyph>>,
    clip_stack: Vec<Rect>,
    cached_clip_mask: Option<Mask>,
    cached_clip_mask_key: Option<ClipMaskKey>,
    clip_mask_dirty: bool,
}

impl Default for SoftwareRenderer {
    fn default() -> Self {
        Self::new(load_default_system_font())
    }
}

impl SoftwareRenderer {
    pub fn new(font: Option<FontData>) -> Self {
        Self {
            pixmap: Pixmap::new(1, 1).expect("1x1 pixmap"),
            dpi_scale: 1.0,
            font,
            bold_font: None,
            mono_font: None,
            scale_cx: ScaleContext::new(),
            glyph_cache: FxHashMap::default(),
            clip_stack: Vec::new(),
            cached_clip_mask: None,
            cached_clip_mask_key: None,
            clip_mask_dirty: false,
        }
    }

    pub fn with_font_bytes(bytes: Option<Arc<[u8]>>) -> Self {
        let font = bytes
            .and_then(FontData::from_arc)
            .or_else(load_default_system_font);
        Self::new(font)
    }

    pub fn text_measurer(&self) -> SwashTextMeasurer {
        SwashTextMeasurer::new(self.font.clone())
    }

    pub fn pixmap(&self) -> &Pixmap {
        &self.pixmap
    }

    /// Copies the rendered RGBA pixmap into a `softbuffer` `0x00RRGGBB` pixel buffer.
    pub fn copy_to_softbuffer(&self, dst: &mut [u32]) {
        let src: &[u32] = bytemuck::cast_slice(self.pixmap.pixels());
        for (out, &px) in dst.iter_mut().zip(src.iter()) {
            *out = pack_softbuffer_pixel(px);
        }
    }

    /// Copies one physical-pixel rectangle into a `softbuffer` pixel buffer using `stride` pixels per row.
    pub fn copy_rect_to_softbuffer(
        &self,
        dst: &mut [u32],
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        stride: usize,
    ) {
        let src_width = self.pixmap.width() as usize;
        let src: &[u32] = bytemuck::cast_slice(self.pixmap.pixels());
        for row in 0..height {
            let src_start = (y + row) * src_width + x;
            let dst_start = (y + row) * stride + x;
            for (out, &px) in dst[dst_start..dst_start + width]
                .iter_mut()
                .zip(src[src_start..src_start + width].iter())
            {
                *out = pack_softbuffer_pixel(px);
            }
        }
    }

    fn active_clip_rect(&self) -> Option<Rect> {
        let mut intersect: Option<Rect> = None;
        for &r in &self.clip_stack {
            intersect = Some(match intersect {
                Some(acc) => acc.intersect(r),
                None => r,
            });
        }
        intersect
    }

    fn is_culled(&self, rect: Rect) -> bool {
        let Some(clip) = self.active_clip_rect() else {
            return false;
        };
        let inter = clip.intersect(rect);
        inter.width() <= 0.0 || inter.height() <= 0.0
    }

    fn active_clip_px(&self, pw: i32, ph: i32) -> (i32, i32, i32, i32) {
        let Some(clip) = self.active_clip_rect() else {
            return (0, 0, pw, ph);
        };
        let s = self.dpi_scale;
        let x0 = ((clip.x0 * s).floor() as i32).clamp(0, pw);
        let y0 = ((clip.y0 * s).floor() as i32).clamp(0, ph);
        let x1 = ((clip.x1 * s).ceil() as i32).clamp(0, pw);
        let y1 = ((clip.y1 * s).ceil() as i32).clamp(0, ph);
        (x0, y0, x1, y1)
    }

    fn ensure_clip_mask(&mut self) {
        if !self.clip_mask_dirty {
            return;
        }
        self.clip_mask_dirty = false;
        let Some(clip) = self.active_clip_rect() else {
            return;
        };
        let key: ClipMaskKey = (
            self.pixmap.width(),
            self.pixmap.height(),
            self.dpi_scale.to_bits(),
            clip.x0.to_bits(),
            clip.y0.to_bits(),
            clip.x1.to_bits(),
            clip.y1.to_bits(),
        );
        if self.cached_clip_mask_key == Some(key) && self.cached_clip_mask.is_some() {
            return;
        }
        let mut mask = match Mask::new(self.pixmap.width(), self.pixmap.height()) {
            Some(m) => m,
            None => {
                self.cached_clip_mask = None;
                return;
            }
        };
        let s = self.dpi_scale as f32;
        if let Some(path) = rect_path(
            (clip.x0 as f32 * s).floor(),
            (clip.y0 as f32 * s).floor(),
            ((clip.x1 as f32 * s).ceil() - (clip.x0 as f32 * s).floor()).max(0.0),
            ((clip.y1 as f32 * s).ceil() - (clip.y0 as f32 * s).floor()).max(0.0),
        ) {
            mask.fill_path(&path, FillRule::Winding, false, Transform::identity());
            self.cached_clip_mask = Some(mask);
            self.cached_clip_mask_key = Some(key);
        } else {
            self.cached_clip_mask = None;
            self.cached_clip_mask_key = None;
        }
    }

    fn resolve_font(&mut self, spec: &FontSpec) -> Option<FontData> {
        match (&spec.family, spec.weight) {
            (FontFamily::Monospace, _) => {
                if self.mono_font.is_none() {
                    self.mono_font = load_monospace_system_font();
                }
                self.mono_font.clone().or_else(|| self.font.clone())
            }
            (_, FontWeight::Bold) => {
                if self.bold_font.is_none() {
                    self.bold_font = load_bold_system_font();
                }
                self.bold_font.clone().or_else(|| self.font.clone())
            }
            _ => self.font.clone(),
        }
    }

    fn draw_text_cmd(
        &mut self,
        text: &str,
        x: f64,
        y: f64,
        font_size: f64,
        spec: &FontSpec,
        color: Color,
    ) {
        let Some(font_data) = self.resolve_font(spec) else {
            let pw = self.pixmap.width() as i32;
            let ph = self.pixmap.height() as i32;
            let clip = self.active_clip_px(pw, ph);
            if clip.0 < clip.2 && clip.1 < clip.3 {
                fallback_font::draw_fallback_text(
                    &mut self.pixmap,
                    text,
                    x,
                    y,
                    font_size,
                    self.dpi_scale,
                    clip,
                    color,
                );
            }
            return;
        };
        let font = font_data.as_ref();
        let font_key = font_data.key.value();
        let scale = self.dpi_scale as f32;
        let px_size = (font_size as f32 * scale).max(1.0);

        let charmap = font.charmap();
        let glyph_metrics = font.glyph_metrics(&[]).scale(px_size);
        let ascent = font.metrics(&[]).scale(px_size).ascent;

        let pw = self.pixmap.width() as i32;
        let ph = self.pixmap.height() as i32;
        let (clip_x0, clip_y0, clip_x1, clip_y1) = self.active_clip_px(pw, ph);
        if clip_x0 >= clip_x1 || clip_y0 >= clip_y1 {
            return;
        }

        let size_key = px_size.round().clamp(1.0, 512.0) as u16;
        if self.glyph_cache.len() > 2048 {
            self.glyph_cache.clear();
        }

        let mut cursor_x = x as f32 * scale;
        let baseline_y = y as f32 * scale + ascent;
        let pixels = self.pixmap.pixels_mut();

        for ch in text.chars() {
            let gid = charmap.map(ch);
            let key = (font_key, gid, size_key);
            let glyph_opt = self.glyph_cache.entry(key).or_insert_with(|| {
                let mut scaler = self
                    .scale_cx
                    .builder(font)
                    .size(size_key as f32)
                    .hint(true)
                    .build();
                let image = Render::new(&[Source::Outline])
                    .format(Format::Alpha)
                    .render(&mut scaler, gid)?;
                Some(CachedGlyph {
                    left: image.placement.left,
                    top: image.placement.top,
                    width: image.placement.width as usize,
                    height: image.placement.height as usize,
                    data: image.data.into_boxed_slice(),
                })
            });

            if let Some(glyph) = glyph_opt {
                let gw = glyph.width;
                let gh = glyph.height;
                let gx0 = cursor_x.round() as i32 + glyph.left;
                let gy0 = baseline_y.round() as i32 - glyph.top;

                for row in 0..gh {
                    let py = gy0 + row as i32;
                    if py < clip_y0 || py >= clip_y1 {
                        continue;
                    }
                    for col in 0..gw {
                        let px = gx0 + col as i32;
                        if px < clip_x0 || px >= clip_x1 {
                            continue;
                        }
                        let cov = glyph.data[row * gw + col];
                        if cov == 0 {
                            continue;
                        }
                        let alpha = (cov as u32 * color.a as u32) / 255;
                        if alpha == 0 {
                            continue;
                        }
                        let idx = (py as usize) * (pw as usize) + (px as usize);
                        let dst = pixels[idx];
                        let inv = 255 - alpha;
                        let r = ((color.r as u32 * alpha + dst.red() as u32 * inv) / 255) as u8;
                        let g = ((color.g as u32 * alpha + dst.green() as u32 * inv) / 255) as u8;
                        let b = ((color.b as u32 * alpha + dst.blue() as u32 * inv) / 255) as u8;
                        if let Some(blended) =
                            tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255)
                        {
                            pixels[idx] = blended;
                        }
                    }
                }
            }
            cursor_x += glyph_metrics.advance_width(gid);
        }
    }
}

impl Renderer for SoftwareRenderer {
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
        let resized = self.pixmap.width() != w || self.pixmap.height() != h;
        if resized {
            self.pixmap = Pixmap::new(w, h).expect("allocate software pixmap");
        }
        self.dpi_scale = dpi_scale;
        self.clip_stack.clear();
        self.clip_mask_dirty = false;

        if resized || dirty.is_none() {
            self.pixmap.fill(to_sk_color(clear));
        } else if let Some(d) = dirty {
            self.clip_stack.push(d);
            self.clip_mask_dirty = true;
            let s = dpi_scale as f32;
            let x0 = (d.x0 as f32 * s).floor();
            let y0 = (d.y0 as f32 * s).floor();
            let x1 = (d.x1 as f32 * s).ceil();
            let y1 = (d.y1 as f32 * s).ceil();
            if let Some(path) = rect_path(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)) {
                let mut paint = Paint::default();
                paint.anti_alias = false;
                paint.set_color(to_sk_color(clear));
                paint.blend_mode = tiny_skia::BlendMode::Source;
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
    }

    fn replay(&mut self, list: &RenderList) {
        let s = self.dpi_scale as f32;
        for cmd in list.commands() {
            match cmd {
                RenderCommand::PushClip(rect) => {
                    self.clip_stack.push(*rect);
                    self.clip_mask_dirty = true;
                }
                RenderCommand::PopClip => {
                    self.clip_stack.pop();
                    self.clip_mask_dirty = true;
                }
                RenderCommand::PushTransform(_) | RenderCommand::PopTransform => {}
                RenderCommand::FillRect { rect, brush } => {
                    if self.is_culled(*rect) {
                        continue;
                    }
                    if let Some(path) = rect_path(
                        rect.x0 as f32 * s,
                        rect.y0 as f32 * s,
                        rect.width() as f32 * s,
                        rect.height() as f32 * s,
                    ) {
                        let paint = brush_paint(brush, s);
                        self.ensure_clip_mask();
                        self.pixmap.fill_path(
                            &path,
                            &paint,
                            FillRule::Winding,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::FillRoundedRect { rect, brush } => {
                    if self.is_culled(rect.rect()) {
                        continue;
                    }
                    if let Some(path) = rounded_rect_path(*rect, s) {
                        let paint = brush_paint(brush, s);
                        self.ensure_clip_mask();
                        self.pixmap.fill_path(
                            &path,
                            &paint,
                            FillRule::Winding,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::StrokeRect { rect, brush, width } => {
                    if self.is_culled(rect.inflate(*width, *width)) {
                        continue;
                    }
                    if let Some(path) = rect_path(
                        rect.x0 as f32 * s,
                        rect.y0 as f32 * s,
                        rect.width() as f32 * s,
                        rect.height() as f32 * s,
                    ) {
                        let paint = brush_paint(brush, s);
                        let stroke = Stroke {
                            width: (*width as f32 * s).max(1.0),
                            ..Stroke::default()
                        };
                        self.ensure_clip_mask();
                        self.pixmap.stroke_path(
                            &path,
                            &paint,
                            &stroke,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::StrokeRoundedRect { rect, brush, width } => {
                    if self.is_culled(rect.rect().inflate(*width, *width)) {
                        continue;
                    }
                    if let Some(path) = rounded_rect_path(*rect, s) {
                        let paint = brush_paint(brush, s);
                        let stroke = Stroke {
                            width: (*width as f32 * s).max(1.0),
                            ..Stroke::default()
                        };
                        self.ensure_clip_mask();
                        self.pixmap.stroke_path(
                            &path,
                            &paint,
                            &stroke,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::DrawLine {
                    p0,
                    p1,
                    color,
                    width,
                } => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(p0.x as f32 * s, p0.y as f32 * s);
                    pb.line_to(p1.x as f32 * s, p1.y as f32 * s);
                    if let Some(path) = pb.finish() {
                        let paint = brush_paint(&Brush::Solid(*color), s);
                        let stroke = Stroke {
                            width: (*width as f32 * s).max(1.0),
                            line_cap: tiny_skia::LineCap::Round,
                            ..Stroke::default()
                        };
                        self.ensure_clip_mask();
                        self.pixmap.stroke_path(
                            &path,
                            &paint,
                            &stroke,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::FillCircle {
                    center,
                    radius,
                    color,
                } => {
                    let bbox = Rect::new(
                        center.x - *radius,
                        center.y - *radius,
                        center.x + *radius,
                        center.y + *radius,
                    );
                    if self.is_culled(bbox) {
                        continue;
                    }
                    if let Some(path) = PathBuilder::from_circle(
                        center.x as f32 * s,
                        center.y as f32 * s,
                        *radius as f32 * s,
                    ) {
                        let paint = brush_paint(&Brush::Solid(*color), s);
                        self.ensure_clip_mask();
                        self.pixmap.fill_path(
                            &path,
                            &paint,
                            FillRule::Winding,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::StrokeCircle {
                    center,
                    radius,
                    color,
                    width,
                } => {
                    let r = *radius + *width;
                    let bbox = Rect::new(center.x - r, center.y - r, center.x + r, center.y + r);
                    if self.is_culled(bbox) {
                        continue;
                    }
                    if let Some(path) = PathBuilder::from_circle(
                        center.x as f32 * s,
                        center.y as f32 * s,
                        *radius as f32 * s,
                    ) {
                        let paint = brush_paint(&Brush::Solid(*color), s);
                        let stroke = Stroke {
                            width: (*width as f32 * s).max(1.0),
                            ..Stroke::default()
                        };
                        self.ensure_clip_mask();
                        self.pixmap.stroke_path(
                            &path,
                            &paint,
                            &stroke,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::FillPath { path, brush } => {
                    if let Some(sk_path) = build_sk_path(path, s) {
                        let paint = brush_paint(brush, s);
                        let rule = match path.fill_rule {
                            sagui_core::render::FillRule::NonZero => FillRule::Winding,
                            sagui_core::render::FillRule::EvenOdd => FillRule::EvenOdd,
                        };
                        self.ensure_clip_mask();
                        self.pixmap.fill_path(
                            &sk_path,
                            &paint,
                            rule,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::StrokePath { path, brush, style } => {
                    if let Some(sk_path) = build_sk_path(path, s) {
                        let paint = brush_paint(brush, s);
                        let mut stroke = Stroke {
                            width: (style.width as f32 * s).max(1.0),
                            line_cap: match style.cap {
                                sagui_core::color::StrokeLineCap::Flat => tiny_skia::LineCap::Butt,
                                sagui_core::color::StrokeLineCap::Round => {
                                    tiny_skia::LineCap::Round
                                }
                                sagui_core::color::StrokeLineCap::Square => {
                                    tiny_skia::LineCap::Square
                                }
                            },
                            line_join: match style.join {
                                sagui_core::color::StrokeLineJoin::Miter => {
                                    tiny_skia::LineJoin::Miter
                                }
                                sagui_core::color::StrokeLineJoin::Round => {
                                    tiny_skia::LineJoin::Round
                                }
                                sagui_core::color::StrokeLineJoin::Bevel => {
                                    tiny_skia::LineJoin::Bevel
                                }
                            },
                            ..Stroke::default()
                        };
                        if !style.dash_pattern.is_empty() {
                            let dashes: Vec<f32> = style
                                .dash_pattern
                                .iter()
                                .map(|&d| (d as f32 * s).max(0.5))
                                .collect();
                            stroke.dash = tiny_skia::StrokeDash::new(dashes, 0.0);
                        }
                        self.ensure_clip_mask();
                        self.pixmap.stroke_path(
                            &sk_path,
                            &paint,
                            &stroke,
                            Transform::identity(),
                            if self.clip_stack.is_empty() {
                                None
                            } else {
                                self.cached_clip_mask.as_ref()
                            },
                        );
                    }
                }
                RenderCommand::DrawImage { rect, image } => {
                    if self.is_culled(*rect) || image.width == 0 || image.height == 0 {
                        continue;
                    }
                    let expected = (image.width as usize) * (image.height as usize) * 4;
                    if image.rgba.len() < expected {
                        continue;
                    }
                    // Premultiply straight RGBA for tiny-skia Pixmap.
                    let mut premul = vec![0u8; expected];
                    for (dst, src) in premul
                        .chunks_exact_mut(4)
                        .zip(image.rgba[..expected].chunks_exact(4))
                    {
                        let a = src[3] as u32;
                        dst[0] = ((src[0] as u32 * a) / 255) as u8;
                        dst[1] = ((src[1] as u32 * a) / 255) as u8;
                        dst[2] = ((src[2] as u32 * a) / 255) as u8;
                        dst[3] = src[3];
                    }
                    if let Some(src_size) = tiny_skia::IntSize::from_wh(image.width, image.height) {
                        if let Some(src_pm) = Pixmap::from_vec(premul, src_size) {
                            let sx = (rect.width() as f32 * s) / image.width as f32;
                            let sy = (rect.height() as f32 * s) / image.height as f32;
                            let tx = rect.x0 as f32 * s;
                            let ty = rect.y0 as f32 * s;
                            let xf = Transform::from_row(sx, 0.0, 0.0, sy, tx, ty);
                            let paint = tiny_skia::PixmapPaint {
                                quality: tiny_skia::FilterQuality::Bilinear,
                                ..Default::default()
                            };
                            self.ensure_clip_mask();
                            self.pixmap.draw_pixmap(
                                0,
                                0,
                                src_pm.as_ref(),
                                &paint,
                                xf,
                                if self.clip_stack.is_empty() {
                                    None
                                } else {
                                    self.cached_clip_mask.as_ref()
                                },
                            );
                        }
                    }
                }
                RenderCommand::DrawText {
                    text,
                    origin,
                    font_size,
                    font,
                    color,
                } => {
                    // Quick vertical band cull before touching swash
                    let approx_rect = Rect::new(
                        origin.x,
                        origin.y - 4.0,
                        origin.x + text.len() as f64 * font_size * 0.8 + 16.0,
                        origin.y + font_size * 1.5,
                    );
                    if self.is_culled(approx_rect) {
                        continue;
                    }
                    self.draw_text_cmd(text, origin.x, origin.y, *font_size, font, *color);
                }
            }
        }
    }

    fn end_frame(&mut self) {}
}

#[inline]
fn pack_softbuffer_pixel(px: u32) -> u32 {
    #[cfg(target_endian = "little")]
    {
        // tiny-skia stores bytes as RGBA, which is `0xAABBGGRR` in a little-endian u32.
        // softbuffer expects `0x00RRGGBB`.
        ((px & 0x0000_00ff) << 16) | (px & 0x0000_ff00) | ((px >> 16) & 0x0000_00ff)
    }
    #[cfg(target_endian = "big")]
    {
        // On big-endian the same RGBA bytes are `0xRRGGBBAA` in a u32.
        (px >> 8) & 0x00ff_ffff
    }
}

fn to_sk_color(c: Color) -> SkColor {
    SkColor::from_rgba8(c.r, c.g, c.b, c.a)
}

fn brush_paint(brush: &Brush, s: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    match brush {
        Brush::Solid(c) => paint.set_color(to_sk_color(*c)),
        Brush::LinearGradient(g) => {
            let stops: Vec<tiny_skia::GradientStop> = g
                .stops
                .iter()
                .map(|st| tiny_skia::GradientStop::new(st.offset, to_sk_color(st.color)))
                .collect();
            if let Some(shader) = tiny_skia::LinearGradient::new(
                tiny_skia::Point::from_xy(g.start.x as f32 * s, g.start.y as f32 * s),
                tiny_skia::Point::from_xy(g.end.x as f32 * s, g.end.y as f32 * s),
                stops,
                tiny_skia::SpreadMode::Pad,
                Transform::identity(),
            ) {
                paint.shader = shader;
            } else {
                paint.set_color(to_sk_color(brush.primary_color()));
            }
        }
        Brush::RadialGradient(g) => {
            let stops: Vec<tiny_skia::GradientStop> = g
                .stops
                .iter()
                .map(|st| tiny_skia::GradientStop::new(st.offset, to_sk_color(st.color)))
                .collect();
            let c = tiny_skia::Point::from_xy(g.center.x as f32 * s, g.center.y as f32 * s);
            if let Some(shader) = tiny_skia::RadialGradient::new(
                c,
                0.0,
                c,
                (g.radius as f32 * s).max(1.0),
                stops,
                tiny_skia::SpreadMode::Pad,
                Transform::identity(),
            ) {
                paint.shader = shader;
            } else {
                paint.set_color(to_sk_color(brush.primary_color()));
            }
        }
    }
    paint
}

fn build_sk_path(path: &sagui_core::render::PathGeometry, s: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for &op in &path.ops {
        match op {
            sagui_core::render::PathOp::MoveTo(p) => pb.move_to(p.x as f32 * s, p.y as f32 * s),
            sagui_core::render::PathOp::LineTo(p) => pb.line_to(p.x as f32 * s, p.y as f32 * s),
            sagui_core::render::PathOp::QuadTo(c, t) => pb.quad_to(
                c.x as f32 * s,
                c.y as f32 * s,
                t.x as f32 * s,
                t.y as f32 * s,
            ),
            sagui_core::render::PathOp::CubicTo(c1, c2, t) => pb.cubic_to(
                c1.x as f32 * s,
                c1.y as f32 * s,
                c2.x as f32 * s,
                c2.y as f32 * s,
                t.x as f32 * s,
                t.y as f32 * s,
            ),
            sagui_core::render::PathOp::Close => pb.close(),
        }
    }
    pb.finish()
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    let r = tiny_skia::Rect::from_xywh(x, y, w, h)?;
    Some(PathBuilder::from_rect(r))
}

fn rounded_rect_path(rr: RoundedRect, s: f32) -> Option<Path> {
    let rect = rr.rect();
    let x0 = rect.x0 as f32 * s;
    let y0 = rect.y0 as f32 * s;
    let x1 = rect.x1 as f32 * s;
    let y1 = rect.y1 as f32 * s;
    let w = (x1 - x0).max(0.0);
    let h = (y1 - y0).max(0.0);
    let r = (rr.radii().top_left as f32 * s).min(w * 0.5).min(h * 0.5);

    if r <= 0.01 {
        return rect_path(x0, y0, w, h);
    }

    // Standard cubic Bezier approximation for quarter-circle corners (k ≈ 0.55228475).
    const K: f32 = 0.552_284_8;
    let c = r * K;
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + c, y0, x1, y0 + r - c, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + c, x1 - r + c, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - c, y1, x0, y1 - r + c, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - c, x0 + r - c, y0, x0 + r, y0);
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softbuffer_copy_preserves_rgb_channel_order() {
        let mut renderer = SoftwareRenderer::new(None);
        renderer.begin_frame(2, 2, 1.0, Color::rgb(0x12, 0x34, 0x56));
        renderer.end_frame();
        let mut dst = [0_u32; 4];
        renderer.copy_to_softbuffer(&mut dst);
        assert_eq!(dst, [0x0012_3456; 4]);
    }

    #[test]
    fn softbuffer_rect_copy_only_writes_requested_pixels() {
        let mut renderer = SoftwareRenderer::new(None);
        renderer.begin_frame(3, 2, 1.0, Color::rgb(0x12, 0x34, 0x56));
        renderer.end_frame();
        let mut full = [0_u32; 6];
        let mut dirty = [0_u32; 6];
        renderer.copy_to_softbuffer(&mut full);
        renderer.copy_rect_to_softbuffer(&mut dirty, 1, 0, 2, 2, 3);
        assert_eq!(dirty[0], 0);
        assert_eq!(dirty[1], full[1]);
        assert_eq!(dirty[2], full[2]);
        assert_eq!(dirty[3], 0);
        assert_eq!(dirty[4], full[4]);
        assert_eq!(dirty[5], full[5]);
    }

    #[test]
    fn axis_aligned_fill_is_clipped_without_leaking_outside_clip() {
        let mut renderer = SoftwareRenderer::new(None);
        let mut list = RenderList::new();
        list.push(RenderCommand::PushClip(Rect::new(1.0, 1.0, 3.0, 3.0)));
        list.push(RenderCommand::FillRect {
            rect: Rect::new(0.0, 0.0, 4.0, 4.0),
            brush: Brush::Solid(Color::rgb(255, 0, 0)),
        });
        list.push(RenderCommand::PopClip);

        renderer.begin_frame(4, 4, 1.0, Color::rgb(0, 0, 255));
        renderer.replay(&list);
        renderer.end_frame();

        let px = renderer.pixmap().pixels();
        assert_eq!(px[0].blue(), 255);
        assert_eq!(px[0].red(), 0);
        assert!(px[2 + 2 * 4].red() > 200);
    }
}
