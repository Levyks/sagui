//! Character (grapheme cluster) and word boundaries. All indices are `char` indices.

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

pub(crate) fn char_to_byte(s: &str, char_idx: usize) -> usize {
    // Counting starts of chars a block at a time is many times faster than decoding them,
    // which shows in a long document.
    let is_start = |b: u8| (b as i8) >= -0x40;
    let mut left = char_idx;
    for (block, bytes) in s.as_bytes().chunks(64).enumerate() {
        let starts = bytes.iter().filter(|&&b| is_start(b)).count();
        if left < starts {
            let at = bytes
                .iter()
                .enumerate()
                .filter(|&(_, &b)| is_start(b))
                .nth(left);
            return block * 64 + at.map_or(0, |(i, _)| i);
        }
        left -= starts;
    }
    s.len()
}

fn char_count(s: &str) -> usize {
    s.chars().count()
}

/// The boundary after the user-perceived character that starts at `idx`.
pub(crate) fn next_grapheme(text: &str, idx: usize) -> usize {
    let rest = &text[char_to_byte(text, idx)..];
    idx + rest.graphemes(true).next().map_or(0, char_count)
}

/// The boundary before the user-perceived character that ends at `idx`.
pub(crate) fn prev_grapheme(text: &str, idx: usize) -> usize {
    let before = &text[..char_to_byte(text, idx)];
    idx - before.graphemes(true).next_back().map_or(0, char_count)
}

/// Moves an index that falls inside a user-perceived character to its end.
pub(crate) fn snap_to_grapheme(text: &str, idx: usize) -> usize {
    let byte = char_to_byte(text, idx);
    let mut cursor = GraphemeCursor::new(byte, text.len(), true);
    if cursor.is_boundary(text, 0) != Ok(false) {
        return idx;
    }
    match cursor.next_boundary(text, 0) {
        Ok(Some(end)) => idx + char_count(&text[byte..end]),
        _ => idx,
    }
}

/// Where Backspace at `idx` deletes to. Emoji sequences go as a whole; otherwise only the
/// last code point goes, so a wrong accent can be corrected without retyping the letter.
pub(crate) fn backspace_start(text: &str, idx: usize) -> usize {
    let start = prev_grapheme(text, idx);
    let b0 = char_to_byte(text, start);
    let cluster = &text[b0..char_to_byte(text, idx)];
    let whole = cluster.chars().any(|c| {
        matches!(c, '\r' | '\u{200d}' | '\u{fe0f}' | '\u{20e3}')
            || ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
            || ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)
            || ('\u{e0020}'..='\u{e007f}').contains(&c)
    });
    if whole { start } else { idx.saturating_sub(1) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Punct,
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    start: usize,
    end: usize,
    class: Class,
}

/// Splits a line into words, whitespace runs and punctuation runs.
///
/// Uses Unicode word segmentation, except that `.` and `:` separate words unless they are
/// inside a number: `user.name` and `soap:Body` are two words each, as in other editors.
fn segments(line: &str) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut pos = 0;
    let mut push = |piece: &str| {
        let len = char_count(piece);
        if len == 0 {
            return;
        }
        let class = if piece.chars().all(char::is_whitespace) {
            Class::Space
        } else if piece.chars().any(|c| c.is_alphanumeric() || c == '_') {
            Class::Word
        } else {
            Class::Punct
        };
        match out.last_mut() {
            Some(last) if last.class == class && class != Class::Word => last.end += len,
            _ => out.push(Segment {
                start: pos,
                end: pos + len,
                class,
            }),
        }
        pos += len;
    };
    for piece in line.split_word_bounds() {
        let mut from = 0;
        for (i, c) in piece.char_indices() {
            if !matches!(c, '.' | ':') {
                continue;
            }
            let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
            let end = i + c.len_utf8();
            if digit(piece[..i].chars().next_back()) && digit(piece[end..].chars().next()) {
                continue;
            }
            push(&piece[from..i]);
            push(&piece[i..end]);
            from = end;
        }
        push(&piece[from..]);
    }
    out
}

/// A line around `idx`: its text (without the newline), start, and the column of `idx`.
fn line_around(text: &str, idx: usize) -> (&str, usize, usize) {
    let byte = char_to_byte(text, idx);
    let b0 = text[..byte].rfind('\n').map_or(0, |b| b + 1);
    let b1 = text[byte..].find('\n').map_or(text.len(), |b| byte + b);
    let col = char_count(&text[b0..byte]);
    (&text[b0..b1], idx - col, col)
}

/// The `(start, end)` of the line around `idx`, without its newline.
pub(crate) fn line_range(text: &str, idx: usize) -> (usize, usize) {
    let (line, start, _) = line_around(text, idx);
    (start, start + char_count(line))
}

