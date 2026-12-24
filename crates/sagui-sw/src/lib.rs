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

pub use {softbuffer, tiny_skia};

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
        if let Ok(bytes) = std::fs::read(path)
            && let Some(font) = FontData::from_bytes(bytes)
        {
            return Some(font);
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
        if let Ok(bytes) = std::fs::read(path)
            && let Some(font) = FontData::from_bytes(bytes)
        {
            return Some(font);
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
        if let Ok(bytes) = std::fs::read(path)
            && let Some(font) = FontData::from_bytes(bytes)
        {
            return Some(font);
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

    fn resolve(&self, spec: &FontSpec) -> Option<&FontData> {
        match (&spec.family, spec.weight) {
            (FontFamily::Monospace, _) => {
                self.mono.get_or_init(load_monospace_system_font).as_ref()
            }
            (_, FontWeight::Bold) => self.bold.get_or_init(load_bold_system_font).as_ref(),
            _ => None,
        }
        .or(self.font.as_ref())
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

        let mut width = 0.0_f64;
        for ch in text.chars() {
            let gid = charmap.map(ch);
            width += f64::from(glyph_metrics.advance_width(gid));
        }

        let line_height = (metrics.ascent + metrics.descent + metrics.leading).max(px * 1.2);
        Size::new(width, line_height as f64)
    }
}

impl TextMeasurer for SwashTextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        Self::measure_with(self.font.as_ref(), text, font_size)
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        Self::measure_with(self.resolve(font), text, font_size)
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

/// What a clip does to a shape.
enum ClipEffect {
    None,
    Masked,
    Hidden,
}

/// Software 2D renderer using `tiny-skia` + `swash`.
pub struct SoftwareRenderer {
    pixmap: Pixmap,
    dpi_scale: f64,
    text: SwashTextMeasurer,
    scale_cx: ScaleContext,
    glyph_cache: FxHashMap<(u64, u16, u16), Option<CachedGlyph>>,
    glyph_bytes: usize,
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
            text: SwashTextMeasurer::new(font),
            scale_cx: ScaleContext::new(),
            glyph_cache: FxHashMap::default(),
            glyph_bytes: 0,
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

    /// A single supplied face for every style. Avoids system font lookup
    /// for portable snapshots. Invalid font bytes are rejected by FontData.
    pub fn pinned(font: FontData) -> Self {
        let renderer = Self::new(Some(font.clone()));
        let _ = renderer.text.bold.set(Some(font.clone()));
        let _ = renderer.text.mono.set(Some(font));
        renderer
    }

    pub fn text_measurer(&self) -> SwashTextMeasurer {
        self.text.clone()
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

    /// How the active clip affects a shape with these physical bounds.
    fn clip_shape(&mut self, bounds: tiny_skia::Rect) -> ClipEffect {
        if self.clip_stack.is_empty() {
            return ClipEffect::None;
        }
        let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let (x0, y0, x1, y1) = self.active_clip_px(pw, ph);
        let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
        let misses = |lo: f32, hi: f32, from: f32, to: f32| from >= hi || to <= lo;
        if misses(x0, x1, bounds.left(), bounds.right())
            || misses(y0, y1, bounds.top(), bounds.bottom())
        {
            return ClipEffect::Hidden;
        }
        // The edges of the pixmap clip on their own, so going past them needs no mask.
        let (pw, ph) = (pw as f32, ph as f32);
        let is_inside = |lo: f32, hi: f32, from: f32, to: f32, end: f32| {
            (lo <= 0.0 || from >= lo) && (hi >= end || to <= hi)
        };
        if is_inside(x0, x1, bounds.left(), bounds.right(), pw)
            && is_inside(y0, y1, bounds.top(), bounds.bottom(), ph)
        {
            return ClipEffect::None;
        }
        self.ensure_clip_mask();
        ClipEffect::Masked
    }

    /// Fills a path, going through the clip mask only if it crosses the clip's edge:
    /// masking makes every pixel several times more expensive.
    fn fill_clipped(&mut self, path: &Path, paint: &Paint<'_>, rule: FillRule) {
        let mask = match self.clip_shape(path.bounds()) {
            ClipEffect::Hidden => return,
            ClipEffect::None => None,
            ClipEffect::Masked => self.cached_clip_mask.as_ref(),
        };
        self.pixmap
            .fill_path(path, paint, rule, Transform::identity(), mask);
    }

    fn stroke_clipped(&mut self, path: &Path, paint: &Paint<'_>, stroke: &Stroke) {
        // Sharp corners and square caps reach beyond half of the width.
        let reach = stroke.width * 0.5 * stroke.miter_limit.max(std::f32::consts::SQRT_2) + 1.0;
        let bounds = path.bounds();
        let bounds = bounds.outset(reach, reach).unwrap_or(bounds);
        let mask = match self.clip_shape(bounds) {
            ClipEffect::Hidden => return,
            ClipEffect::None => None,
            ClipEffect::Masked => self.cached_clip_mask.as_ref(),
        };
        self.pixmap
            .stroke_path(path, paint, stroke, Transform::identity(), mask);
    }

    /// Fills an opaque rectangle by plainly writing its pixels, as backgrounds deserve.
    /// Returns `false`, having drawn nothing, if it is translucent or ends between pixels.
    fn fill_whole_pixels(&mut self, rect: Rect, brush: &Brush) -> bool {
        let Brush::Solid(color) = brush else {
            return false;
        };
        let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let (cx0, cy0, cx1, cy1) = self.active_clip_px(pw, ph);
        let s = self.dpi_scale;
        // An edge beyond the clip is cut at a whole pixel anyway.
        let start = |edge: f64, clip: i32| match edge * s {
            at if at <= f64::from(clip) => Some(clip),
            at => whole_pixel(at),
        };
        let end = |edge: f64, clip: i32| match edge * s {
            at if at >= f64::from(clip) => Some(clip),
            at => whole_pixel(at),
        };
        let (Some(x0), Some(y0), Some(x1), Some(y1), 255) = (
            start(rect.x0, cx0),
            start(rect.y0, cy0),
            end(rect.x1, cx1),
            end(rect.y1, cy1),
            color.a,
        ) else {
            return false;
        };
        self.write_pixels((x0, y0, x1, y1), *color);
        true
    }

    /// Replaces the pixels of an area, in physical pixels, that lies within the pixmap.
    fn write_pixels(&mut self, (x0, y0, x1, y1): (i32, i32, i32, i32), color: Color) {
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let pixel = to_sk_color(color).premultiply().to_color_u8();
        let width = self.pixmap.width() as usize;
        let rows = self.pixmap.pixels_mut().chunks_exact_mut(width);
        for row in rows.skip(y0 as usize).take((y1 - y0) as usize) {
            row[x0 as usize..x1 as usize].fill(pixel);
        }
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

    fn resolve_font(&self, spec: &FontSpec) -> Option<FontData> {
        self.text.resolve(spec).cloned()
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
        let mut cursor_x = x * self.dpi_scale;
        let baseline_y = y as f32 * scale + ascent;
        let pixels = self.pixmap.pixels_mut();

        for ch in text.chars() {
            let gid = charmap.map(ch);
            let key = (font_key, gid, size_key);
            if self.glyph_cache.len() >= 2048 || self.glyph_bytes >= 8 * 1024 * 1024 {
                self.glyph_cache.clear();
                self.glyph_bytes = 0;
            }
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
                self.glyph_bytes += image.data.len();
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
                let gx0 = (cursor_x.round() as i32).saturating_add(glyph.left);
                let gy0 = (baseline_y.round() as i32).saturating_sub(glyph.top);
                if gx0 >= clip_x1
                    || gy0 >= clip_y1
                    || gx0.saturating_add(gw as i32) <= clip_x0
                    || gy0.saturating_add(gh as i32) <= clip_y0
                {
                    cursor_x += f64::from(glyph_metrics.advance_width(gid));
                    continue;
                }

                let rows = (clip_y0 - gy0).clamp(0, gh as i32)..(clip_y1 - gy0).clamp(0, gh as i32);
                let cols = (clip_x0 - gx0).clamp(0, gw as i32)..(clip_x1 - gx0).clamp(0, gw as i32);
                if cols.is_empty() {
                    cursor_x += f64::from(glyph_metrics.advance_width(gid));
                    continue;
                }
                for row in rows {
                    let start = (gy0 + row) as usize * pw as usize + (gx0 + cols.start) as usize;
                    let coverage =
                        &glyph.data[row as usize * gw..][cols.start as usize..cols.end as usize];
                    for (dst, &cov) in pixels[start..start + cols.len()].iter_mut().zip(coverage) {
                        let alpha = (u32::from(cov) * u32::from(color.a)) / 255;
                        if alpha == 0 {
                            continue;
                        }
                        let inv = 255 - alpha;
                        let blend = |over: u8, under: u8| {
                            ((u32::from(over) * alpha + u32::from(under) * inv) / 255) as u8
                        };
                        let (r, g, b) = (
                            blend(color.r, dst.red()),
                            blend(color.g, dst.green()),
                            blend(color.b, dst.blue()),
                        );
                        if let Some(blended) = tiny_skia::PremultipliedColorU8::from_rgba(
                            r,
                            g,
                            b,
                            blend(255, dst.alpha()),
                        ) {
                            *dst = blended;
                        }
                    }
                }
            }
            cursor_x += f64::from(glyph_metrics.advance_width(gid));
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
        let dpi_changed = self.dpi_scale != dpi_scale;
        self.dpi_scale = dpi_scale;
        self.clip_stack.clear();
        self.clip_mask_dirty = false;

        if resized || dpi_changed || dirty.is_none() {
            self.pixmap.fill(to_sk_color(clear));
        } else if let Some(d) = dirty {
            self.clip_stack.push(d);
            self.clip_mask_dirty = true;
            let area = self.active_clip_px(w as i32, h as i32);
            self.write_pixels(area, clear);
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
                RenderCommand::FillRect { rect, brush } => {
                    if self.is_culled(*rect) || self.fill_whole_pixels(*rect, brush) {
                        continue;
                    }
                    if let Some(path) = rect_path(
                        rect.x0 as f32 * s,
                        rect.y0 as f32 * s,
                        rect.width() as f32 * s,
                        rect.height() as f32 * s,
                    ) {
                        let paint = brush_paint(brush, s);
                        self.fill_clipped(&path, &paint, FillRule::Winding);
                    }
                }
                RenderCommand::FillRoundedRect { rect, brush } => {
                    if self.is_culled(rect.rect()) {
                        continue;
                    }
                    if let Some(path) = rounded_rect_path(*rect, s) {
                        let paint = brush_paint(brush, s);
                        self.fill_clipped(&path, &paint, FillRule::Winding);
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
                        self.stroke_clipped(&path, &paint, &stroke);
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
                        self.stroke_clipped(&path, &paint, &stroke);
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
                        self.stroke_clipped(&path, &paint, &stroke);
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
                        self.fill_clipped(&path, &paint, FillRule::Winding);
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
                        self.stroke_clipped(&path, &paint, &stroke);
                    }
                }
                RenderCommand::FillPath { path, brush } => {
                    if let Some(sk_path) = build_sk_path(path, s) {
                        let paint = brush_paint(brush, s);
                        let rule = match path.fill_rule {
                            sagui_core::render::FillRule::NonZero => FillRule::Winding,
                            sagui_core::render::FillRule::EvenOdd => FillRule::EvenOdd,
                        };
                        self.fill_clipped(&sk_path, &paint, rule);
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
                        self.stroke_clipped(&sk_path, &paint, &stroke);
                    }
                }
                RenderCommand::DrawImage { rect, image } => {
                    if self.is_culled(*rect) || image.width == 0 || image.height == 0 {
                        continue;
                    }
                    let Some(pixels) = image.pixels() else {
                        continue;
                    };
                    let expected = pixels.len();
                    // Premultiply straight RGBA for tiny-skia Pixmap.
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
                    if let Some(src_size) = tiny_skia::IntSize::from_wh(image.width, image.height)
                        && let Some(src_pm) = Pixmap::from_vec(premul, src_size)
                    {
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
                RenderCommand::DrawText {
                    text,
                    origin,
                    font_size,
                    font,
                    color,
                } => {
                    // The atlas bounds of each glyph are authoritative. A byte
                    // count or cap-height estimate can erase trailing or tall ink.
                    self.draw_text_cmd(text, origin.x, origin.y, *font_size, font, *color);
                }
            }
        }
    }

    fn end_frame(&mut self) {}
}

/// The pixel boundary at `at`, unless it falls between two.
fn whole_pixel(at: f64) -> Option<i32> {
    ((at - at.round()).abs() < 1e-3).then(|| at.round() as i32)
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
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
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
    use sagui_core::geometry::Point;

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

    /// Draws `shape` inside `clip`, and the same without a clip but erased around it.
    fn assert_clips_cleanly(scale: f64, clip: Rect, shape: RenderCommand) {
        let background = Color::rgb(0, 0, 255);
        let draw = |commands: Vec<RenderCommand>| {
            let mut list = RenderList::new();
            commands.into_iter().for_each(|command| list.push(command));
            let mut renderer = SoftwareRenderer::new(None);
            renderer.begin_frame(40, 40, scale, background);
            renderer.replay(&list);
            renderer
        };
        let free = draw(vec![shape.clone()]);
        let clipped = draw(vec![
            RenderCommand::PushClip(clip),
            shape,
            RenderCommand::PopClip,
        ]);

        let (x0, y0) = (
            (clip.x0 * scale).floor() as usize,
            (clip.y0 * scale).floor() as usize,
        );
        let (x1, y1) = (
            (clip.x1 * scale).ceil() as usize,
            (clip.y1 * scale).ceil() as usize,
        );
        for (i, (got, free)) in clipped
            .pixmap()
            .pixels()
            .iter()
            .zip(free.pixmap().pixels())
            .enumerate()
        {
            let (x, y) = (i % 40, i / 40);
            let is_inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            let want = if is_inside {
                (free.red(), free.blue())
            } else {
                (0, 255)
            };
            let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(
                near(got.red(), want.0) && near(got.blue(), want.1),
                "pixel {x},{y}: {got:?} instead of {want:?}"
            );
        }
    }

    #[test]
    fn shapes_look_the_same_whether_or_not_they_need_the_mask() {
        let red = Color::rgb(255, 0, 0);
        let circle = |x, radius| RenderCommand::FillCircle {
            center: Point::new(x, 10.0),
            radius,
            color: red,
        };
        let rect = |rect, color| RenderCommand::FillRect {
            rect,
            brush: Brush::Solid(color),
        };
        let clip = Rect::new(4.0, 4.0, 16.0, 16.0);
        for scale in [1.0, 1.5, 2.0] {
            // Inside, across and outside of the clip.
            for shape in [circle(10.0, 5.0), circle(4.0, 5.0), circle(1.0, 2.0)] {
                assert_clips_cleanly(scale, clip, shape);
            }
            for shape in [
                rect(Rect::new(6.0, 6.0, 12.0, 12.0), red),
                rect(Rect::new(0.0, 0.0, 30.0, 30.0), red),
                rect(Rect::new(0.0, 6.3, 12.7, 30.0), red),
                rect(Rect::new(0.0, 0.0, 30.0, 30.0), red.with_alpha(120)),
            ] {
                assert_clips_cleanly(scale, clip, shape);
            }
            assert_clips_cleanly(
                scale,
                clip,
                RenderCommand::DrawLine {
                    p0: Point::new(5.0, 5.0),
                    p1: Point::new(15.0, 15.0),
                    color: red,
                    width: 4.0,
                },
            );
        }
    }

    #[test]
    fn a_dirty_frame_clears_only_its_region_even_when_translucent() {
        let mut renderer = SoftwareRenderer::new(None);
        renderer.begin_frame(4, 4, 1.0, Color::rgb(255, 0, 0));
        let clear = Color::rgb(0, 0, 255).with_alpha(0);
        renderer.begin_frame_dirty(4, 4, 1.0, clear, Some(Rect::new(1.0, 1.0, 3.0, 3.0)));
        let px = renderer.pixmap().pixels();
        assert_eq!((px[0].red(), px[0].alpha()), (255, 255));
        assert_eq!((px[5].red(), px[5].alpha()), (0, 0));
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

#[cfg(test)]
mod text_tests {
    use super::*;
    use sagui_core::geometry::Point;
    fn render(text: &str, clip: Option<Rect>) -> SoftwareRenderer {
        let mut renderer = SoftwareRenderer::default();
        renderer.begin_frame(620, 70, 1., Color::TRANSPARENT);
        let mut scene = RenderList::new();
        if let Some(clip) = clip {
            scene.push(RenderCommand::PushClip(clip));
        }
        scene.push(RenderCommand::DrawText {
            text: text.into(),
            origin: Point::ORIGIN,
            font_size: 30.,
            color: Color::rgba(192, 0, 0, 125),
            font: Default::default(),
        });
        if clip.is_some() {
            scene.push(RenderCommand::PopClip);
        }
        renderer.replay(&scene);
        renderer
    }
    #[test]
    fn glyphs_preserve_partial_alpha() {
        let result = render("H", None);
        let alpha = result
            .pixmap()
            .pixels()
            .iter()
            .map(|p| p.alpha())
            .max()
            .unwrap();
        assert!(alpha > 0 && alpha <= 125, "alpha {alpha}");
    }
    #[test]
    fn clipped_wide_glyphs_match_full_ink() {
        let text = "WWWWWWWWWWWWWWWWWWWW";
        let reference = render(text, None);
        let clipped = render(text, Some(Rect::new(520., 0., 620., 70.)));
        for (full, mask) in reference
            .pixmap()
            .pixels()
            .chunks_exact(620)
            .zip(clipped.pixmap().pixels().chunks_exact(620))
        {
            assert_eq!(mask[520..], full[520..]);
        }
    }
}
