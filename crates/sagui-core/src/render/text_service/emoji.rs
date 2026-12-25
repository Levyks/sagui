//! Colour emoji: the glyphs a colour face draws a sequence with, and their
//! images.
use super::{FontData, gsub};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;
use std::sync::{LazyLock, Mutex};
use swash::scale::image::{Content, Image};
use swash::scale::{ScaleContext, Scaler};
use swash::tag_from_bytes;
use swash::zeno::Placement;

pub(super) type Ids = SmallVec<[u16; 4]>;

/// Where colour bitmaps are drawn. The emoji font of Windows has outlines, so
/// applications there are spared the PNG decoder.
const BITMAPS: bool = cfg!(any(test, not(windows)));

/// Whether the face has glyphs in colour.
pub(super) fn is_colour(face: &FontData) -> bool {
    let font = face.as_ref();
    let tags: &[&[u8; 4]] = if BITMAPS {
        &[b"COLR", b"CBDT", b"sbix"]
    } else {
        &[b"COLR"]
    };
    tags.iter()
        .any(|tag| font.table(tag_from_bytes(tag)).is_some())
}

/// The colour image of a glyph at `size` pixels to the em, 4 bytes a pixel with
/// straight alpha. `None` when the glyph has no colour.
pub fn color_glyph(scale: &mut ScaleContext, face: &FontData, id: u16, size: f32) -> Option<Image> {
    #[cfg(any(
        test,
        all(unix, not(target_os = "android"), not(target_vendor = "apple"))
    ))]
    if let Some(image) = super::colr::image(scale, face, id, size) {
        return Some(image);
    }
    let mut scaler = scale.builder(face.as_ref()).size(size).build();
    layered(&mut scaler, face, id).or_else(|| bitmap(&mut scaler, id))
}

#[cfg(any(test, not(windows)))]
fn bitmap(scaler: &mut Scaler, id: u16) -> Option<Image> {
    let image = scaler.scale_color_bitmap(id, swash::scale::StrikeWith::BestFit);
    image.filter(|image| image.content == Content::Color)
}

#[cfg(not(any(test, not(windows))))]
fn bitmap(_: &mut Scaler, _: u16) -> Option<Image> {
    None
}

/// No emoji has this many layers, or is this large in pixels; a damaged font may
/// say so.
const LAYERS: u16 = 1024;
const SIDE: i32 = 4096;

/// The layers of a `COLR` version 0 glyph, painted over each other.
///
/// `swash` would do this too, but asking its renderer for color brings the
/// bitmap code into every build. Each layer is drawn here as text is.
fn layered(scaler: &mut Scaler, face: &FontData, id: u16) -> Option<Image> {
    let font = face.as_ref();
    let colr = font.table(tag_from_bytes(b"COLR"))?;
    let short = |at: usize| Some(u16::from_be_bytes(*colr.get(at..)?.first_chunk()?));
    let long = |at: usize| Some(u32::from_be_bytes(*colr.get(at..)?.first_chunk()?) as usize);
    let (bases, records) = (long(4)?, long(8)?);
    let base = (0..usize::from(short(2)?))
        .map(|i| bases.saturating_add(6 * i))
        .find(|&at| short(at) == Some(id))?;
    let first = usize::from(short(base + 2)?);
    let count = short(base + 4)?.min(LAYERS);
    let palette = font.color_palettes().next()?;
    let mut layers = Vec::new();
    let mut held = 0;
    for i in first..first + usize::from(count) {
        let at = records.saturating_add(4 * i);
        let mask = super::outline_glyph(scaler, short(at)?, None, 0.)?;
        held += mask.data.len();
        if held > (SIDE * SIDE) as usize {
            return None;
        }
        // A layer without a color of its own takes a gray, as in `swash`.
        let index = short(at.saturating_add(2))?;
        let color = (index < palette.len()).then(|| palette.get(index));
        layers.push((mask, color.unwrap_or([128, 128, 128, 255])));
    }
    let inked = || {
        layers
            .iter()
            .map(|(mask, _)| mask.placement)
            .filter(|p| p.width > 0 && p.height > 0)
    };
    let left = inked().map(|p| p.left).min()?;
    let top = inked().map(|p| p.top).max()?;
    let right = inked()
        .map(|p| p.left.saturating_add_unsigned(p.width))
        .max()?;
    let bottom = inked()
        .map(|p| p.top.saturating_sub_unsigned(p.height))
        .min()?;
    let (width, height) = (right.saturating_sub(left), top.saturating_sub(bottom));
    if width > SIDE || height > SIDE {
        return None;
    }
    let (width, height) = (width as u32, height as u32);
    let mut data = vec![0; width as usize * height as usize * 4];
    for (mask, [r, g, b, alpha]) in &layers {
        let place = mask.placement;
        let rows = mask.data.chunks_exact((place.width as usize).max(1));
        for (y, row) in ((top - place.top) as usize..).zip(rows) {
            let start = y * width as usize + (place.left - left) as usize;
            for (pixel, &covered) in data[start * 4..].as_chunks_mut::<4>().0.iter_mut().zip(row) {
                let over = u32::from(covered) * u32::from(*alpha) / 255;
                let under = u32::from(pixel[3]) * (255 - over) / 255;
                if over + under == 0 {
                    continue;
                }
                for (old, new) in pixel.iter_mut().zip([r, g, b]) {
                    let mixed = u32::from(*new) * over + u32::from(*old) * under;
                    *old = (mixed / (over + under)) as u8;
                }
                pixel[3] = (over + under) as u8;
            }
        }
    }
    let mut image = Image::new();
    image.content = Content::Color;
    image.placement = Placement {
        left,
        top,
        width,
        height,
    };
    image.data = data;
    Some(image)
}

