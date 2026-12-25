//! Shared portable font resolution and logical advances for software and wgpu.
//! Draws one mapped glyph per Unicode scalar, without complex-script shaping.
//! A character that the chosen face lacks is taken from a system file.
#[cfg(test)]
use super::FontWeight;
use super::{FontFamily, FontSpec, Size, TextMeasurer};
use smallvec::SmallVec;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use swash::FontRef;
use swash::scale::image::Image;
use swash::scale::{Render, Scaler, Source};
use swash::zeno::Transform;

// COLRv1 emoji, for the desktops which ship such a font.
mod bundled;
#[cfg(any(
    test,
    all(unix, not(target_os = "android"), not(target_vendor = "apple"))
))]
mod colr;
#[cfg(not(target_arch = "wasm32"))]
mod emoji;
mod fallback;
#[cfg(not(target_arch = "wasm32"))]
mod gsub;

#[cfg(not(target_arch = "wasm32"))]
pub use emoji::color_glyph;

pub use bundled::bundle_font;

/// A browser has no colour face to ask, so no glyph is marked as one.
#[cfg(target_arch = "wasm32")]
pub fn color_glyph(
    _: &mut swash::scale::ScaleContext,
    _: &FontData,
    _: u16,
    _: f32,
) -> Option<swash::scale::image::Image> {
    None
}

/// No text is drawn with a glyph this large, in pixels.
#[cfg(feature = "swash-text")]
const LARGEST_MASK: f32 = (1 << 24) as f32;

/// The coverage of a glyph's outline, one byte a pixel, transformed and then
/// thickened by `strength` pixels. `None` also for a glyph too large to be
/// meant.
///
/// The renderers and the color glyphs all draw through this one call, which
/// lets `swash` leave out the bitmap code that only color bitmaps need.
#[doc(hidden)]
#[inline(never)]
pub fn outline_glyph(
    scaler: &mut Scaler<'_>,
    id: u16,
    transform: Option<Transform>,
    strength: f32,
) -> Option<Image> {
    // A damaged file can say a glyph is thousands of times the em, and the
    // mask for that would take all the memory there is.
    if let Some(outline) = scaler.scale_outline(id) {
        let bounds = outline.bounds();
        let at = transform.unwrap_or(Transform::IDENTITY);
        let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for x in [bounds.min.x, bounds.max.x] {
            for y in [bounds.min.y, bounds.max.y] {
                let point = at.transform_point(swash::zeno::Vector::new(x, y));
                low = (low.0.min(point.x), low.1.min(point.y));
                high = (high.0.max(point.x), high.1.max(point.y));
            }
        }
        if (high.0 - low.0) * (high.1 - low.1) > LARGEST_MASK {
            return None;
        }
    }
    Render::new(&[Source::Outline])
        .transform(transform)
        .embolden(strength)
        .render(scaler, id)
}

/// Lightweight handle to raw TTF/OTF font bytes (parsed lazily on demand by `swash`).
#[derive(Clone)]
pub struct FontData {
    bytes: Arc<[u8]>,
    offset: u32,
    key: swash::CacheKey,
    italic: Option<Arc<ItalicFace>>,
    /// Where a variable font is set, for each of its axes; empty for its default.
    coords: Arc<[i16]>,
    /// The weight a bundled face is drawn at, `None` for any other face.
    bundled: Option<u16>,
}

/// The file holding a face's italic, read the first time italic text asks.
struct ItalicFace {
    path: &'static str,
    face: std::sync::OnceLock<Option<FontData>>,
}

/// How far text with no italic face leans, in degrees.
pub const ITALIC_SKEW_DEGREES: f32 = 12.0;