/// Ctrl+Left: the start of the word before `idx`.
pub(crate) fn word_left(text: &str, mut idx: usize) -> usize {
    loop {
        let (line, start, col) = line_around(text, idx);
        if col == 0 {
            if idx == 0 {
                return 0;
            }
            idx -= 1;
            if line_around(text, idx).0.is_empty() {
                return idx;
            }
            continue;
        }
        let segs = segments(line);
        let i = segs.iter().position(|s| col <= s.end).unwrap_or(0);
        let target = match segs[i].class {
            Class::Space if i > 0 => segs[i - 1].start,
            Class::Space => 0,
            Class::Word | Class::Punct => segs[i].start,
        };
        return start + target;
    }
}

/// Ctrl+Right: the start of the next word if `to_next_start` (Windows), else the end of the
/// current or next one (macOS, Linux).
pub(crate) fn word_right(text: &str, mut idx: usize, to_next_start: bool) -> usize {
    let len = char_count(text);
    loop {
        let (line, start, col) = line_around(text, idx);
        let segs = segments(line);
        let Some(i) = segs.iter().position(|s| col < s.end) else {
            // End of the line.
            if idx >= len {
                return len;
            }
            idx += 1;
            if to_next_start {
                let (line, ..) = line_around(text, idx);
                return match segments(line).first() {
                    Some(s) if s.class == Class::Space => idx + s.end,
                    _ => idx,
                };
            }
            continue;
        };
        let next = segs.get(i + 1);
        let target = match (segs[i].class, to_next_start) {
            (Class::Space, true) => segs[i].end,
            (Class::Space, false) => next.map_or(segs[i].end, |s| s.end),
            (_, true) => match next {
                Some(s) if s.class == Class::Space => s.end,
                _ => segs[i].end,
            },
            (_, false) => segs[i].end,
        };
        return start + target;
    }
}

/// The word, whitespace run or punctuation run containing the char at `idx` (double click).
/// At the end of a line this is the last run of that line.
pub(crate) fn word_at(text: &str, idx: usize) -> (usize, usize) {
    let (line, start, col) = line_around(text, idx);
    let segs = segments(line);
    segs.iter()
        .find(|s| col < s.end)
        .or(segs.last())
        .map_or((idx, idx), |s| (start + s.start, start + s.end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stop from one end of the text to the other.
    fn stops(text: &str, step: impl Fn(usize) -> usize, from: usize) -> Vec<usize> {
        let mut out = vec![];
        let mut idx = from;
        loop {
            let next = step(idx);
            if next == idx {
                return out;
            }
            out.push(next);
            idx = next;
            assert!(out.len() <= char_count(text), "no progress");
        }
    }

    #[test]
    fn ctrl_arrows_stop_at_words_punctuation_and_lines() {
        let t = "foo bar_1.baz  <a:b>\n\n  x 3.14";
        let right = stops(t, |i| word_right(t, i, true), 0);
        assert_eq!(right, [4, 9, 10, 15, 16, 17, 18, 19, 20, 21, 24, 26, 30]);
        let ends = stops(t, |i| word_right(t, i, false), 0);
        assert_eq!(ends, [3, 9, 10, 13, 16, 17, 18, 19, 20, 25, 30]);
        let left = stops(t, |i| word_left(t, i), 30);
        assert_eq!(left, [26, 24, 22, 21, 19, 18, 17, 16, 15, 10, 9, 4, 0]);
    }

    #[test]
    fn word_at_finds_the_run_under_the_pointer() {
        let t = "don't stop.now  ção\n";
        assert_eq!(word_at(t, 2), (0, 5));
        assert_eq!(word_at(t, 5), (5, 6));
        assert_eq!(word_at(t, 10), (10, 11));
        assert_eq!(word_at(t, 14), (14, 16));
        assert_eq!(word_at(t, 17), (16, 19));
        assert_eq!(word_at(t, 19), (16, 19), "past the end of the line");
        assert_eq!(word_at(t, 20), (20, 20), "empty line");
        assert_eq!(word_at("", 0), (0, 0));
    }

    #[test]
    fn graphemes_are_never_split() {
        let family = "👨\u{200d}👩\u{200d}👧";
        let t = format!("a{family}e\u{301}🇧🇷");
        assert_eq!(next_grapheme(&t, 1), 6);
        assert_eq!(prev_grapheme(&t, 6), 1);
        assert_eq!(snap_to_grapheme(&t, 3), 6);
        assert_eq!(snap_to_grapheme(&t, 6), 6);
        assert_eq!(next_grapheme(&t, 6), 8);
        assert_eq!(prev_grapheme(&t, 10), 8);
        assert_eq!(next_grapheme(&t, 10), 10);
        assert_eq!(backspace_start(&t, 10), 8, "flag");
        assert_eq!(backspace_start(&t, 8), 7, "only the accent");
        assert_eq!(backspace_start(&t, 6), 1, "emoji sequence");
        assert_eq!(backspace_start(&t, 0), 0);
    }
}
