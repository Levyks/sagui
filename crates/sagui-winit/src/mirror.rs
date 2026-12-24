//! What the browser's hidden field holds of the application's text, and the edit that
//! leads from that to what a keyboard made of it. Offsets here are bytes; the
//! browser's are UTF-16 code units.

use sagui_core::tree::TextInputState;
use std::ops::Range;

/// A text up to this many bytes is mirrored whole.
const WHOLE: usize = 2000;
/// Of a longer one, about this many bytes on each side of the selection.
const AROUND: usize = 500;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Mirror {
    /// Where `value` starts in the application's text.
    pub start: usize,
    pub value: String,
    /// Anchor and caret, in `value`.
    pub selection: (usize, usize),
}

/// `range` of the application's text becomes `text`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub selection: (usize, usize),
}

fn floor(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

pub(crate) fn byte_at(text: &str, units: u32) -> usize {
    let mut seen = 0;
    for (at, c) in text.char_indices() {
        if seen >= units {
            return at;
        }
        seen += c.len_utf16() as u32;
    }
    text.len()
}

pub(crate) fn units_at(text: &str, byte: usize) -> u32 {
    text[..floor(text, byte)].encode_utf16().count() as u32
}

impl Mirror {
    /// The part of `state` to hand to the field: whole lines where there are any.
    pub fn of(state: TextInputState<'_>) -> Self {
        let text = state.text;
        let (anchor, caret) = state.selection;
        let (anchor, caret) = (floor(text, anchor), floor(text, caret));
        let (mut start, mut end) = (0, text.len());
        if text.len() > WHOLE {
            let from = floor(text, caret.saturating_sub(AROUND));
            let to = floor(text, caret + AROUND);
            start = text[from..caret]
                .find('\n')
                .map_or(from, |at| from + at + 1);
            end = text[caret..to].rfind('\n').map_or(to, |at| caret + at);
        }
        let value = text[start..end].to_owned();
        let inside = |at: usize| at.clamp(start, end) - start;
        Self {
            start,
            selection: (inside(anchor), inside(caret)),
            value,
        }
    }

    /// Whether the field still shows `state`, so that there is nothing to write. A
    /// field written again in the middle of typing loses the keyboard's word.
    pub fn agrees(&self, state: TextInputState<'_>) -> bool {
        let text = state.text;
        let end = self.start + self.value.len();
        if text.get(self.start..end) != Some(self.value.as_str()) {
            return false;
        }
        if text.len() <= WHOLE && (self.start != 0 || end != text.len()) {
            return false;
        }
        let (anchor, caret) = self.selection;
        // Near an end of the part, the keyboard should be given what lies beyond.
        let near_start = self.start > 0 && caret < AROUND / 5;
        let near_end = end < text.len() && self.value.len() - caret < AROUND / 5;
        state.selection == (self.start + anchor, self.start + caret) && !near_start && !near_end
    }

    /// The field now holds `value` with `selection`. Returns what was done to it.
    pub fn change(&mut self, value: String, selection: (usize, usize)) -> Edit {
        let old = &self.value;
        let caret = selection.0.max(selection.1);
        // Repeated letters leave the place of an edit open: it is where the
        // selection was and the caret now is.
        let before = self.selection.0.min(self.selection.1).min(caret);
        let shortest = old.len().min(value.len());
        let mut prefix = 0;
        for (a, b) in old.chars().zip(value.chars()) {
            let next = prefix + a.len_utf8();
            if a != b || next > before.min(shortest) {
                break;
            }
            prefix = next;
        }
        let mut suffix = 0;
        for (a, b) in old.chars().rev().zip(value.chars().rev()) {
            let next = suffix + a.len_utf8();
            if a != b || next > shortest - prefix {
                break;
            }
            suffix = next;
        }
        let edit = Edit {
            range: self.start + prefix..self.start + old.len() - suffix,
            text: value[prefix..value.len() - suffix].to_owned(),
            selection: (self.start + selection.0, self.start + selection.1),
        };
        self.value = value;
        self.selection = selection;
        edit
    }

    /// Where `composed` stands, the text being composed, which holds the caret. The
    /// browser does not say.
    pub fn composing(&self, composed: &str) -> Option<Range<usize>> {
        if composed.is_empty() {
            return None;
        }
        let caret = self.selection.1;
        let from = floor(&self.value, caret.saturating_sub(composed.len()));
        (from..=caret)
            .filter(|&at| self.value.is_char_boundary(at))
            .find(|&at| self.value[at..].starts_with(composed))
            .map(|at| self.start + at..self.start + at + composed.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(text: &str, anchor: usize, caret: usize) -> TextInputState<'_> {
        TextInputState {
            text,
            selection: (anchor, caret),
        }
    }

    /// Applies what `change` reports, as a field of the application would.
    fn edit(text: &str, from: (usize, usize), to: &str, caret: usize) -> (Range<usize>, String) {
        let mut mirror = Mirror::of(state(text, from.0, from.1));
        let edit = mirror.change(to.to_owned(), (caret, caret));
        let mut applied = text.to_owned();
        applied.replace_range(edit.range.clone(), &edit.text);
        assert_eq!(applied, to);
        (edit.range, edit.text)
    }

    #[test]
    fn a_keyboard_edit_is_found_where_it_was_made() {
        // A suggestion replaces the word.
        assert_eq!(edit("tan", (3, 3), "também ", 8), (2..3, "mbém ".into()));
        // One of several equal letters: the one at the caret.
        assert_eq!(edit("aaa", (2, 2), "aaaa", 3), (2..2, "a".into()));
        assert_eq!(edit("aaa", (2, 2), "aa", 1), (1..2, "".into()));
        // Typing over a selection replaces all of it.
        assert_eq!(edit("hello", (0, 5), "h", 1), (0..5, "h".into()));
        // A word deleted, and a word corrected behind a space.
        assert_eq!(edit("one two", (7, 7), "one ", 4), (4..7, "".into()));
        assert_eq!(edit("teh ", (4, 4), "the ", 4), (1..3, "he".into()));
        assert_eq!(edit("é😀", (6, 6), "é", 2), (2..6, "".into()));
    }

    #[test]
    fn the_browser_counts_utf16() {
        assert_eq!(units_at("é😀a", 6), 3);
        assert_eq!(byte_at("é😀a", 3), 6);
        assert_eq!(byte_at("é", 9), 2);
    }

    #[test]
    fn the_composed_word_holds_the_caret() {
        let mirror = Mirror::of(state("ma ma", 2, 2));
        assert_eq!(mirror.composing("ma"), Some(0..2));
        // A caret inside the word.
        assert_eq!(
            Mirror::of(state("word", 2, 2)).composing("word"),
            Some(0..4)
        );
        assert_eq!(mirror.composing("xx"), None);
    }

    #[test]
    fn a_long_text_is_mirrored_around_the_caret() {
        let line = "0123456789012345678901234567890123456789\n";
        let text = line.repeat(100);
        let caret = line.len() * 50 + 3;
        let mirror = Mirror::of(state(&text, caret, caret));
        assert!(mirror.value.len() <= 2 * AROUND && mirror.value.starts_with("0123"));
        assert_eq!(mirror.start % line.len(), 0);
        assert_eq!(mirror.start + mirror.selection.1, caret);
        assert!(mirror.agrees(state(&text, caret, caret)));
        assert!(!mirror.agrees(state(&text, caret + 1, caret + 1)));
        assert!(!Mirror::of(state("ab", 2, 2)).agrees(state("abc", 2, 2)));
    }
}