impl FontData {
    /// Glyph IDs and logical advances of `text` in this face alone, without
    /// building a glyph Vec. [`SwashTextMeasurer::glyphs`] also takes the
    /// characters this face lacks from other files.
    pub fn glyphs<'a>(&'a self, text: &'a str, size: f64) -> impl Iterator<Item = (u16, f64)> + 'a {
        let font = self.as_ref();
        let cmap = font.charmap();
        let metrics = font.glyph_metrics(&self.coords).scale(size as f32);
        text.chars().map(move |ch| {
            let id = cmap.map(ch);
            (id, f64::from(metrics.advance_width(id)))
        })
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        Self::from_arc(bytes.into())
    }

    pub fn from_arc(bytes: Arc<[u8]>) -> Option<Self> {
        Self::from_index(bytes, 0)
    }

    /// The face at `index` of a font collection.
    fn from_index(bytes: Arc<[u8]>, index: usize) -> Option<Self> {
        let font = FontRef::from_index(&bytes, index)?;
        let offset = font.offset;
        let key = font.key;
        Some(Self {
            bytes,
            offset,
            key,
            italic: None,
            coords: Arc::default(),
            bundled: None,
        })
    }

    /// The settings of a variable font's axes, for scaling its outlines.
    pub fn coords(&self) -> &[i16] {
        &self.coords
    }

    /// Whether the face is itself italic or oblique, so it needs no slant.
    pub fn is_italic(&self) -> bool {
        self.as_ref().attributes().style() != swash::Style::Normal
    }

    /// The first of `candidates` that can be read, each a face and the file of
    /// its italic (empty for none).
    #[cfg(not(target_arch = "wasm32"))]
    fn load(candidates: &[(&str, &'static str)]) -> Option<Self> {
        for &(path, italic) in candidates {
            if let Ok(bytes) = std::fs::read(path)
                && let Some(mut font) = Self::from_bytes(bytes)
            {
                font.italic = (!italic.is_empty()).then(|| {
                    Arc::new(ItalicFace {
                        path: italic,
                        face: Default::default(),
                    })
                });
                return Some(font);
            }
        }
        None
    }

    fn italic_face(&self) -> Option<&Self> {
        let italic = self.italic.as_deref()?;
        italic
            .face
            .get_or_init(|| Self::from_bytes(std::fs::read(italic.path).ok()?))
            .as_ref()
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

/// The first of `candidates` that can be read. On Linux and other Unixes, where
/// distributions differ, what fontconfig names for `pattern` is the last resort.
/// It is not asked first: the system's font is often a variable one, whose bold
/// is not drawn here.
#[cfg(not(target_arch = "wasm32"))]
fn system_font(pattern: &str, candidates: &[(&str, &'static str)]) -> Option<FontData> {
    let listed = FontData::load(candidates);
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        return listed;
    }
    listed.or_else(|| {
        let found = std::process::Command::new("fc-match")
            .args(["--format=%{file}", pattern])
            .output()
            .ok()?;
        FontData::from_bytes(std::fs::read(String::from_utf8(found.stdout).ok()?).ok()?)
    })
}

/// Loads a default system sans-serif UI font (Windows/macOS/Linux).
#[cfg(not(target_arch = "wasm32"))]
pub fn load_default_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        (
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\segoeuii.ttf",
        ),
        (
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\Fonts\ariali.ttf",
        ),
        (
            r"C:\Windows\Fonts\calibri.ttf",
            r"C:\Windows\Fonts\calibrii.ttf",
        ),
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        (
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/SFNSItalic.ttf",
        ),
        ("/System/Library/Fonts/Helvetica.ttc", ""),
        (
            "/Library/Fonts/Arial.ttf",
            "/Library/Fonts/Arial Italic.ttf",
        ),
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf",
        ),
        (
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Oblique.ttf",
        ),
        (
            "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/liberation/LiberationSans-Italic.ttf",
        ),
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Italic.ttf",
        ),
    ];

    system_font("sans-serif", &candidates)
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
        (
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\segoeuiz.ttf",
        ),
        (
            r"C:\Windows\Fonts\arialbd.ttf",
            r"C:\Windows\Fonts\arialbi.ttf",
        ),
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        (
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/SFNSItalic.ttf",
        ),
        (
            "/Library/Fonts/Arial Bold.ttf",
            "/Library/Fonts/Arial Bold Italic.ttf",
        ),
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-BoldOblique.ttf",
        ),
        (
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-BoldOblique.ttf",
        ),
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-BoldItalic.ttf",
        ),
        (
            "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/liberation/LiberationSans-BoldItalic.ttf",
        ),
    ];
    system_font("sans-serif:bold", &candidates)
}

