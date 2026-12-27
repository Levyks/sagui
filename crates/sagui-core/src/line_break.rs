//! Where a line of text may end. One set of rules for everything that wraps.
//!
//! Positions count chars: position `i` is between char `i - 1` and char `i`. Breaking a
//! line never adds or changes a character.

use std::ops::Range;

// How good a place a position is to end a line, worse first.
/// Inside a grapheme, or next to a no-break character.
const NEVER: u8 = 0;
/// Only when nothing else fits: punctuation would start or end a line wrongly.
const FORCED: u8 = 1;
/// Between two letters of a word that is too long for a line.
const LETTER: u8 = 2;
/// After the punctuation of a path or an address, inside such a word.
const PUNCTUATION: u8 = 3;
/// Between words.
const WORD: u8 = 4;

/// The fewest chars worth leaving on their own side of a place inside a word.
const PIECE: usize = 3;

/// Whitespace that a line may end at: all of it but the no-break spaces.
pub fn is_break_space(c: char) -> bool {
    c.is_whitespace() && !no_break(c) || c == '\u{200b}'
}

fn no_break(c: char) -> bool {
    matches!(
        c,
        '\u{a0}' | '\u{2007}' | '\u{2011}' | '\u{202f}' | '\u{2060}' | '\u{feff}'
    )
}

/// Chinese characters, kana and their punctuation: a line may end between any two. Korean
/// is not here, so that it breaks at its spaces.
fn ideographic(c: char) -> bool {
    matches!(
        u32::from(c),
        0x2E80..=0x312F
            | 0x3190..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF9F
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFD
    )
}

/// Whether `c` is a letter, or close enough for the places around a hyphen. The standard
/// library's answer needs a table that every app would then carry.
fn letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || matches!(u32::from(c), 0xC0..=0x1FFF | 0x2C00..=0x2DFF | 0xAC00..=0xD7AF)
            && !matches!(c, '×' | '÷')
}

/// `str::contains` with a char would add a substring search to every app.
fn has(set: &str, c: char) -> bool {
    set.chars().any(|one| one == c)
}

/// Closing punctuation, small kana and marks that do not start a line.
fn starts_no_line(c: char) -> bool {
    has(
        "、。，．・：；？！）］｝〕〉》」』】〙〗｠’”»‥…ー々〻ゝゞヽヾ\
     ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ｡｣､･ｧｨｩｪｫｬｭｮｯｰﾞﾟ％",
        c,
    ) || ('\u{31f0}'..='\u{31ff}').contains(&c)
}

/// Opening punctuation, which does not end a line.
fn ends_no_line(c: char) -> bool {
    has("（［｛〔〈《「『【〘〖｟‘“«｢", c)
}

/// What a long word such as a path may be broken after.
fn joins(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}' | '/' | '\\' | '_' | '.' | ':' | '?' | '&' | '=' | ','
    )
}

/// The rank of the position between `before` and `after`, two graphemes apart.
/// `ahead` is the char following `after`, and `back` the one before `before`.
fn rank(back: Option<char>, before: char, after: char, ahead: Option<char>) -> u8 {
    // A space may always be followed by a new line, whatever comes after it.
    if no_break(before) || no_break(after) && !is_break_space(before) {
        return NEVER;
    }
    // Spaces hang at the end of a line rather than start the next one.
    if is_break_space(after) {
        return FORCED;
    }
    if is_break_space(before) {
        return WORD;
    }
    if starts_no_line(after) || ends_no_line(before) {
        return FORCED;
    }
    if ideographic(before) || ideographic(after) {
        // ASCII punctuation keeps to the same rules next to these.
        return if has(")]}!?,.:;", after) || has("([{", before) {
            FORCED
        } else {
            WORD
        };
    }
    let hyphen = matches!(before, '-' | '\u{2010}');
    if hyphen && back.is_some_and(letter) && letter(after) {
        return WORD;
    }
    let inside_number =
        back.is_some_and(|c| c.is_ascii_digit()) && after.is_ascii_digit() && ahead != Some(before);
    let minus =
        hyphen && after.is_ascii_digit() && !back.is_some_and(|c| letter(c) || c.is_ascii_digit());
    if joins(before) && !joins(after) && !inside_number && !minus {
        return PUNCTUATION;
    }
    LETTER
}