/// What each face made of each sequence, so that no frame reads the tables
/// again.
type Cache = FxHashMap<(u64, Box<str>), Option<Ids>>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

/// The glyphs `face` draws `sequence` with: one where the face joins it, its
/// parts where it does not, and `None` when the face has no colour glyph for
/// the emoji it begins with.
pub(super) fn glyphs(face: &FontData, sequence: &str) -> Option<Ids> {
    let key = (face.as_ref().key.value(), Box::from(sequence));
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = cache.get(&key) {
        return found.clone();
    }
    let found = join(face, sequence);
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(key, found.clone());
    found
}

/// Longer sequences than any emoji are cut here.
const LONGEST: usize = 32;

fn join(face: &FontData, sequence: &str) -> Option<Ids> {
    let font = face.as_ref();
    let cmap = font.charmap();
    let gsub = font.table(tag_from_bytes(b"GSUB")).unwrap_or_default();
    let mut scale = ScaleContext::new();
    let mut drawn = |id| id != 0 && color_glyph(&mut scale, face, id, 16.0).is_some();
    let ligated = |skip_selector: bool| {
        let mut run: gsub::Run = sequence
            .chars()
            .take(LONGEST)
            .filter(|&ch| !(skip_selector && ch == '\u{FE0F}'))
            .map(|ch| cmap.map(ch))
            .collect();
        gsub::ligate(gsub, &mut run);
        run
    };
    // Some fonts list their ligatures with U+FE0F and some without.
    let whole = ligated(false);
    if let [one] = whole[..]
        && drawn(one)
    {
        return Some(SmallVec::from_slice(&[one]));
    }
    let parts = ligated(true);
    if !drawn(*parts.first()?) {
        return None;
    }
    // A joiner left over has nothing to show.
    let joiner = cmap.map('\u{200D}');
    Some(
        parts
            .into_iter()
            .filter(|&id| id != joiner && drawn(id))
            .collect(),
    )
}

#[cfg(test)]
mod test_font {
    include!("test_font.rs");
}

#[cfg(test)]
mod tests {
    use super::super::{SwashTextMeasurer, TextMeasurer};
    use super::*;
    use crate::style::FontSpec;

    fn face(colour: bool) -> FontData {
        FontData::from_bytes(test_font::font(colour)).expect("the test font")
    }

    /// The glyph ids of `text` in the test font, and whether each is in colour.
    fn shown(colour: bool, text: &str) -> Vec<(u16, bool)> {
        let service = SwashTextMeasurer::pinned(face(colour));
        let spec = FontSpec::default();
        let face = service.resolve(&spec).unwrap();
        let glyphs = service.glyphs(&spec, face, text, 20.);
        glyphs.map(|g| (g.id, g.color)).collect()
    }

    #[test]
    fn layers_of_a_colr_glyph_are_drawn_in_their_colour() {
        let face = FontData::from_bytes(test_font::colr_font()).expect("the test font");
        let mut scale = ScaleContext::new();
        let image = color_glyph(&mut scale, &face, 4, 64.0).expect("a colour glyph");
        let place = image.placement;
        assert_eq!(place.left, 0);
        assert!(place.width >= 79 && place.top >= 59 && place.height >= 75);
        let middle = (place.height / 2 * place.width + place.width / 2) as usize * 4;
        assert_eq!(image.data[middle..middle + 4], [255, 0, 0, 255]);
        assert!(color_glyph(&mut scale, &face, 5, 64.0).is_none());
    }

    #[test]
    fn a_sequence_becomes_its_ligature() {
        assert_eq!(shown(true, "👍🏽"), [(4, true)]);
        // Through the extension lookup, with U+FE0F left out.
        assert_eq!(shown(true, "1\u{FE0F}\u{20E3}"), [(8, true)]);
        assert_eq!(shown(true, "😀👍"), [(1, true), (2, true)]);
        assert_eq!(shown(true, "❤\u{FE0F}"), [(9, true)]);
    }