#[cfg(target_arch = "wasm32")]
pub fn load_bold_system_font() -> Option<FontData> {
    None
}

/// Loads the Semibold face of the default system font, if the system has one.
/// Only Windows ships it as a separate file next to the fonts loaded above;
/// elsewhere (and when this returns `None`) Semibold text uses Bold.
pub fn load_semibold_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    {
        FontData::load(&[(
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\seguisbi.ttf",
        )])
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Loads a system monospace font (best effort).
#[cfg(not(target_arch = "wasm32"))]
pub fn load_monospace_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        (
            r"C:\Windows\Fonts\consola.ttf",
            r"C:\Windows\Fonts\consolai.ttf",
        ),
        (r"C:\Windows\Fonts\cour.ttf", r"C:\Windows\Fonts\couri.ttf"),
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        ("/System/Library/Fonts/Menlo.ttc", ""),
        ("/System/Library/Fonts/Monaco.ttf", ""),
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf",
        ),
        (
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono-Oblique.ttf",
        ),
        (
            "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
            "",
        ),
        (
            "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
            "/usr/share/fonts/liberation/LiberationMono-Italic.ttf",
        ),
    ];
    system_font("monospace", &candidates)
}

#[cfg(target_arch = "wasm32")]
pub fn load_monospace_system_font() -> Option<FontData> {
    None
}

/// The bold face of the monospace family that [`load_monospace_system_font`]
/// loads. `None` where it has no bold file of its own.
fn load_monospace_bold_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        (
            r"C:\Windows\Fonts\consolab.ttf",
            r"C:\Windows\Fonts\consolaz.ttf",
        ),
        (
            r"C:\Windows\Fonts\courbd.ttf",
            r"C:\Windows\Fonts\courbi.ttf",
        ),
    ];
    // Menlo keeps its bold inside the collection, which is not read yet.
    #[cfg(target_os = "macos")]
    let candidates = [];
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_arch = "wasm32")))]
    let candidates = [
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
        ),
        (
            "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono-BoldOblique.ttf",
        ),
        ("/usr/share/fonts/truetype/noto/NotoSansMono-Bold.ttf", ""),
        (
            "/usr/share/fonts/liberation/LiberationMono-Bold.ttf",
            "/usr/share/fonts/liberation/LiberationMono-BoldItalic.ttf",
        ),
    ];
    #[cfg(not(target_arch = "wasm32"))]
    return FontData::load(&candidates);
    #[cfg(target_arch = "wasm32")]
    None
}

/// One character of a run: the face that draws it and how.
#[derive(Clone, Copy)]
pub struct Glyph<'a> {
    pub face: &'a FontData,
    pub id: u16,
    /// Logical advance. Thickening and slanting do not change it.
    pub advance: f64,
    /// How far right of the pen to draw, to centre a tabular digit.
    pub offset: f64,
    /// Italic is asked of an upright face, so slant the outline.
    pub slant: bool,
    /// Bold is asked of a face with no bold: 1 for Semibold, 2 for Bold.
    pub thicken: u8,
    /// A colour emoji: draw it with [`color_glyph`], not in the text's colour.
    pub color: bool,
}

impl Glyph<'_> {
    /// How much to embolden the outline drawn `px` pixels high.
    pub fn strength(&self, px: f32) -> f32 {
        px * [0.0, 1.0 / 48.0, 1.0 / 32.0][usize::from(self.thicken.min(2))]
    }

    /// The size to key a glyph cache with, which also tells apart the ways the
    /// same glyph is drawn.
    pub fn cache_size(&self, px: f32) -> u16 {
        // Sizes stop at 512, which leaves the top bits free.
        let size = px.round().clamp(1.0, 512.0) as u16;
        size | (u16::from(self.slant) << 15)
            | (u16::from(self.thicken) << 13)
            | (u16::from(self.color) << 12)
    }
}

