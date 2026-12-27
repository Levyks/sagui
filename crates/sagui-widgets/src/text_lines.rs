//! The lines of a multi-line box: where every caret position is, the tokens, and the
//! visual rows. An edit rebuilds the lines it touched, plus the following ones for as long
//! as the tokenizer state differs.

use crate::syntax::{LineState, TokenKind};
use crate::text_edit::Damage;
use sagui_core::geometry::Size;
use sagui_core::line_break::{LineBreaks, is_break_space};
use sagui_core::style::FontSpec;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// A run of chars `start..end` of a line, in one colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

/// The runs of one line, and where the next one starts.
pub(crate) type Highlight<'a> = &'a dyn Fn(&str, &mut LineState) -> Vec<Span>;

/// One logical (`'\n'`-separated) line.
#[derive(Debug, PartialEq)]
pub(crate) struct LineInfo {
    /// Char index of the line's first char in the whole text.
    pub start: usize,
    /// Byte index of the same.
    pub byte: usize,
    pub chars: Vec<char>,
    /// `xs[i]` = x offset of the caret before char `i` (`len + 1` entries).
    pub xs: Vec<f64>,
    pub tokens: Vec<Span>,
    state: LineState,
}

impl LineInfo {
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn width(&self) -> f64 {
        self.xs.last().copied().unwrap_or(0.0)
    }
}

/// One visual row: chars `start..end` (columns within `line`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Row {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    /// The offsets in it are those of the text as it is drawn, see [`Lines::settle`].
    settled: bool,
}

/// What the offsets and tokens of a line are made with.
pub(crate) struct Shaper<'a> {
    pub measure: &'a dyn Fn(&str, &FontSpec) -> Size,
    pub font: FontSpec,
    /// The width of every ASCII char in the monospace font.
    pub advance: Option<f64>,
    /// Cache of the measured width of single chars in `font`.
    pub widths: &'a mut sagui_core::map::Map<char, f64>,
    /// Columns (spaces) between two tab stops.
    pub tab_width: usize,
    /// `None` for plain text.
    pub highlight: Option<Highlight<'a>>,
}

