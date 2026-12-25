//! Cross-platform CPU software renderer backend for `sagui` via `tiny-skia`, `swash`, and `softbuffer`.

mod fallback_font;

use rustc_hash::FxHashMap;
use sagui_core::color::{Brush, Color};
use sagui_core::geometry::{Rect, RoundedRect};
use sagui_core::render::{Damage, RenderCommand, RenderList, Renderer};
use sagui_core::style::FontSpec;
use std::sync::Arc;
use swash::scale::ScaleContext;
use swash::zeno::{Angle, Transform as GlyphTransform};
use tiny_skia::{
    Color as SkColor, FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

pub use {softbuffer, tiny_skia};

pub use sagui_core::render::text_service::{
    FontData, SwashTextMeasurer, bundle_font, load_bold_system_font, load_default_system_font,
    load_monospace_system_font,
};
use sagui_core::render::text_service::{ITALIC_SKEW_DEGREES, color_glyph, outline_glyph};

struct CachedGlyph {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    /// One byte of coverage a pixel, or 4 bytes of RGBA for a colour glyph.
    data: Box<[u8]>,
    color: bool,
}

/// A clip in physical pixels: left, top, right and bottom.
type ClipPx = (i32, i32, i32, i32);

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
    /// The area of a partial redraw. It is kept apart from the clips because it
    /// is rounded to pixels on its own: what it cleared has to be drawn again.
    damage: Option<ClipPx>,
    /// The parts of a frame that redraws no more, what they are cleared to,
    /// and whether something was drawn into them.
    parts: Option<(Damage, Color, bool)>,
    /// As large as the pixmap, as tiny-skia wants it, and set inside `masked`.
    clip_mask: Option<Mask>,
    masked: ClipPx,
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
            damage: None,
            parts: None,
            clip_mask: None,
            masked: (0, 0, 0, 0),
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
        let mut renderer = Self::new(None);
        renderer.text = SwashTextMeasurer::pinned(font);
        renderer
    }

    pub fn text_measurer(&self) -> SwashTextMeasurer {
        self.text.clone()
    }

    /// The language of the text, which picks the Han forms of characters the
    /// font lacks. The measurers from [`text_measurer`](Self::text_measurer)
    /// share it.
    pub fn set_language_tag(&mut self, language_tag: Option<&str>) {
        sagui_core::render::TextMeasurer::set_language_tag(&mut self.text, language_tag);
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

    /// Whether no pixel of `rect`, or of its antialiasing, is inside the clip.
    fn is_culled(&self, rect: Rect) -> bool {
        if self.is_unclipped() {
            return false;
        }
        let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let (x0, y0, x1, y1) = self.active_clip_px(pw, ph);
        let px = rect.scale_from_origin(self.dpi_scale).inflate(1., 1.);
        x0 >= x1
            || y0 >= y1
            || px.x1 <= f64::from(x0)
            || px.x0 >= f64::from(x1)
            || px.y1 <= f64::from(y0)
            || px.y0 >= f64::from(y1)
    }

    /// The clip as boxes are cut to it, or `None` when nothing clips them.
    fn cut_to(&self) -> Option<ClipPx> {
        let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        (!self.is_unclipped()).then(|| self.active_clip_px(pw, ph))
    }

    fn is_unclipped(&self) -> bool {
        self.clip_stack.is_empty() && self.damage.is_none()
    }

    fn active_clip_px(&self, pw: i32, ph: i32) -> ClipPx {
        let all = self.damage.unwrap_or((0, 0, pw, ph));
        let Some(clip) = self.active_clip_rect() else {
            return all;
        };
        // Clips which do not meet leave nothing, not the pixel they would round to.
        if clip.width() <= 0. || clip.height() <= 0. {
            return (0, 0, 0, 0);
        }
        let (x0, y0, x1, y1) = self.pixels_of(clip, pw, ph);
        (x0.max(all.0), y0.max(all.1), x1.min(all.2), y1.min(all.3))
    }

    /// Every pixel which `rect` touches. An edge a hair past a boundary, as
    /// binary fractions leave it, is on that boundary.
    fn pixels_of(&self, rect: Rect, pw: i32, ph: i32) -> ClipPx {
        let s = self.dpi_scale;
        let low = |v: f64, max| ((v * s + 1e-6).floor() as i32).clamp(0, max);
        let high = |v: f64, max| ((v * s - 1e-6).ceil() as i32).clamp(0, max);
        (
            low(rect.x0, pw),
            low(rect.y0, ph),
            high(rect.x1, pw),
            high(rect.y1, ph),
        )
    }

    /// How the active clip affects a shape with these physical bounds.
    fn clip_shape(&mut self, bounds: tiny_skia::Rect) -> ClipEffect {
        if self.is_unclipped() {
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
        let effect = self.clip_shape(path.bounds());
        if matches!(effect, ClipEffect::Hidden) {
            return;
        }
        let mask = match effect {
            ClipEffect::Masked => self.clip_mask.as_ref(),
            _ => None,
        };
        self.pixmap
            .fill_path(path, paint, rule, Transform::identity(), mask);
    }

    // Rectangular strokes occupy the inside of the supplied bounds.
    // tiny-skia strokes a centerline, so inset that path by half the width.
    fn stroke_box(&mut self, rect: RoundedRect, brush: &Brush, width: f64, scale: f32) {
        let bounds = rect.rect();
        if width <= 0. || self.is_culled(bounds) {
            return;
        }
        let width = (width as f32 * scale).max(1.);
        let half = f64::from(width / scale) * 0.5;
        let paint = brush_paint(brush, scale);
        if bounds.width().min(bounds.height()) <= half * 4. {
            if let Some(path) = rounded_rect_path(rect, scale, self.cut_to()) {
                self.fill_clipped(&path, &paint, FillRule::Winding);
            }
            return;
        }
        let center =
            RoundedRect::from_rect(bounds.inset(-half), (rect.radii().top_left - half).max(0.));
        // Unlike a fill, a stroke cannot be cut down to the clip: tiny-skia rounds
        // its edges differently when its sides change length. A clip inside
        // the hole needs none of it, though.
        if let Some((x0, y0, x1, y1)) = self.cut_to() {
            let inset = f64::from(width) + rect.radii().top_left * f64::from(scale) + 1.;
            let hole = bounds.scale_from_origin(f64::from(scale)).inset(-inset);
            if f64::from(x0) >= hole.x0
                && f64::from(y0) >= hole.y0
                && f64::from(x1) <= hole.x1
                && f64::from(y1) <= hole.y1
            {
                return;
            }
        }
        if let Some(path) = rounded_rect_path(center, scale, None) {
            self.stroke_clipped(
                &path,
                &paint,
                &Stroke {
                    width,
                    ..Default::default()
                },
            );
        }
    }

    fn stroke_clipped(&mut self, path: &Path, paint: &Paint<'_>, stroke: &Stroke) {
        // Sharp corners and square caps reach beyond half of the width.
        let reach = stroke.width * 0.5 * stroke.miter_limit.max(std::f32::consts::SQRT_2) + 1.0;
        let bounds = path.bounds();
        let bounds = bounds.outset(reach, reach).unwrap_or(bounds);
        let effect = self.clip_shape(bounds);
        if matches!(effect, ClipEffect::Hidden) {
            return;
        }
        let mask = match effect {
            ClipEffect::Masked => self.clip_mask.as_ref(),
            _ => None,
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

    /// [`fill_whole_pixels`](Self::fill_whole_pixels) for a rounded rectangle
    /// of which the clip sees no corner.
    fn fill_flat_part(&mut self, rect: RoundedRect, brush: &Brush) -> bool {
        let s = self.dpi_scale as f32;
        let r = rect.rect();
        let sides = [r.x0, r.y0, r.x1, r.y1].map(|v| v as f32 * s);
        let radius = rect.radii().top_left as f32 * s;
        self.cut_to()
            .is_some_and(|clip| !meets_a_corner(sides, clip, radius))
            && self.fill_whole_pixels(r, brush)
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

    /// Sets the mask to the active clip, writing only the area it had before and
    /// the one it has now: a frame changes clips often, and they are small in a
    /// partial redraw.
    fn ensure_clip_mask(&mut self) {
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let clip = self.active_clip_px(width as i32, height as i32);
        let fits = |m: &Mask| m.width() == width && m.height() == height;
        if !self.clip_mask.as_ref().is_some_and(fits) {
            self.clip_mask = Mask::new(width, height);
            self.masked = (0, 0, 0, 0);
        }
        let Some(mask) = &mut self.clip_mask else {
            return;
        };
        if clip == self.masked {
            return;
        }
        for ((x0, y0, x1, y1), value) in [(self.masked, 0), (clip, 255)] {
            if x0 < x1 {
                let rows = mask.data_mut().chunks_exact_mut(width as usize);
                for row in rows.take(y1.max(0) as usize).skip(y0 as usize) {
                    row[x0 as usize..x1 as usize].fill(value);
                }
            }
        }
        self.masked = clip;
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
                    spec.italic,
                );
            }
            return;
        };
        let font = font_data.as_ref();
        let scale = self.dpi_scale as f32;
        let px_size = (font_size as f32 * scale).max(1.0);

        // The line gap goes over the line, as `TextMeasurer::baseline` says.
        let metrics = font.metrics(font_data.coords()).scale(px_size);
        let ascent = metrics.ascent + metrics.leading;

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

        for drawn in self.text.glyphs(spec, &font_data, text, font_size) {
            let (gid, advance) = (drawn.id, drawn.advance);
            let key = (
                drawn.face.as_ref().key.value(),
                gid,
                drawn.cache_size(px_size),
            );
            if self.glyph_cache.len() >= 2048 || self.glyph_bytes >= 8 * 1024 * 1024 {
                self.glyph_cache.clear();
                self.glyph_bytes = 0;
            }
            let glyph_opt = self.glyph_cache.entry(key).or_insert_with(|| {
                let image = if drawn.color {
                    let size = f32::from(size_key);
                    color_glyph(&mut self.scale_cx, drawn.face, gid, size)?
                } else {
                    let mut scaler = self
                        .scale_cx
                        .builder(drawn.face.as_ref())
                        .normalized_coords(drawn.face.coords())
                        .size(size_key as f32)
                        .hint(true)
                        .build();
                    let slant = drawn.slant.then(|| {
                        let angle = Angle::from_degrees(ITALIC_SKEW_DEGREES);
                        GlyphTransform::skew(angle, Angle::ZERO)
                    });
                    outline_glyph(&mut scaler, gid, slant, drawn.strength(f32::from(size_key)))?
                };
                self.glyph_bytes += image.data.len();
                Some(CachedGlyph {
                    left: image.placement.left,
                    top: image.placement.top,
                    width: image.placement.width as usize,
                    height: image.placement.height as usize,
                    data: image.data.into_boxed_slice(),
                    color: drawn.color,
                })
            });

            if let Some(glyph) = glyph_opt {
                let gw = glyph.width;
                let gh = glyph.height;
                let pen = cursor_x + drawn.offset * self.dpi_scale;
                let gx0 = (pen.round() as i32).saturating_add(glyph.left);
                let gy0 = (baseline_y.round() as i32).saturating_sub(glyph.top);
                if gx0 >= clip_x1
                    || gy0 >= clip_y1
                    || gx0.saturating_add(gw as i32) <= clip_x0
                    || gy0.saturating_add(gh as i32) <= clip_y0
                {
                    cursor_x += advance * self.dpi_scale;
                    continue;
                }

                let rows = (clip_y0 - gy0).clamp(0, gh as i32)..(clip_y1 - gy0).clamp(0, gh as i32);
                let cols = (clip_x0 - gx0).clamp(0, gw as i32)..(clip_x1 - gx0).clamp(0, gw as i32);
                if cols.is_empty() {
                    cursor_x += advance * self.dpi_scale;
                    continue;
                }
                let blend = |dst: &mut tiny_skia::PremultipliedColorU8, rgb: [u8; 3], cov| {
                    let alpha = (u32::from(cov) * u32::from(color.a)) / 255;
                    if alpha == 0 {
                        return;
                    }
                    let inv = 255 - alpha;
                    let mix = |over: u8, under: u8| {
                        ((u32::from(over) * alpha + u32::from(under) * inv) / 255) as u8
                    };
                    if let Some(blended) = tiny_skia::PremultipliedColorU8::from_rgba(
                        mix(rgb[0], dst.red()),
                        mix(rgb[1], dst.green()),
                        mix(rgb[2], dst.blue()),
                        mix(255, dst.alpha()),
                    ) {
                        *dst = blended;
                    }
                };
                for row in rows {
                    let start = (gy0 + row) as usize * pw as usize + (gx0 + cols.start) as usize;
                    let line = &mut pixels[start..start + cols.len()];
                    let first = row as usize * gw + cols.start as usize;
                    if glyph.color {
                        let image = &glyph.data.as_chunks::<4>().0[first..first + cols.len()];
                        for (dst, &[r, g, b, a]) in line.iter_mut().zip(image) {
                            blend(dst, [r, g, b], a);
                        }
                    } else {
                        let coverage = &glyph.data[first..first + cols.len()];
                        for (dst, &cov) in line.iter_mut().zip(coverage) {
                            blend(dst, [color.r, color.g, color.b], cov);
                        }
                    }
                }
            }
            cursor_x += advance * self.dpi_scale;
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
        dirty: Option<Damage>,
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
        self.damage = None;
        self.parts = dirty
            .filter(|_| !resized && !dpi_changed)
            .map(|d| (d.snapped(dpi_scale), clear, false));

        let Some((parts, ..)) = self.parts else {
            self.pixmap.fill(to_sk_color(clear));
            return;
        };
        for &part in parts.rects() {
            let area = self.pixels_of(part, w as i32, h as i32);
            self.damage = Some(area);
            self.write_pixels(area, clear);
        }
    }

    fn replay(&mut self, list: &RenderList) {
        let Some((parts, clear, drawn)) = self.parts else {
            return self.draw(list);
        };
        for &part in parts.rects() {
            let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
            let area = self.pixels_of(part, pw, ph);
            self.damage = Some(area);
            // Parts which share a pixel do not draw over each other.
            if !drawn {
                self.write_pixels(area, clear);
            }
            self.clip_stack.clear();
            self.draw(list);
        }
        self.parts = Some((parts, clear, true));
    }

    fn end_frame(&mut self) {}
}

impl SoftwareRenderer {
    /// Draws the list inside the clip.
    fn draw(&mut self, list: &RenderList) {
        let s = self.dpi_scale as f32;

        for cmd in list.commands() {
            // handles every RenderCommand
            match cmd {
                RenderCommand::PushClip(rect) => {
                    self.clip_stack.push(*rect);
                }
                RenderCommand::PopClip => {
                    self.clip_stack.pop();
                }
                RenderCommand::FillRect { rect, brush } => {
                    if self.is_culled(*rect) || self.fill_whole_pixels(*rect, brush) {
                        continue;
                    }
                    let (x, y) = (rect.x0 as f32 * s, rect.y0 as f32 * s);
                    let (w, h) = (rect.width() as f32 * s, rect.height() as f32 * s);
                    let sides = cut_sides([x, y, x + w, y + h], self.cut_to(), 0.);
                    let [x0, y0, x1, y1] = sides;
                    if let Some(path) = rect_path(x0, y0, x1 - x0, y1 - y0) {
                        let paint = brush_paint(brush, s);
                        self.fill_clipped(&path, &paint, FillRule::Winding);
                    }
                }
                RenderCommand::FillRoundedRect { rect, brush } => {
                    if self.is_culled(rect.rect()) || self.fill_flat_part(*rect, brush) {
                        continue;
                    }
                    if let Some(path) = rounded_rect_path(*rect, s, self.cut_to()) {
                        let paint = brush_paint(brush, s);
                        self.fill_clipped(&path, &paint, FillRule::Winding);
                    }
                }
                RenderCommand::StrokeRect { rect, brush, width } => {
                    self.stroke_box(RoundedRect::from_rect(*rect, 0.), brush, *width, s);
                }
                RenderCommand::StrokeRoundedRect { rect, brush, width } => {
                    self.stroke_box(*rect, brush, *width, s);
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
                            let mut dashes: Vec<f32> = style
                                .dash_pattern
                                .iter()
                                .map(|&d| (d as f32 * s).max(0.5))
                                .collect();
                            // tiny-skia rejects odd lengths; repeating one
                            // swaps on and off each time, as the fallback does.
                            if dashes.len() % 2 == 1 {
                                dashes.extend_from_within(..);
                            }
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
                        let bounds = tiny_skia::Rect::from_xywh(
                            tx,
                            ty,
                            rect.width() as f32 * s,
                            rect.height() as f32 * s,
                        );
                        let effect =
                            bounds.map_or(ClipEffect::Masked, |bounds| self.clip_shape(bounds));
                        let mask = match effect {
                            ClipEffect::Hidden => continue,
                            ClipEffect::None => None,
                            ClipEffect::Masked => self.clip_mask.as_ref(),
                        };
                        self.pixmap
                            .draw_pixmap(0, 0, src_pm.as_ref(), &paint, xf, mask);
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
                _ => debug_assert!(false, "a new RenderCommand is not handled here"),
            }
        }
    }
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
        // Masked and unmasked edge coverage use different rounding in the
        // low precision pipeline. Keep partial and complete replays identical.
        force_hq_pipeline: true,
        anti_alias: true,
        ..Paint::default()
    };
    // handles every Brush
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
        _ => {
            debug_assert!(false, "a new Brush is not handled here");
            paint.set_color(to_sk_color(brush.primary_color()))
        }
    }
    paint
}

fn build_sk_path(path: &sagui_core::render::PathGeometry, s: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for &op in &path.ops {
        // handles every PathOp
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
            _ => debug_assert!(false, "a new PathOp is not handled here"),
        }
    }
    pb.finish()
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    let r = tiny_skia::Rect::from_xywh(x, y, w, h)?;
    Some(PathBuilder::from_rect(r))
}