/// 0, 1 or 2 for which of the system's regular, Semibold and Bold files draws
/// the weight asked for.
fn heaviness(spec: &FontSpec) -> u8 {
    match spec.weight.value() {
        ..550 => 0,
        550..650 => 1,
        _ => 2,
    }
}

/// `TextMeasurer` backed by `swash` (lazy per-glyph metrics, no eager whole-font expansion).
#[derive(Clone)]
pub struct SwashTextMeasurer {
    font: Option<FontData>,
    /// Lazily loaded system monospace font (same one `SoftwareRenderer` draws
    /// `FontFamily::Monospace` with); `Some(None)` = not available.
    mono: std::sync::Arc<std::sync::OnceLock<Option<FontData>>>,
    /// Lazily loaded bold of that family; `Some(None)` = draw the regular one.
    mono_bold: std::sync::Arc<std::sync::OnceLock<Option<FontData>>>,
    /// Lazily loaded system bold font (same as `SoftwareRenderer` uses for bold).
    bold: std::sync::Arc<std::sync::OnceLock<Option<FontData>>>,
    /// Lazily loaded system semibold font; `Some(None)` = draw bold instead.
    semibold: std::sync::Arc<std::sync::OnceLock<Option<FontData>>>,
    /// Which Han forms the language wants. Shared by the clones, so that the
    /// renderer draws what its measurer measured.
    language: Arc<AtomicU8>,
    /// Whether to look in other files. A pinned face is the only one.
    fallback: bool,
}

impl SwashTextMeasurer {
    pub fn new(font: Option<FontData>) -> Self {
        Self {
            font,
            mono: Default::default(),
            mono_bold: Default::default(),
            bold: Default::default(),
            semibold: Default::default(),
            language: Arc::new(AtomicU8::new(fallback::OTHER)),
            fallback: true,
        }
    }

    /// Use only the supplied face for every text style, including in CI.
    pub fn pinned(font: FontData) -> Self {
        let mut service = Self::new(Some(font.clone()));
        service.fallback = false;
        let _ = service.bold.set(Some(font.clone()));
        let _ = service.semibold.set(Some(font.clone()));
        let _ = service.mono.set(Some(font.clone()));
        let _ = service.mono_bold.set(Some(font));
        service
    }

    /// Resolve the exact font used by both measurement and paint. For italic
    /// that is the italic file beside the upright face, or the upright face
    /// itself, which the caller then slants (see [`FontData::is_italic`]).
    pub fn resolve(&self, spec: &FontSpec) -> Option<&FontData> {
        if self.fallback
            && let Some(face) = bundled::find(spec)
        {
            return Some(face);
        }
        let upright = match (&spec.family, heaviness(spec)) {
            (FontFamily::Monospace, 0) => {
                self.mono.get_or_init(load_monospace_system_font).as_ref()
            }
            // Consolas and the others have no Semibold.
            (FontFamily::Monospace, _) => self
                .mono_bold
                .get_or_init(load_monospace_bold_system_font)
                .as_ref()
                .or_else(|| self.mono.get_or_init(load_monospace_system_font).as_ref()),
            (_, 2) => self.bold.get_or_init(load_bold_system_font).as_ref(),
            (_, 1) => self
                .semibold
                .get_or_init(load_semibold_system_font)
                .as_ref()
                .or_else(|| self.bold.get_or_init(load_bold_system_font).as_ref()),
            _ => None,
        }
        .or(self.font.as_ref())?;
        Some(match spec.italic {
            true => upright.italic_face().unwrap_or(upright),
            false => upright,
        })
    }