/// Chars that stay with the one before them: combining marks, the joiners, variation
/// selectors, skin tones and tags.
const MARKS: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x0483, 0x0489),
    (0x0591, 0x05C7),
    (0x0610, 0x061A),
    (0x064B, 0x065F),
    (0x0670, 0x0670),
    (0x06D6, 0x06DC),
    (0x06DF, 0x06E4),
    (0x06E7, 0x06ED),
    (0x0711, 0x0711),
    (0x0730, 0x074A),
    (0x07A6, 0x07B0),
    (0x07EB, 0x07F3),
    (0x0816, 0x082D),
    (0x0859, 0x085B),
    (0x08D3, 0x08FF),
    (0x0D81, 0x0D83),
    (0x0DCA, 0x0DDF),
    (0x0DF2, 0x0DF3),
    (0x0E31, 0x0E31),
    (0x0E33, 0x0E3A),
    (0x0E47, 0x0E4E),
    (0x0EB1, 0x0EB1),
    (0x0EB3, 0x0EBC),
    (0x0EC8, 0x0ECD),
    (0x0F71, 0x0F84),
    (0x0F8D, 0x0FBC),
    (0x102B, 0x103E),
    (0x17B4, 0x17D3),
    (0x1AB0, 0x1AFF),
    (0x1DC0, 0x1DFF),
    (0x200C, 0x200D),
    (0x20D0, 0x20F0),
    (0x302A, 0x302F),
    (0x3099, 0x309A),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
    (0xFF9E, 0xFF9F),
    (0x1F3FB, 0x1F3FF),
    (0xE0000, 0xE01EF),
];

fn regional(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// Whether `after` belongs to the same character on screen as `before`, flags aside. A
/// small test instead of the Unicode tables: it covers what text mostly holds, and it only
/// matters where a long word is split at any letter.
fn glued(before: char, after: char) -> bool {
    let (b, a) = (u32::from(before), u32::from(after));
    // The vowel signs and other marks of the Indian scripts sit at the same places in
    // each of their blocks.
    let indic = |c: u32| (0x0900..0x0D80).contains(&c).then_some(c & 0x7F);
    if MARKS.iter().any(|&(from, to)| (from..=to).contains(&a))
        || matches!(indic(a), Some(0x00..=0x03 | 0x3A..=0x3C | 0x3E..=0x4F))
        || matches!(indic(a), Some(0x51..=0x57 | 0x62..=0x63))
    {
        return true;
    }
    // A joiner makes one emoji of two, and a virama one letter of two consonants.
    if before == '\u{200d}' && a >= 0x2000 || indic(b) == Some(0x4D) && indic(a).is_some() {
        return true;
    }
    // Korean syllables written by their parts.
    let syllable = (0xAC00..=0xD7A3).contains(&b);
    let open = syllable && (b - 0xAC00) % 28 == 0;
    let lead = |c| matches!(c, 0x1100..=0x115F | 0xA960..=0xA97F);
    let vowel = |c| matches!(c, 0x1160..=0x11A7 | 0xD7B0..=0xD7C6);
    let tail = |c| matches!(c, 0x11A8..=0x11FF | 0xD7CB..=0xD7FB);
    lead(b) && (lead(a) || vowel(a) || (0xAC00..=0xD7A3).contains(&a))
        || (vowel(b) || open) && (vowel(a) || tail(a))
        || (tail(b) || syllable && !open) && tail(a)
}

/// Whether byte `at` of `text` is inside what is one character on screen, so that
/// cutting there would split an emoji or a letter from its mark.
#[doc(hidden)]
pub fn inside_character(text: &str, at: usize) -> bool {
    let (head, tail) = text.split_at(at);
    let (Some(before), Some(after)) = (head.chars().next_back(), tail.chars().next()) else {
        return false;
    };
    glued(before, after)
        || regional(after) && head.chars().rev().take_while(|&c| regional(c)).count() % 2 == 1
}

/// The places where the lines of one paragraph may end.
pub struct LineBreaks {
    ranks: Vec<u8>,
}

impl LineBreaks {
    /// `text` has no line breaks of its own.
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let mut ranks = vec![NEVER; n + 1];
        // Regional indicators pair up from the start of their run.
        let mut flags = 0_usize;
        for at in 1..n {
            let (before, after) = (chars[at - 1], chars[at]);
            flags = if regional(before) { flags + 1 } else { 0 };
            if !glued(before, after) && !(regional(after) && flags % 2 == 1) {
                let back = at.checked_sub(2).map(|i| chars[i]);
                ranks[at] = rank(back, before, after, chars.get(at + 1).copied());
            }
        }
        ranks[n] = WORD;

        // A place inside a word, a hyphen included, must leave a few chars on each side.
        let mut start = 0;
        for end in 1..=n {
            if end < n && (ranks[end] != WORD || hyphenated(&chars, end)) {
                continue;
            }
            let mut last = end;
            while last > start && is_break_space(chars[last - 1]) {
                last -= 1;
            }
            for (i, rank) in ranks.iter_mut().enumerate().take(end).skip(start + 1) {
                let inside = *rank == PUNCTUATION || (*rank == WORD && hyphenated(&chars, i));
                if inside && (i - start < PIECE || last.saturating_sub(i) < PIECE) {
                    *rank = LETTER;
                }
            }
            start = end;
        }
        // The spaces a paragraph starts with stay before its first word.
        let indent = chars.iter().take_while(|&&c| is_break_space(c)).count();
        if indent < n {
            ranks[indent] = ranks[indent].min(FORCED);
        }
        Self { ranks }
    }

    /// Where the line that starts at `start` ends when the text up to `fit` fits it. With
    /// `split`, a word too long for the line is broken up, otherwise it overflows.
    pub fn end(&self, start: usize, fit: usize, split: bool) -> usize {
        let n = self.ranks.len() - 1;
        if fit >= n {
            return n;
        }
        let fit = fit.max(start);
        let last = |wanted: u8| {
            (start + 1..=fit)
                .rev()
                .find(|&i| self.ranks[i] >= wanted && (wanted != PUNCTUATION || i - start >= PIECE))
        };
        if let Some(end) = last(WORD).or_else(|| last(PUNCTUATION)) {
            return end;
        }
        let next = |wanted: u8, from: usize| (from + 1..n).find(|&i| self.ranks[i] >= wanted);
        if !split {
            return next(PUNCTUATION, fit).unwrap_or(n);
        }
        last(LETTER)
            .or_else(|| last(FORCED))
            .or_else(|| next(FORCED, fit.max(start)))
            .unwrap_or(n)
    }
}