/// Whether the clip reaches a corner of the box.
fn meets_a_corner(
    [x0, y0, x1, y1]: [f32; 4],
    (left, top, right, bottom): ClipPx,
    radius: f32,
) -> bool {
    let by = radius + 1.;
    ((left as f32) < x0 + by || right as f32 > x1 - by)
        && ((top as f32) < y0 + by || bottom as f32 > y1 - by)
}

/// Pulls the sides of a box which lie outside the clip in to it, so that a
/// small clip of a large box costs what the clip does, and needs no mask.
/// Inside the clip the box stays as it was: with round corners, a cut side and
/// the corners it makes are left more than two radii outside.
fn cut_sides([x0, y0, x1, y1]: [f32; 4], clip: Option<ClipPx>, radius: f32) -> [f32; 4] {
    let Some(clip) = clip else {
        return [x0, y0, x1, y1];
    };
    let by = if radius > 0. {
        2. * radius.ceil() + 2.
    } else {
        0.
    };
    [
        x0.max(clip.0 as f32 - by),
        y0.max(clip.1 as f32 - by),
        x1.min(clip.2 as f32 + by),
        y1.min(clip.3 as f32 + by),
    ]
}

fn rounded_rect_path(rr: RoundedRect, s: f32, clip: Option<ClipPx>) -> Option<Path> {
    let rect = rr.rect();
    let x0 = rect.x0 as f32 * s;
    let y0 = rect.y0 as f32 * s;
    let x1 = rect.x1 as f32 * s;
    let y1 = rect.y1 as f32 * s;
    let w = (x1 - x0).max(0.0);
    let h = (y1 - y0).max(0.0);
    let r = (rr.radii().top_left as f32 * s).min(w * 0.5).min(h * 0.5);
    // A clip away from the corners sees a plain rectangle.
    let r = match clip {
        Some(clip) if !meets_a_corner([x0, y0, x1, y1], clip, r) => 0.,
        _ => r,
    };
    let [x0, y0, x1, y1] = cut_sides([x0, y0, x1, y1], clip, r.max(0.));
    let (w, h) = ((x1 - x0).max(0.0), (y1 - y0).max(0.0));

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
        renderer.begin_frame_dirty(4, 4, 1.0, clear, Some(Rect::new(1.0, 1.0, 3.0, 3.0).into()));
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
            .as_chunks::<620>()
            .0
            .iter()
            .zip(clipped.pixmap().pixels().as_chunks::<620>().0)
        {
            assert_eq!(mask[520..], full[520..]);
        }
    }
}