    /// The glyphs of `text` in `face`, as [`resolve`](Self::resolve) gave it for
    /// `spec`. Measuring and drawing both go through here, so both take a
    /// missing character from the same file. Joiners, variation selectors and
    /// other characters that are never shown yield nothing.
    pub fn glyphs<'a>(
        &'a self,
        spec: &'a FontSpec,
        face: &'a FontData,
        text: &'a str,
        size: f64,
    ) -> impl Iterator<Item = Glyph<'a>> {
        let font = face.as_ref();
        let cmap = font.charmap();
        let metrics = font.glyph_metrics(face.coords()).scale(size as f32);
        let slant = spec.italic && !face.is_italic();
        let weight = heaviness(spec);
        // A monospace family with no bold file, as Menlo is here, or a
        // bundled family with no heavy face.
        let thin = match face.bundled {
            Some(drawn) => drawn < 600 && spec.weight.value() >= 600,
            None => spec.family == FontFamily::Monospace && font.attributes().weight().0 < 600,
        };
        let thicken = if weight > 0 && self.fallback && thin {
            weight
        } else {
            0
        };
        let language = self.language.load(Ordering::Relaxed);
        let single = move |ch: char| {
            let id = cmap.map(ch);
            if id == 0
                && self.fallback
                && !ch.is_control()
                && let Some(found) = fallback::find(ch, language)
            {
                let other = found.face.as_ref();
                let advance = other
                    .glyph_metrics(&[])
                    .scale(size as f32)
                    .advance_width(found.glyph);
                return Glyph {
                    face: found.face,
                    id: found.glyph,
                    advance: f64::from(advance),
                    offset: 0.,
                    slant: spec.italic,
                    thicken: if found.pictorial { 0 } else { weight },
                    color: false,
                };
            }
            Glyph {
                face,
                id,
                advance: f64::from(metrics.advance_width(id)),
                offset: 0.,
                slant,
                thicken,
                color: false,
            }
        };
        let spacing = spec.spacing_at(size);
        // The widest digit, which each of them takes when they are tabular.
        let cell = spec.tabular.then(|| {
            ('0'..='9')
                .map(|digit| f64::from(metrics.advance_width(cmap.map(digit))))
                .fold(0., f64::max)
        });
        let mut rest = text;
        // What is left of an emoji sequence which is not one glyph, last first.
        let mut queued = SmallVec::<[Glyph<'a>; 4]>::new();
        std::iter::from_fn(move || {
            loop {
                if let Some(glyph) = queued.pop() {
                    return Some(glyph);
                }
                let ch = rest.chars().next()?;
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(length) = crate::render::emoji_sequence(rest)
                    && let Some((from, ids)) = self.colour_glyphs(face, &rest[..length])
                {
                    rest = &rest[length..];
                    let metrics = from.as_ref().glyph_metrics(&[]).scale(size as f32);
                    queued.extend(ids.iter().rev().map(|&id| Glyph {
                        face: from,
                        id,
                        advance: f64::from(metrics.advance_width(id)),
                        offset: 0.,
                        slant: false,
                        thicken: 0,
                        color: true,
                    }));
                    continue;
                }
                rest = &rest[ch.len_utf8()..];
                if ch < '\u{AD}' || !fallback::is_ignorable(ch) {
                    let mut glyph = single(ch);
                    if let Some(cell) = cell
                        && ch.is_ascii_digit()
                    {
                        glyph.offset = (cell - glyph.advance) / 2.;
                        glyph.advance = cell;
                    }
                    return Some(glyph);
                }
            }
        })
        .map(move |mut glyph| {
            glyph.advance += spacing;
            glyph
        })
    }

    /// The colour face which draws the emoji `sequence`, and its glyphs: the
    /// app's own face if it has colour, else the system's.
    #[cfg(not(target_arch = "wasm32"))]
    fn colour_glyphs<'a>(
        &self,
        face: &'a FontData,
        sequence: &str,
    ) -> Option<(&'a FontData, emoji::Ids)> {
        let own = emoji::is_colour(face)
            .then(|| emoji::glyphs(face, sequence))
            .flatten();
        if let Some(ids) = own {
            return Some((face, ids));
        }
        let system = self.fallback.then(fallback::colour_face).flatten()?;
        Some((system, emoji::glyphs(system, sequence)?))
    }

    fn measure_with(&self, spec: &FontSpec, text: &str, font_size: f64) -> Size {
        let Some(font_data) = self.resolve(spec) else {
            let char_count = text.chars().count() as f64;
            return Size::new(char_count * char_advance(font_size), font_size * 1.25);
        };

        let px = font_size as f32;
        let metrics = font_data.as_ref().metrics(font_data.coords()).scale(px);
        // The line keeps the chosen face's height, whatever it borrows.
        let width = self
            .glyphs(spec, font_data, text, font_size)
            .map(|glyph| glyph.advance)
            .sum();
        let line_height = (metrics.ascent + metrics.descent + metrics.leading).max(px * 1.2);
        Size::new(width, line_height as f64)
    }
}

