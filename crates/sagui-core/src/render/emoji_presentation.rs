//! What is shown as a colour emoji and what as text, the same for every
//! renderer. The table is `Emoji_Presentation` of Unicode 16.0.

const RANGES: [(u32, u32); 80] = [
    (0x231A, 0x231B),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x1F004, 0x1F004),
    (0x1F0CF, 0x1F0CF),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1E6, 0x1F1FF),
    (0x1F201, 0x1F201),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F236),
    (0x1F238, 0x1F23A),
    (0x1F250, 0x1F251),
    (0x1F300, 0x1F320),
    (0x1F32D, 0x1F335),
    (0x1F337, 0x1F37C),
    (0x1F37E, 0x1F393),
    (0x1F3A0, 0x1F3CA),
    (0x1F3CF, 0x1F3D3),
    (0x1F3E0, 0x1F3F0),
    (0x1F3F4, 0x1F3F4),
    (0x1F3F8, 0x1F43E),
    (0x1F440, 0x1F440),
    (0x1F442, 0x1F4FC),
    (0x1F4FF, 0x1F53D),
    (0x1F54B, 0x1F54E),
    (0x1F550, 0x1F567),
    (0x1F57A, 0x1F57A),
    (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A4),
    (0x1F5FB, 0x1F64F),
    (0x1F680, 0x1F6C5),
    (0x1F6CC, 0x1F6CC),
    (0x1F6D0, 0x1F6D2),
    (0x1F6D5, 0x1F6D7),
    (0x1F6DC, 0x1F6DF),
    (0x1F6EB, 0x1F6EC),
    (0x1F6F4, 0x1F6FC),
    (0x1F7E0, 0x1F7EB),
    (0x1F7F0, 0x1F7F0),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1FA70, 0x1FA7C),
    (0x1FA80, 0x1FA89),
    (0x1FA8F, 0x1FAC6),
    (0x1FACE, 0x1FADC),
    (0x1FADF, 0x1FAE9),
    (0x1FAF0, 0x1FAF8),
];

/// Whether `ch` is an emoji by default. A text symbol such as ✔ or ❤ is not;
/// it takes U+FE0F to become one.
pub fn is_emoji_presentation(ch: char) -> bool {
    let code = u32::from(ch);
    // The usual text is below the first of them.
    code >= 0x231A
        && RANGES
            .binary_search_by(|&(first, last)| {
                if last < code {
                    std::cmp::Ordering::Less
                } else if first > code {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
}

#[test]
fn text_symbols_are_not_emoji_by_default() {
    assert!("😀⚡⌚❗✅⭐🇧".chars().all(is_emoji_presentation));
    assert!(
        !"a1#©®™✓✔✖★☀☎⚠❤▶↔ℹ✂✈\u{FE0F}\u{200D}"
            .chars()
            .any(is_emoji_presentation)
    );
}

/// The length in bytes of the emoji sequence at the start of `text`: an emoji,
/// by default or through U+FE0F, with what joins it (skin tone, keycap, the
/// second letter of a flag, tags, U+200D and what follows it). `None` for text,
/// which a symbol such as ✔ or a digit is on its own.
pub fn emoji_sequence(text: &str) -> Option<usize> {
    let mut chars = text.chars();
    let first = chars.next()?;
    let next = chars.next();
    let asked = next == Some('\u{FE0F}');
    if first < '\u{A9}' {
        // Only the keycaps.
        let keycap = matches!(first, '0'..='9' | '#' | '*') && asked;
        return (keycap && chars.next() == Some('\u{20E3}')).then_some(7);
    }
    if !(asked || is_emoji_presentation(first) && next != Some('\u{FE0E}')) {
        return None;
    }
    let regional = |ch| ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch);
    // A third regional indicator begins the next flag.
    let mut second = regional(first);
    let mut joined = false;
    let mut len = first.len_utf8();
    for ch in text[len..].chars() {
        let flag = second && regional(ch);
        let part = matches!(ch, '\u{FE0F}' | '\u{20E3}' | '\u{200D}')
            || matches!(ch, '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}');
        if !(part || joined || flag) {
            break;
        }
        second &= !flag;
        joined = ch == '\u{200D}';
        len += ch.len_utf8();
    }
    Some(len)
}

#[test]
fn a_sequence_ends_where_the_emoji_does() {
    for (text, first) in [
        ("😀😀", "😀"),
        ("👍🏽 a", "👍🏽"),
        ("👨\u{200D}👩\u{200D}👧!", "👨\u{200D}👩\u{200D}👧"),
        ("🇧🇷🇺🇸", "🇧🇷"),
        ("1\u{FE0F}\u{20E3}2", "1\u{FE0F}\u{20E3}"),
        ("❤\u{FE0F}❤", "❤\u{FE0F}"),
    ] {
        assert_eq!(emoji_sequence(text), Some(first.len()), "{text:?}");
    }
    for text in ["", "a", "1", "1\u{FE0F}", "❤", "✔ ", "😀\u{FE0E}"] {
        assert_eq!(emoji_sequence(text), None, "{text:?}");
    }
}
