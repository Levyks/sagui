//! Where a line of text may end. One set of rules for everything that wraps.
//!
//! Positions count chars: position `i` is between char `i - 1` and char `i`. Breaking a
//! line never adds or changes a character.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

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

/// The rank of the position between `before` and `after`, two neighbouring graphemes.
/// `ahead` is the char following `after`'s first, and `back` the one before `before`'s.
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
        let mut at = 0_usize;
        for grapheme in text.graphemes(true) {
            if at > 0 {
                let back = at.checked_sub(2).map(|i| chars[i]);
                ranks[at] = rank(back, chars[at - 1], chars[at], chars.get(at + 1).copied());
            }
            at += grapheme.chars().count();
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

/// The byte ranges of the lines of one paragraph, without the spaces they end with.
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