impl TextMeasurer for SwashTextMeasurer {
    fn set_language_tag(&mut self, language_tag: Option<&str>) {
        let language = fallback::language(language_tag);
        self.language.store(language, Ordering::Relaxed);
    }

    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.measure_with(&FontSpec::default(), text, font_size)
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        self.measure_with(font, text, font_size)
    }

    fn baseline(&self, font_size: f64, font: &FontSpec) -> Option<f64> {
        let data = self.resolve(font)?;
        let metrics = data.as_ref().metrics(data.coords());
        let metrics = metrics.scale(font_size as f32);
        // A face's line gap goes over the line, where GDI and DirectWrite put
        // it: under it, Consolas and the like would sit high.
        Some(f64::from(metrics.ascent + metrics.leading))
    }
}

/// Returns 7 row bitmasks (bits 4..0 = left..right) for printable ASCII `0x20..=0x7E`.
pub fn glyph_rows(ch: char) -> [u8; 7] {
    match ch {
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '"' => [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '%' => [0x19, 0x1A, 0x04, 0x04, 0x0B, 0x13, 0x00],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '\'' => [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '*' => [0x00, 0x0A, 0x04, 0x1F, 0x04, 0x0A, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00],
        ';' => [0x00, 0x04, 0x00, 0x00, 0x04, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        '\\' => [0x10, 0x08, 0x08, 0x04, 0x02, 0x02, 0x01],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '`' => [0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        'a' => [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F],
        'b' => [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x1E],
        'c' => [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E],
        'd' => [0x01, 0x01, 0x0F, 0x11, 0x11, 0x11, 0x0F],
        'e' => [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E],
        'f' => [0x06, 0x08, 0x1E, 0x08, 0x08, 0x08, 0x08],
        'g' => [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x0E],
        'h' => [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x11],
        'i' => [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E],
        'j' => [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C],
        'k' => [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12],
        'l' => [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'm' => [0x00, 0x00, 0x1A, 0x15, 0x15, 0x15, 0x11],
        'n' => [0x00, 0x00, 0x1E, 0x11, 0x11, 0x11, 0x11],
        'o' => [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E],
        'p' => [0x00, 0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10],
        'q' => [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x01],
        'r' => [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10],
        's' => [0x00, 0x00, 0x0F, 0x10, 0x0E, 0x01, 0x1E],
        't' => [0x08, 0x08, 0x1E, 0x08, 0x08, 0x09, 0x06],
        'u' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D],
        'v' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'w' => [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A],
        'x' => [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11],
        'y' => [0x00, 0x11, 0x11, 0x0F, 0x01, 0x11, 0x0E],
        'z' => [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F],
        '{' => [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '}' => [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08],
        '~' => [0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00],
        '•' => [0x00, 0x00, 0x0E, 0x0E, 0x0E, 0x00, 0x00],
        '▾' => [0x00, 0x00, 0x1F, 0x0E, 0x04, 0x00, 0x00],
        '×' => [0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x00],
        '☰' => [0x00, 0x1F, 0x00, 0x1F, 0x00, 0x1F, 0x00],
        _ => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
    }
}

/// Logical advance width per character for the fallback bitmap font (shared with `SwashTextMeasurer`).
#[inline]
pub fn char_advance(font_size: f64) -> f64 {
    font_size * 0.65
}

#[test]
fn long_and_localized_runs_match_their_logical_advances() {
    let service = SwashTextMeasurer::new(load_default_system_font());
    for spec in [
        FontSpec::default(),
        FontSpec::new(FontFamily::Monospace, FontWeight::Normal),
        FontSpec::new(FontFamily::System, FontWeight::Bold),
    ] {
        for text in [
            "São Paulo".to_owned(),
            "árvore 🐒 東京".to_owned(),
            "Wi".repeat(16000),
        ] {
            let measured = service.measure_text_styled(&text, 13.5, &spec);
            let expected = service
                .resolve(&spec)
                .map(|font| {
                    service
                        .glyphs(&spec, font, &text, 13.5)
                        .map(|glyph| glyph.advance)
                        .sum::<f64>()
                })
                .unwrap_or_else(|| char_advance(13.5) * text.chars().count() as f64);
            assert!((expected - measured.width).abs() < 1e-6);
            assert!(measured.height > 0.);
        }
    }
}

#[test]
fn semibold_uses_its_own_face_and_loads_only_when_asked() {
    let service = SwashTextMeasurer::new(load_default_system_font());
    let spec = |weight| FontSpec::new(FontFamily::System, weight);
    for weight in [FontWeight::Normal, FontWeight::Bold] {
        service.measure_text_styled("Settings", 14., &spec(weight));
    }
    assert!(service.semibold.get().is_none(), "Semibold loaded unasked");
    let width = |weight| {
        service
            .measure_text_styled("Quarterly revenue 0123456789", 40., &spec(weight))
            .width
    };
    let (normal, semibold, bold) = (
        width(FontWeight::Normal),
        width(FontWeight::Semibold),
        width(FontWeight::Bold),
    );
    if std::path::Path::new(r"C:\Windows\Fonts\seguisb.ttf").exists() {
        assert!(
            normal < semibold && semibold < bold,
            "{normal} {semibold} {bold}"
        );
    }
}

#[test]
fn missing_semibold_face_measures_and_draws_bold() {
    let service = SwashTextMeasurer::new(load_default_system_font());
    let _ = service.semibold.set(None);
    let semibold = FontSpec::new(FontFamily::System, FontWeight::Semibold);
    let bold = FontSpec::new(FontFamily::System, FontWeight::Bold);
    assert_eq!(
        service.resolve(&semibold).map(|font| font.as_ref().key),
        service.resolve(&bold).map(|font| font.as_ref().key)
    );
}

#[test]
fn italic_uses_the_italic_file_and_a_supplied_face_is_kept() {
    let service = SwashTextMeasurer::new(load_default_system_font());
    let spec = FontSpec::default();
    for spec in [spec.clone().italic(), spec.clone(), spec.clone().italic()] {
        let face = service.resolve(&spec);
        if cfg!(target_os = "windows") {
            assert_eq!(face.map(FontData::is_italic), Some(spec.italic), "{spec:?}");
        }
    }
    let Some(face) = load_default_system_font() else {
        return;
    };
    let pinned = SwashTextMeasurer::pinned(FontData::from_bytes(face.bytes.to_vec()).unwrap());
    let italic = spec.italic();
    assert_eq!(
        pinned.resolve(&italic).map(FontData::is_italic),
        Some(false)
    );
}

/// A desktop without any of these draws no text at all.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn the_system_has_a_font_for_each_role() {
    assert!(load_default_system_font().is_some(), "default");
    assert!(load_bold_system_font().is_some(), "bold");
    assert!(load_monospace_system_font().is_some(), "monospace");
}
