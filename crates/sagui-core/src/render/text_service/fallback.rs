//! The system files asked for a character that the chosen face lacks. Each is
//! read the first time a character needs it and then kept for the process.
use super::FontData;
use rustc_hash::FxHashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use swash::scale::ScaleContext;

/// Which forms of the shared Han characters the language wants.
pub(super) const OTHER: u8 = 0;
const JAPANESE: u8 = 1;
const TRADITIONAL: u8 = 2;
const KOREAN: u8 = 3;

const SC: usize = 0;
const TC: usize = 1;
const JA: usize = 2;
const KO: usize = 3;
const SYMBOL: usize = 4;
const EMOJI: usize = 5;
const THAI: usize = 6;
/// For an app whose own font lacks letters that the system's has.
const TEXT: usize = 7;
/// Emoji in colour, asked only for emoji presentation.
#[cfg(not(target_arch = "wasm32"))]
const COLOUR: usize = 8;

/// The first of these files that can be read serves as the face.
#[cfg(target_os = "windows")]
const FILES: [&[&str]; 9] = [
    &[r"C:\Windows\Fonts\msyh.ttc", r"C:\Windows\Fonts\simsun.ttc"],
    &[
        r"C:\Windows\Fonts\msjh.ttc",
        r"C:\Windows\Fonts\mingliu.ttc",
    ],
    &[
        r"C:\Windows\Fonts\YuGothR.ttc",
        r"C:\Windows\Fonts\msgothic.ttc",
    ],
    &[
        r"C:\Windows\Fonts\malgun.ttf",
        r"C:\Windows\Fonts\gulim.ttc",
    ],
    &[r"C:\Windows\Fonts\seguisym.ttf"],
    &[r"C:\Windows\Fonts\seguiemj.ttf"],
    &[
        r"C:\Windows\Fonts\LeelawUI.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ],
    &[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ],
    &[r"C:\Windows\Fonts\seguiemj.ttf"],
];
/// Never run. PingFang serves both Chinese forms, so it is listed once.
#[cfg(target_os = "macos")]
const FILES: [&[&str]; 9] = [
    &[
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
    ],
    &[],
    &["/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc"],
    &["/System/Library/Fonts/AppleSDGothicNeo.ttc"],
    &["/System/Library/Fonts/Apple Symbols.ttf"],
    &[],
    &[
        "/System/Library/Fonts/Thonburi.ttc",
        "/System/Library/Fonts/Supplemental/Thonburi.ttc",
    ],
    &[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ],
    &["/System/Library/Fonts/Apple Color Emoji.ttc"],
];
/// Noto Sans CJK holds every Han form in one file, a face for each; see
/// [`face_index`].
#[cfg(not(any(target_os = "windows", target_os = "macos", target_arch = "wasm32")))]
const NOTO_CJK: &[&str] = &[
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
];
#[cfg(not(any(target_os = "windows", target_os = "macos", target_arch = "wasm32")))]
const FILES: [&[&str]; 9] = [
    NOTO_CJK,
    NOTO_CJK,
    NOTO_CJK,
    NOTO_CJK,
    &[
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/noto/NotoEmoji-Regular.ttf",
        "/usr/share/fonts/noto/NotoEmoji-Regular.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansThai-Regular.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
        "/usr/share/fonts/noto/NotoColorEmoji.ttf",
        "/usr/share/fonts/google-noto-color-emoji-fonts/NotoColorEmoji.ttf",
        "/usr/share/fonts/google-noto-color-emoji-fonts/Noto-COLRv1.ttf",
        "/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf",
    ],
];
/// A browser has no files to read.
#[cfg(target_arch = "wasm32")]
const FILES: [&[&str]; 9] = [&[]; 9];

/// Which face of a slot's file to use.
#[cfg(not(any(target_os = "windows", target_os = "macos", target_arch = "wasm32")))]
fn face_index(slot: usize) -> usize {
    // The order of the faces in NotoSansCJK: JP, KR, SC, TC, HK.
    match slot {
        SC => 2,
        TC => 3,
        KO => 1,
        _ => 0,
    }
}
#[cfg(any(target_os = "windows", target_os = "macos", target_arch = "wasm32"))]
fn face_index(_: usize) -> usize {
    0
}

/// The file is large and serves four slots, so it is read once.
fn read(path: &str) -> Option<Arc<[u8]>> {
    static SHARED: Mutex<Option<Arc<[u8]>>> = Mutex::new(None);
    if !path.ends_with("NotoSansCJK-Regular.ttc") {
        return Some(std::fs::read(path).ok()?.into());
    }
    let mut shared = SHARED.lock().ok()?;
    if shared.is_none() {
        *shared = Some(std::fs::read(path).ok()?.into());
    }
    shared.clone()
}

static FACES: [OnceLock<Option<FontData>>; 9] = [const { OnceLock::new() }; 9];

fn face(slot: usize) -> Option<&'static FontData> {
    FACES[slot]
        .get_or_init(|| {
            FILES[slot]
                .iter()
                .find_map(|path| FontData::from_index(read(path)?, face_index(slot)))
        })
        .as_ref()
}

/// The system's colour emoji face, if it has one.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn colour_face() -> Option<&'static FontData> {
    // Windows has one file for both, which is then read once.
    let slot = if FILES[COLOUR] == FILES[EMOJI] {
        EMOJI
    } else {
        COLOUR
    };
    face(slot).filter(|face| super::emoji::is_colour(face))
}