/// Whether the word break at `i` is the one a hyphen between letters makes.
fn hyphenated(chars: &[char], i: usize) -> bool {
    i >= 2
        && matches!(chars[i - 1], '-' | '\u{2010}')
        && letter(chars[i - 2])
        && chars.get(i).is_some_and(|&c| letter(c) && !ideographic(c))
}

/// Largest `n` in `0..=count` for which `fits(n)` holds (`fits` must be monotone).
///
/// Gallops outwards from `guess` instead of bisecting the whole range, so a probe is never
/// much longer than the answer and breaking a long text stays linear overall.
pub fn largest_fit(count: usize, guess: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, count + 1);
    let mut probe = guess.max(1);
    while lo + 1 < hi {
        // Until something overflows, `hi` is only the end of the text: keep doubling.
        let n = probe.clamp(lo + 1, hi - 1);
        if fits(n) {
            lo = n;
        } else {
            hi = n;
        }
        probe = if hi > count { lo * 2 } else { (lo + hi) / 2 };
    }
    lo
}

/// The byte ranges of the lines of one paragraph, without the spaces they end with. Those
/// it starts with stay, unless not even a letter fits beside them.
/// `fits` says whether a piece of it is narrow enough; `split` is as in
/// [`LineBreaks::end`]. An empty paragraph is one empty line.
pub fn wrap(paragraph: &str, split: bool, fits: &dyn Fn(&str) -> bool) -> Vec<Range<usize>> {
    let breaks = LineBreaks::new(paragraph);
    let mut bytes: Vec<usize> = paragraph.char_indices().map(|(i, _)| i).collect();
    let n = bytes.len();
    bytes.push(paragraph.len());
    let piece = |a: usize, b: usize| paragraph[bytes[a]..bytes[b]].trim_end_matches(is_break_space);
    let mut lines = Vec::new();
    // The previous line's length is a good first guess for the next one.
    let (mut start, mut guess) = (0, 16);
    while start < n {
        let fit = start + largest_fit(n - start, guess, |k| fits(piece(start, start + k)));
        let end = breaks.end(start, fit, split);
        let line = piece(start, end);
        if !line.is_empty() {
            lines.push(bytes[start]..bytes[start] + line.len());
        }
        guess = end - start;
        start = end;
        // The spaces a line ended at do not start the next.
        while start < n && paragraph[bytes[start]..].starts_with(is_break_space) {
            start += 1;
        }
    }
    if lines.is_empty() {
        lines.push(0..0);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{glued, regional};
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn the_small_grapheme_test_never_splits_what_the_unicode_one_keeps() {
        const PIECES: [&str; 34] = [
            "a",
            " ",
            "-",
            "漢",
            "か",
            "\u{3099}",
            "e",
            "\u{301}",
            "\u{308}",
            "\u{200d}",
            "👩",
            "👧",
            "❤",
            "\u{fe0f}",
            "\u{1f3fd}",
            "🇧",
            "🇷",
            "\u{1100}",
            "\u{1161}",
            "\u{11a8}",
            "가",
            "각",
            "क",
            "\u{93f}",
            "क\u{94d}ष",
            "ষ",
            "\u{9be}",
            "ก",
            "\u{e31}",
            "\u{e49}",
            "م",
            "\u{64e}",
            "ש",
            "\u{5b8}",
        ];
        let mut state = 3u64;
        let mut below = |n: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 33) % n as u64) as usize
        };
        for _ in 0..50_000 {
            let text: String = (0..below(12))
                .map(|_| PIECES[below(PIECES.len())])
                .collect();
            let chars: Vec<char> = text.chars().collect();
            let mut real = vec![false; chars.len() + 1];
            let mut at = 0;
            for grapheme in text.graphemes(true) {
                real[at] = true;
                at += grapheme.chars().count();
            }
            let mut flags = 0;
            for i in 1..chars.len() {
                let (before, after) = (chars[i - 1], chars[i]);
                flags = if regional(before) { flags + 1 } else { 0 };
                let kept = glued(before, after) || regional(after) && flags % 2 == 1;
                assert!(kept || real[i], "{text:?} at {i}");
                // Nothing is glued between plain letters.
                if before.is_ascii_alphabetic() && after.is_ascii_alphabetic() {
                    assert!(!kept);
                }
            }
        }
    }
}