impl Shaper<'_> {
    fn char_width(&mut self, c: char) -> f64 {
        match self.advance {
            Some(advance) if c.is_ascii() => advance,
            _ => *self.widths.or_insert_with(c, || {
                (self.measure)(c.encode_utf8(&mut [0; 4]), &self.font).width
            }),
        }
    }

    fn offsets(&mut self, part: &str, len: usize) -> Vec<f64> {
        let mut xs = Vec::with_capacity(len + 1);
        xs.push(0.0);
        if let Some(advance) = self.advance
            && part.is_ascii()
            && !part.contains('\t')
        {
            xs.extend((1..=len).map(|i| i as f64 * advance));
            return xs;
        }
        let tab = self.tab_width as f64 * self.char_width(' ');
        let mut x = 0.0;
        for cluster in part.graphemes(true) {
            let mut cs = cluster.chars();
            let n = match (cs.next(), cs.next()) {
                (Some('\t'), None) => {
                    // The next stop, at least a hair away from the caret.
                    x = ((x / tab + 1e-6).floor() + 1.0) * tab;
                    1
                }
                (Some(c), None) => {
                    x += self.char_width(c);
                    1
                }
                // Emoji sequences and combined accents are drawn as one character.
                _ => {
                    x += (self.measure)(cluster, &self.font).width;
                    cluster.chars().count()
                }
            };
            xs.extend(std::iter::repeat_n(x, n));
        }
        xs
    }

    /// The line `part`; `state` moves on to where the next line starts.
    fn line(&mut self, part: &str, start: usize, byte: usize, state: &mut LineState) -> LineInfo {
        let chars: Vec<char> = part.chars().collect();
        let xs = self.offsets(part, chars.len());
        let entry = *state;
        let tokens = self.highlight.map_or_else(Vec::new, |f| f(part, state));
        LineInfo {
            start,
            byte,
            chars,
            xs,
            tokens,
            state: entry,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Lines {
    pub lines: Vec<LineInfo>,
    pub rows: Vec<Row>,
    /// `line_first_row[l]..line_first_row[l + 1]` are the rows of line `l`.
    pub line_first_row: Vec<usize>,
    /// The widest line.
    pub max_width: f64,
    /// Length of the text the lines were built from.
    bytes: usize,
    /// The wrap width the rows were built for; `None` = they are stale.
    wrapped: Option<Option<f64>>,
}

impl Lines {
    /// Builds everything from `text`. Rows follow at the next [`wrap`](Self::wrap).
    pub fn rebuild(&mut self, shaper: &mut Shaper<'_>, text: &str) {
        self.lines.clear();
        let (mut start, mut byte, mut state) = (0, 0, LineState::default());
        for part in text.split('\n') {
            let line = shaper.line(part, start, byte, &mut state);
            start += line.len() + 1;
            byte += part.len() + 1;
            self.lines.push(line);
        }
        self.bytes = text.len();
        self.max_width = self.widest();
        self.wrapped = None;
    }

    fn widest(&self) -> f64 {
        self.lines.iter().map(LineInfo::width).fold(0.0, f64::max)
    }

    /// Follows one change of the text the lines were built from; `text` is the new one.
    pub fn update(&mut self, shaper: &mut Shaper<'_>, text: &str, damage: Damage) {
        if self.lines.is_empty() {
            return self.rebuild(shaper, text);
        }
        let line_at = |byte: usize| self.lines.partition_point(|l| l.byte <= byte) - 1;
        let first = line_at(damage.start);
        let last = line_at(damage.old_end);
        let old_end = self.lines.get(last + 1).map_or(self.bytes, |l| l.byte - 1);
        let new_end = old_end - damage.old_end + damage.new_end;

        let (mut start, mut byte) = (self.lines[first].start, self.lines[first].byte);
        let mut state = self.lines[first].state;
        let new: Vec<LineInfo> = text[byte..new_end]
            .split('\n')
            .map(|part| {
                let line = shaper.line(part, start, byte, &mut state);
                start += line.len() + 1;
                byte += part.len() + 1;
                line
            })
            .collect();
        let count = new.len();
        let new_width = new.iter().map(LineInfo::width).fold(0.0, f64::max);
        let old_width = self
            .lines
            .splice(first..=last, new)
            .map(|l| l.width())
            .fold(0.0, f64::max);

        let after = first + count;
        if let Some(next) = self.lines.get(after) {
            let (old_start, old_byte) = (next.start, next.byte);
            for line in &mut self.lines[after..] {
                line.start = line.start - old_start + start;
                line.byte = line.byte - old_byte + byte;
            }
        }
        // A comment or a tag opened or closed changes the lines below it.
        for line in &mut self.lines[after..] {
            if line.state == state {
                break;
            }
            line.state = state;
            if let Some(highlight) = shaper.highlight {
                let text: String = line.chars.iter().collect();
                line.tokens = highlight(&text, &mut state);
            }
        }
        self.bytes = text.len();
        if new_width >= self.max_width {
            self.max_width = new_width;
        } else if old_width >= self.max_width {
            self.max_width = self.widest();
        }
        if let Some(wrap) = self.wrapped {
            self.rewrap(wrap, first, last, after);
        }
    }

    /// Replaces the rows of the old lines `first..=last` with those of the new lines
    /// `first..after`.
    fn rewrap(&mut self, wrap: Option<f64>, first: usize, last: usize, after: usize) {
        let (r0, r1) = (self.line_first_row[first], self.line_first_row[last + 1]);
        let mut rows = Vec::new();
        let mut firsts = Vec::with_capacity(after - first);
        for (line, info) in self.lines.iter().enumerate().take(after).skip(first) {
            firsts.push(r0 + rows.len());
            wrap_line(&mut rows, line, info, wrap);
        }
        let added = rows.len();
        self.rows.splice(r0..r1, rows);
        for row in &mut self.rows[r0 + added..] {
            row.line = row.line + after - (last + 1);
        }
        self.line_first_row.splice(first..=last, firsts);
        for row in &mut self.line_first_row[after..] {
            *row = *row + added - (r1 - r0);
        }
    }

    /// The bytes of line `line`, without its line break, in a text of `len` bytes.
    pub fn bytes_of(&self, line: usize, len: usize) -> Range<usize> {
        let start = self.lines.get(line).map_or(0, |l| l.byte);
        let end = self.lines.get(line + 1).map_or(len, |l| l.byte - 1);
        start..end.max(start)
    }

    /// Splits logical lines into visual rows (one row per line unless there is a width
    /// to wrap at).
    pub fn wrap(&mut self, wrap: Option<f64>) {
        if self.wrapped == Some(wrap) {
            return;
        }
        self.rows.clear();
        self.line_first_row.clear();
        for (li, line) in self.lines.iter().enumerate() {
            self.line_first_row.push(self.rows.len());
            wrap_line(&mut self.rows, li, line, wrap);
        }
        self.line_first_row.push(self.rows.len());
        self.wrapped = Some(wrap);
    }

    /// Corrects the offsets in `rows` by the text as it is drawn. The widths of single
    /// chars, which are quick to add up, do not know that a font moves some pairs of them
    /// closer together. Only for what is in sight, as this measures a lot more.
    pub fn settle(&mut self, rows: Range<usize>, measure: &dyn Fn(&str) -> f64) {
        for row in &mut self.rows[rows] {
            if std::mem::replace(&mut row.settled, true) || row.end - row.start > LONG_ROW {
                continue;
            }
            let line = &mut self.lines[row.line];
            let chars = &line.chars[row.start..row.end];
            if chars.contains(&'\t') {
                continue;
            }
            let (xs, rest) = line.xs[row.start..].split_at_mut(chars.len() + 1);
            let last = xs[chars.len()];
            let width = |chars: &[char]| measure(&chars.iter().collect::<String>());
            let end = xs[0] + width(chars);
            // Most fonts for screens do not kern, or only here and there.
            if (end - last).abs() < 0.01 {
                continue;
            }
            // By words, as those come again and hosts remember their widths.
            let start = xs[0];
            let (mut from, mut old, mut x) = (0, start, start);
            while from < chars.len() {
                let to = word_end(chars, xs, from);
                // With the letter that follows, which may be drawn closer to the space.
                let word = match chars.get(to) {
                    Some(_) => width(&chars[from..=to]) - width(&chars[to..=to]),
                    None => width(&chars[from..to]),
                };
                let (next_old, next) = (xs[to], x + word);
                stretch(&mut xs[from..=to], (old, next_old), (x, next));
                (from, old, x) = (to, next_old, next);
            }
            stretch(xs, (start, x), (start, end));
            let moved = end - last;
            rest.iter_mut().for_each(|x| *x += moved);
            // Else its end could not be scrolled to.
            self.max_width = self.max_width.max(line.width());
        }
    }
}

/// A row with more chars is not worth measuring again and again.
const LONG_ROW: usize = 1000;

/// The end of the word or the spaces at `from`, or of a part if that is long. Never
/// within a cluster, where the offsets `xs` do not go on.
fn word_end(chars: &[char], xs: &[f64], from: usize) -> usize {
    let mut to = from + 1;
    while to < chars.len() {
        let word_ends = (chars[to - 1] == ' ') != (chars[to] == ' ');
        if (word_ends || to - from >= 24) && xs[to] != xs[to + 1] {
            break;
        }
        to += 1;
    }
    to
}

/// Moves the offsets `xs`, which went from `old.0` to `old.1`, to go from `new.0` to
/// `new.1`.
fn stretch(xs: &mut [f64], old: (f64, f64), new: (f64, f64)) {
    let width = old.1 - old.0;
    let scale = if width > 0.0 {
        (new.1 - new.0) / width
    } else {
        1.0
    };
    // The first one may have been moved already.
    xs[0] = new.0;
    for x in &mut xs[1..] {
        *x = new.0 + (*x - old.0) * scale;
    }
}

fn wrap_line(rows: &mut Vec<Row>, li: usize, line: &LineInfo, wrap: Option<f64>) {
    let n = line.len();
    let whole = Row {
        line: li,
        start: 0,
        end: n,
        settled: false,
    };
    let Some(wrap_w) = wrap.filter(|&w| line.width() > w) else {
        rows.push(whole);
        return;
    };
    let text: String = line.chars.iter().collect();
    let breaks = LineBreaks::new(&text);
    let mut s = 0;
    while s < n {
        let limit = line.xs[s] + wrap_w;
        let mut fit = line.xs.partition_point(|&x| x <= limit).saturating_sub(1);
        // Spaces that do not fit hang at the end of the row.
        while fit < n && is_break_space(line.chars[fit]) {
            fit += 1;
        }
        // A cluster wider than the viewport still gets a whole row.
        let mut b = breaks.end(s, fit, true);
        // What could not be broken ran over; the spaces after it go with it.
        while b < n && is_break_space(line.chars[b]) {
            b += 1;
        }
        rows.push(Row {
            line: li,
            start: s,
            end: b,
            settled: false,
        });
        s = b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_text::{TextWrapping, broken, wrap_lines};
    use crate::text_edit::TextBuffer;
    use crate::text_edit::tests::Random;
    use sagui_core::reactive::signal;

    /// Every char 7 wide, CJK and emoji 14, combining marks nothing.
    fn measure(text: &str, _: &FontSpec) -> Size {
        let width: f64 = text
            .chars()
            .map(|c| match c {
                '\u{300}'..='\u{36f}' => 0.0,
                c if c >= '\u{2e80}' => 14.0,
                _ => 7.0,
            })
            .sum();
        Size::new(width, 16.0)
    }

    #[test]
    fn offsets_in_sight_follow_a_font_that_kerns() {
        // Every pair of a capital and a small letter, and of a letter and a space, is
        // closer together than the two alone.
        let kerned = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            let near = |a: char, b: char| a.is_uppercase() != b.is_uppercase() || b == ' ';
            let pairs = chars.windows(2).filter(|w| near(w[0], w[1])).count();
            measure(text, &FontSpec::default()).width - pairs as f64 * 1.5
        };
        let text = "Tap Twice on A Word, to select It too. e\u{301}A 漢字 \u{1F600} End of it";
        for wrap in [None, Some(120.0)] {
            let mut widths = sagui_core::map::Map::default();
            let mut lines = Lines::default();
            lines.rebuild(&mut shaper(&mut widths, false, false), text);
            lines.wrap(wrap);
            let all = 0..lines.rows.len();
            lines.settle(all, &kerned);
            for row in &lines.rows {
                let line = &lines.lines[row.line];
                // A pair counts when its second char is there, so one of 1.5 may be off.
                for end in row.start..=row.end {
                    if line.chars.get(end) == Some(&'\u{301}') {
                        continue;
                    }
                    let shown: String = line.chars[row.start..end].iter().collect();
                    let x = line.xs[end] - line.xs[row.start];
                    assert!((x - kerned(&shown)).abs() <= 2.0, "{shown:?} {x}");
                }
                let whole: String = line.chars[row.start..row.end].iter().collect();
                let width = line.xs[row.end] - line.xs[row.start];
                assert!((width - kerned(&whole)).abs() < 1e-6, "{whole:?}");
            }
        }
    }

    /// `/*` to `*/` is a comment, over lines too.
    fn highlight(line: &str, state: &mut LineState) -> Vec<Span> {
        let inside = state.0 == 1;
        match (line.rfind("/*"), line.rfind("*/")) {
            (Some(open), close) if close.is_none_or(|c| c < open) => state.0 = 1,
            (_, Some(_)) => state.0 = 0,
            _ => {}
        }
        vec![Span {
            start: 0,
            end: line.chars().count(),
            kind: if inside {
                TokenKind::Comment
            } else {
                TokenKind::Plain
            },
        }]
    }

    fn shaper(widths: &mut sagui_core::map::Map<char, f64>, mono: bool, lang: bool) -> Shaper<'_> {
        Shaper {
            measure: &measure,
            font: FontSpec::default(),
            advance: mono.then_some(7.0),
            widths,
            tab_width: 4,
            highlight: lang.then_some(&highlight),
        }
    }

    /// The rows of a text area and the lines of a text block end at the same places.
    #[test]
    fn both_wrappers_break_the_same_text_at_the_same_places() {
        const PIECES: [&str; 18] = [
            "a", "bc", "word", " ", "-", "/", ".", "?", "=", "漢", "字", "。", "「", "」", "っ",
            "e\u{301}", "\u{a0}", "5",
        ];
        let block = |s: &str| measure(s, &FontSpec::default()).width;
        for seed in 0..3_000 {
            let mut random = Random(seed);
            let mut text = String::new();
            for _ in 0..random.below(30) {
                let piece = PIECES[random.below(PIECES.len())];
                text.push_str(piece);
            }
            let text = text.trim_end_matches(' ');
            let width = 14.0 + 7.0 * random.below(14) as f64;
            let mut widths = sagui_core::map::Map::default();
            let mut lines = Lines::default();
            lines.rebuild(&mut shaper(&mut widths, false, false), text);
            lines.wrap(Some(width));
            let mut rows: Vec<String> = lines
                .rows
                .iter()
                .map(|r| {
                    let row: String = lines.lines[0].chars[r.start..r.end].iter().collect();
                    row.trim_end_matches(' ').to_string()
                })
                .collect();
            let shown = wrap_lines(text, width, TextWrapping::Wrap, &block, Some(broken));
            // An indentation with no room beside it is a row of the area, and no line
            // of the block.
            if rows.len() > 1 && rows[0].is_empty() {
                rows.remove(0);
            }
            assert_eq!(rows, shown, "{text:?} {width}");
            // Nothing is added or lost.
            assert_eq!(lines.lines[0].chars.iter().collect::<String>(), text);
        }
    }

    #[test]
    fn updated_lines_equal_lines_built_from_scratch() {
        const PIECES: [&str; 14] = [
            "a",
            " ",
            "\t",
            "漢字",
            "😀",
            "e\u{301}",
            "\n",
            "\n\n",
            "/*",
            "*/",
            "<a b=\"",
            "\"",
            ">",
            "a long line that wraps more than once",
        ];
        for seed in 0..400 {
            let mut random = Random(seed);
            let (mono, lang) = (seed % 2 == 0, seed % 3 != 0);
            let wrap = (seed % 4 != 0).then_some(80.0);
            let mut widths = sagui_core::map::Map::default();
            let mut buf = TextBuffer::new(signal(String::from("<a>\n\t/* b\n*/\n漢</a>")));
            buf.update_reactive();
            buf.take_damage();
            let mut lines = Lines::default();
            lines.rebuild(&mut shaper(&mut widths, mono, lang), &buf.cached_text);
            lines.wrap(wrap);
            for step in 0..200 {
                let len = buf.char_len();
                let at = random.below(len + 1);
                let span = 1 + random.below(30);
                let to = (at + random.below(span)).min(len);
                buf.select(at, to);
                match random.below(8) {
                    0 => _ = buf.undo(),
                    1 => _ = buf.redo(),
                    2 => _ = buf.replace_all("<a>\nplain"),
                    3 => _ = buf.replace_all(""),
                    _ => {
                        let piece = PIECES[random.below(PIECES.len())];
                        buf.replace_all_range((at, to), piece);
                    }
                }
                // Sometimes several edits are followed at once.
                if random.below(3) == 0 {
                    continue;
                }
                let Some(damage) = buf.take_damage() else {
                    continue;
                };
                lines.update(
                    &mut shaper(&mut widths, mono, lang),
                    &buf.cached_text,
                    damage,
                );
                lines.wrap(wrap);
                let mut full = Lines::default();
                full.rebuild(&mut shaper(&mut widths, mono, lang), &buf.cached_text);
                full.wrap(wrap);
                let context = format!("seed {seed} step {step} {:?}", buf.cached_text);
                assert_eq!(lines.lines, full.lines, "{context}");
                assert_eq!(lines.rows, full.rows, "{context}");
                assert_eq!(lines.line_first_row, full.line_first_row, "{context}");
                assert_eq!(lines.max_width, full.max_width, "{context}");
            }
        }
    }
}