pub(super) fn language(tag: Option<&str>) -> u8 {
    let mut parts = tag.unwrap_or_default().split(['-', '_']);
    match parts.next() {
        Some("ja") => JAPANESE,
        Some("ko") => KOREAN,
        Some("zh") if parts.any(|p| matches!(p, "TW" | "HK" | "MO" | "Hant")) => TRADITIONAL,
        _ => OTHER,
    }
}

/// Characters that take no room and draw nothing, such as joiners and
/// variation selectors.
pub(super) fn is_ignorable(ch: char) -> bool {
    matches!(ch,
        '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}'..='\u{1160}' | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{FFA0}' | '\u{FFF0}'..='\u{FFF8}' | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
}

fn is_kana(ch: char) -> bool {
    matches!(ch, '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9F}')
}

/// The faces to ask for `ch`, best first. Only files that may hold it are
/// listed, so that a character does not pull in files that cannot help.
fn route(ch: char, language: u8) -> &'static [usize] {
    let han: &[usize] = match language {
        JAPANESE => &[JA, SC, TC, KO],
        TRADITIONAL => &[TC, SC, JA, KO],
        KOREAN => &[KO, SC, TC, JA],
        _ => &[SC, TC, JA, KO],
    };
    match ch {
        // Arabic and Hebrew need shaping and right to left, which are not here.
        '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}' => &[],
        '\u{E00}'..='\u{E7F}' => &[THAI],
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7FF}' => &[KO],
        '\u{2E80}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE10}'..='\u{FE4F}'
        | '\u{FF00}'..='\u{FFEF}'
        | '\u{20000}'..='\u{3FFFF}' => han,
        '\u{2190}'..='\u{2BFF}' | '\u{1F000}'..='\u{1FAFF}' => &[SYMBOL, EMOJI, SC],
        _ => &[SYMBOL, TEXT],
    }
}

/// Whether a colour font also has a shape that can be drawn in one colour.
fn has_outline(font: &FontData, glyph: u16) -> bool {
    ScaleContext::new()
        .builder(font.as_ref())
        .build()
        .scale_outline(glyph)
        .is_some_and(|outline| !outline.points().is_empty())
}

#[derive(Clone, Copy)]
pub(super) struct Found {
    pub face: &'static FontData,
    pub glyph: u16,
    /// Symbols and emoji are not thickened for bold.
    pub pictorial: bool,
}

fn ask(slot: usize, ch: char) -> Option<Found> {
    let face = face(slot)?;
    let glyph = face.as_ref().charmap().map(ch);
    let usable = glyph != 0 && (slot != EMOJI || has_outline(face, glyph));
    usable.then_some(Found {
        face,
        glyph,
        pictorial: matches!(slot, SYMBOL | EMOJI),
    })
}

/// What each character found, misses included, so that no frame searches twice.
type Cache = FxHashMap<(char, u8), Option<Found>>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

pub(super) fn find(ch: char, language: u8) -> Option<Found> {
    let search = || route(ch, language).iter().find_map(|&slot| ask(slot, ch));
    // Kana take a Japanese face once one has been read, so are not remembered.
    if is_kana(ch) {
        let japanese = FACES[JA].get().is_some_and(Option::is_some);
        return japanese.then(|| ask(JA, ch)).flatten().or_else(search);
    }
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *cache.entry((ch, language)).or_insert_with(search)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_picks_the_han_forms() {
        for (tag, first) in [
            ("ja-JP", JA),
            ("zh-CN", SC),
            ("zh-TW", TC),
            ("zh-HK", TC),
            ("zh-Hant-TW", TC),
            ("ko-KR", KO),
            ("en-US", SC),
        ] {
            assert_eq!(route('直', language(Some(tag)))[0], first, "{tag}");
        }
        assert_eq!(route('直', language(None))[0], SC);
    }

    #[test]
    fn a_character_asks_only_files_that_may_hold_it() {
        assert_eq!(route('ก', JAPANESE), [THAI]);
        assert_eq!(route('설', OTHER), [KO]);
        assert_eq!(route('😀', OTHER)[..2], [SYMBOL, EMOJI]);
        assert!(route('م', OTHER).is_empty());
        assert!(is_ignorable('\u{200D}') && is_ignorable('\u{FE0F}'));
        assert!(!is_ignorable('a') && !is_ignorable(' '));
    }

    #[test]
    fn kana_keep_to_a_japanese_face_once_one_is_read() {
        if face(JA).is_none() {
            eprintln!("skipped: no Japanese font on this machine");
            return;
        }
        let kana = find('の', OTHER).expect("a face with kana");
        assert!(std::ptr::eq(kana.face, face(JA).unwrap()));
    }

    #[test]
    fn a_miss_is_remembered() {
        assert!(find('\u{10FFFD}', OTHER).is_none());
        let cache = CACHE.lock().unwrap();
        assert!(matches!(cache.get(&('\u{10FFFD}', OTHER)), Some(None)));
    }
}

/// The shared Han characters take the shapes of the language.
#[cfg(all(test, target_os = "linux"))]
#[test]
fn chinese_and_japanese_get_their_own_forms() {
    let (Some(chinese), Some(japanese)) = (find('直', OTHER), find('直', JAPANESE)) else {
        return;
    };
    assert_ne!(chinese.face.offset, japanese.face.offset);
}
