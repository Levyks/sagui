//! Which parts of a string Direct2D draws as colour emoji. Its colour font
//! support is all or nothing for a draw call, and would also colour text
//! symbols such as ✔ and ❤, so those parts are found here. The measurer and the
//! renderer both use it.
use sagui_core::render::is_emoji_presentation;

/// One emoji sequence, in UTF-16 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EmojiRange {
    pub start: u32,
    pub len: u32,
    /// Made an emoji by U+FE0F. The text font has many of these characters, so
    /// the emoji font has to be asked for by name.
    pub asked: bool,
}

/// The emoji of `text`, or `None` when it has none and is drawn as always. A
/// character belongs to a range or not by what follows it alone, so a prefix of
/// a string is measured as it is drawn.
pub(crate) fn emoji_ranges(text: &str) -> Option<Vec<EmojiRange>> {
    // The usual string has neither emoji nor U+FE0F, which are all above this.
    if !text.chars().any(|ch| ch >= '\u{2000}') {
        return None;
    }
    let mut ranges = Vec::new();
    let mut chars = text.chars().peekable();
    let mut at = 0;
    while let Some(ch) = chars.next() {
        let start = at;
        at += ch.len_utf16() as u32;
        let next = chars.peek().copied();
        // Digits with U+FE0F are left alone: Direct2D has no colour for them.
        let asked = next == Some('\u{FE0F}') && ch >= '\u{A9}';
        if !(asked || is_emoji_presentation(ch) && next != Some('\u{FE0E}')) {
            continue;
        }
        let mut regional = ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch);
        let mut joined = false;
        while let Some(&ch) = chars.peek() {
            let flag = regional && ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch);
            let part = matches!(ch, '\u{FE0F}' | '\u{20E3}' | '\u{200D}')
                || matches!(ch, '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}');
            if !(part || joined || flag) {
                break;
            }
            // A third regional indicator begins the next flag.
            regional &= !flag;
            joined = ch == '\u{200D}';
            chars.next();
            at += ch.len_utf16() as u32;
        }
        ranges.push(EmojiRange {
            start,
            len: at - start,
            asked: asked && !is_emoji_presentation(ch),
        });
    }
    (!ranges.is_empty()).then_some(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(u32, u32, bool)> {
        let ranges = emoji_ranges(text).unwrap_or_default();
        ranges.iter().map(|r| (r.start, r.len, r.asked)).collect()
    }

    #[test]
    fn text_symbols_alone_take_the_usual_path() {
        for text in [
            "",
            "Done 100% ©",
            "✔ Done",
            "⚠ Warning",
            "❤",
            "★ ☀ ☎ ▶ ↔ ™",
            "✔\u{FE0E}",
            "😀\u{FE0E}",
            "1\u{FE0F}\u{20E3}",
        ] {
            assert_eq!(emoji_ranges(text), None, "{text:?}");
        }
    }

    #[test]
    fn each_emoji_sequence_is_one_range() {
        assert_eq!(found("✔ 😀 x"), [(2, 2, false)]);
        assert_eq!(found("a❤\u{FE0F}b"), [(1, 2, true)]);
        assert_eq!(found("❗"), [(0, 1, false)]);
        assert_eq!(found("👍🏽!"), [(0, 4, false)]);
        assert_eq!(found("👨\u{200D}👩\u{200D}👧"), [(0, 8, false)]);
        assert_eq!(found("🇧🇷🇺🇸"), [(0, 4, false), (4, 4, false)]);
        assert_eq!(found("🤷\u{200D}♀\u{FE0F}"), [(0, 5, false)]);
    }
}