    #[test]
    fn what_a_font_does_not_join_shows_its_parts() {
        assert_eq!(shown(true, "👍\u{200D}😀"), [(2, true), (1, true)]);
    }

    #[test]
    fn text_presentation_is_not_coloured() {
        assert_eq!(shown(true, "❤"), [(9, false)]);
        assert_eq!(shown(true, "😀\u{FE0E}"), [(1, false)]);
        assert_eq!(shown(true, "1"), [(6, false)]);
    }

    #[test]
    fn a_font_without_colour_draws_each_character_as_before() {
        assert_eq!(shown(false, "👍🏽"), [(2, false), (3, false)]);
        assert_eq!(shown(false, "1\u{FE0F}\u{20E3}"), [(6, false), (7, false)]);
    }

    #[test]
    fn what_is_measured_is_what_is_drawn() {
        let service = SwashTextMeasurer::pinned(face(true));
        let spec = FontSpec::default();
        let font = service.resolve(&spec).unwrap();
        let text = "1\u{FE0F}\u{20E3} 👍🏽👍\u{200D}😀";
        let drawn: f64 = service
            .glyphs(&spec, font, text, 20.)
            .map(|g| g.advance)
            .sum();
        assert!(drawn > 0.);
        assert_eq!(service.measure_text(text, 20.).width, drawn);
    }

    #[test]
    fn a_colour_glyph_has_its_own_cache_entry() {
        let service = SwashTextMeasurer::pinned(face(true));
        let spec = FontSpec::default();
        let font = service.resolve(&spec).unwrap();
        let size = |text| {
            let glyph = service.glyphs(&spec, font, text, 20.).next().unwrap();
            glyph.cache_size(20.)
        };
        assert_ne!(size("❤"), size("❤\u{FE0F}"));
    }

    #[test]
    fn the_image_is_the_bitmap_at_the_size_asked() {
        let mut scale = ScaleContext::new();
        let image = color_glyph(&mut scale, &face(true), 4, 20.).expect("colour");
        assert!(
            (20..=28).contains(&image.placement.width),
            "{}",
            image.placement.width
        );
        assert_eq!(image.data[..4], [255, 0, 0, 255]);
        assert!(color_glyph(&mut scale, &face(true), 0, 20.).is_none());
    }

    /// The tables of `data` at every length, then with each byte wrong.
    #[test]
    fn a_cut_off_or_wrong_gsub_is_harmless() {
        let whole = face(true);
        let gsub = whole
            .as_ref()
            .table(tag_from_bytes(b"GSUB"))
            .unwrap()
            .to_vec();
        let joined = |table: &[u8]| {
            for start in [[2, 3], [6, 7]] {
                let mut run = gsub::Run::from_slice(&start);
                gsub::ligate(table, &mut run);
                assert!(!run.is_empty() && run.len() <= 2);
            }
        };
        for length in 0..=gsub.len() {
            joined(&gsub[..length]);
        }
        for at in 0..gsub.len() {
            for value in [0, 1, 4, 7, 0x7F, 0xFF] {
                let mut wrong = gsub.clone();
                wrong[at] = value;
                joined(&wrong);
            }
        }
    }

    #[test]
    fn counts_which_are_far_too_high_end_the_work() {
        // Every offset leads back into a table of large numbers.
        let mut table = vec![0xFF; 1 << 17];
        table[8..10].copy_from_slice(&[0, 16]);
        for (at, value) in [(16, 0xFFFF_u16), (18, 0), (0, 4), (4, 0xFFFF)] {
            table[at..at + 2].copy_from_slice(&value.to_be_bytes());
        }
        let mut run = gsub::Run::from_slice(&[1; 16]);
        gsub::ligate(&table, &mut run);
        let zeros = vec![0; 1 << 17];
        gsub::ligate(&zeros, &mut run);
    }

    /// Wrong bytes in the tables only colour emoji read. `swash` reads them
    /// with bounds checks but plain arithmetic, so a wrong `CBLC` trips the
    /// overflow checks of a debug build inside it; that table is tried only
    /// without them. (The same holds for its character map in any text.)
    #[test]
    fn wrong_bitmap_tables_are_harmless() {
        let bytes = test_font::font(true);
        let tables = face(true);
        let location = (!cfg!(debug_assertions)).then_some(b"CBLC");
        for tag in [b"CBDT"].into_iter().chain(location) {
            let table = tables.as_ref().table(tag_from_bytes(tag)).unwrap();
            let begin = table.as_ptr() as usize - tables.as_ref().data.as_ptr() as usize;
            // The pictures are long and alike, so only their first bytes.
            for at in begin..begin + table.len().min(200) {
                for value in [0, 1, 0x7F, 0xFF] {
                    let mut wrong = bytes.clone();
                    wrong[at] = value;
                    if let Some(face) = FontData::from_bytes(wrong) {
                        glyphs(&face, "👍🏽");
                    }
                }
            }
        }
    }
}