#[cfg(test)]
mod colour_emoji {
    use super::*;
    use sagui_core::geometry::Point;

    // The bitmap font is only drawn by the test that Windows has.
    #[cfg_attr(not(windows), allow(dead_code))]
    mod test_font {
        include!("../../sagui-core/src/render/text_service/test_font.rs");
    }

    fn scene(text: &str, size: f64, color: Color) -> RenderList {
        let mut scene = RenderList::new();
        scene.push(RenderCommand::DrawText {
            text: text.into(),
            origin: Point::new(2., 2.),
            font_size: size,
            font: Default::default(),
            color,
        });
        scene
    }

    fn font() -> Option<FontData> {
        FontData::from_bytes(test_font::colr_font())
    }

    /// The pixels of one colour, give or take the rounding of blending.
    fn count(pixels: &[u8], rgb: [u8; 3]) -> usize {
        let near = |p: &&[u8]| p.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 2);
        let (pixels, _) = pixels.as_chunks::<4>();
        pixels.iter().map(|p| &p[..3]).filter(near).count()
    }

    fn draw(renderer: &mut SoftwareRenderer, text: &str, color: Color) -> Vec<u8> {
        renderer.begin_frame(128, 48, 1., Color::WHITE);
        renderer.replay(&scene(text, 20., color));
        renderer.end_frame();
        renderer.pixmap().data().to_vec()
    }

    #[test]
    fn an_emoji_keeps_its_colour_whatever_the_text_colour() {
        let mut renderer = SoftwareRenderer::new(font());
        // The ligature of the two is red.
        let pixels = draw(&mut renderer, "👍🏽", Color::BLACK);
        assert!(count(&pixels, [255, 0, 0]) > 300);
        assert_eq!(count(&pixels, [0, 0, 255]), 0);
    }

    #[cfg(windows)]
    #[test]
    fn colour_bitmaps_are_not_drawn_on_windows() {
        let font = FontData::from_bytes(test_font::font(true));
        let pixels = draw(&mut SoftwareRenderer::new(font), "👍🏽", Color::BLACK);
        assert_eq!(count(&pixels, [255, 0, 0]), 0);
    }

    #[test]
    fn a_translucent_colour_fades_an_emoji() {
        let mut renderer = SoftwareRenderer::new(font());
        let pixels = draw(&mut renderer, "👍🏽", Color::rgba(0, 0, 0, 51));
        assert!(count(&pixels, [255, 204, 204]) > 300);
        assert_eq!(count(&pixels, [255, 0, 0]), 0);
    }

    #[test]
    fn colour_glyphs_keep_to_the_cache_limit() {
        let mut renderer = SoftwareRenderer::new(font());
        renderer.begin_frame(64, 64, 1., Color::WHITE);
        for size in 200..260 {
            renderer.replay(&scene("😀👍❤\u{FE0F}", f64::from(size), Color::BLACK));
            // One glyph may pass the limit, which the next one clears.
            assert!(renderer.glyph_bytes < 8 * 1024 * 1024 + 512 * 1024);
            let held: usize = renderer
                .glyph_cache
                .values()
                .flatten()
                .map(|g| g.data.len())
                .sum();
            assert_eq!(held, renderer.glyph_bytes);
        }
    }
}
