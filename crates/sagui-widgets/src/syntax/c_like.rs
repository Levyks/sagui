//! The highlighter of the C family: words, numbers, comments and strings, as data.

use super::{LineState, Token, TokenKind, push};

/// What [`Language::c_like`](super::Language::c_like) highlights. Start from
/// [`CLike::EMPTY`] and set what the language has.
///
/// ```
/// use sagui_widgets::syntax::{CLike, Language, Quote};
///
/// const SQL: Language = Language::c_like(
///     "SQL",
///     &CLike {
///         keywords: &["select", "from", "where"],
///         line_comment: Some("--"),
///         block_comment: Some(("/*", "*/")),
///         quotes: &[Quote::new("'", "'").doubled()],
///         ..CLike::EMPTY
///     },
/// );
/// ```
#[non_exhaustive]
pub struct CLike {
    /// Words shown as keywords.
    pub keywords: &'static [&'static str],
    /// Words shown as type names.
    pub types: &'static [&'static str],
    /// Also show words that start with a capital as type names.
    pub capitalized_types: bool,
    /// What starts a comment that ends with the line.
    pub line_comment: Option<&'static str>,
    /// What opens and closes a comment that may go over lines.
    pub block_comment: Option<(&'static str, &'static str)>,
    /// The kinds of string. The first whose opening matches is taken.
    pub quotes: &'static [Quote],
}

impl CLike {
    /// A language with no words, comments or strings, to start a definition from.
    pub const EMPTY: CLike = CLike {
        keywords: &[],
        types: &[],
        capitalized_types: false,
        line_comment: None,
        block_comment: None,
        quotes: &[],
    };

    /// Words shown as keywords.
    pub const fn keywords(mut self, words: &'static [&'static str]) -> Self {
        self.keywords = words;
        self
    }

    /// Words shown as type names.
    pub const fn types(mut self, words: &'static [&'static str]) -> Self {
        self.types = words;
        self
    }

    /// Also shows words that start with a capital as type names.
    pub const fn capitalized_types(mut self) -> Self {
        self.capitalized_types = true;
        self
    }

    /// What starts a comment that ends with the line.
    pub const fn line_comment(mut self, start: &'static str) -> Self {
        self.line_comment = Some(start);
        self
    }

    /// What opens and closes a comment that may go over lines.
    pub const fn block_comment(mut self, open: &'static str, close: &'static str) -> Self {
        self.block_comment = Some((open, close));
        self
    }

    /// The kinds of string. The first whose opening matches is taken.
    pub const fn quotes(mut self, quotes: &'static [Quote]) -> Self {
        self.quotes = quotes;
        self
    }
}

/// One kind of string.
#[non_exhaustive]
pub struct Quote {
    /// What the string starts with.
    pub open: &'static str,
    /// What the string ends with.
    pub close: &'static str,
    /// The char that makes the next one part of the string. If it is the closing quote
    /// itself, two of them are one, as in SQL.
    pub escape: Option<char>,
    /// Whether it may go over lines.
    pub multiline: bool,
}

impl Quote {
    /// A string on one line, with `\` as escape.
    pub const fn new(open: &'static str, close: &'static str) -> Self {
        Self {
            open,
            close,
            escape: Some('\\'),
            multiline: false,
        }
    }

    /// Lets the string run on over line ends.
    pub const fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    /// Two closing quotes are one quote, and nothing else escapes. For closings of one
    /// ASCII char.
    pub const fn doubled(mut self) -> Self {
        if let [quote] = self.close.as_bytes() {
            self.escape = Some(*quote as char);
        }
        self
    }

    /// The char that makes the next one part of the string, instead of `\`.
    pub const fn escape(mut self, escape: char) -> Self {
        self.escape = Some(escape);
        self
    }

    /// Takes every char as it is: no char escapes the next one.
    pub const fn no_escape(mut self) -> Self {
        self.escape = None;
        self
    }
}

/// In a block comment; the low bits count how deep.
pub(super) const COMMENT: u32 = 1 << 30;
/// In a string; the low bits say which kind.
pub(super) const STRING: u32 = 2 << 30;
pub(super) const KIND: u32 = 3 << 30;

/// Where the number that starts at `i` ends. A `.` belongs to it only before a digit and
/// once, so that `1.max(2)` and `0..10` keep their dots.
pub(super) fn number_end(line: &[u8], i: usize) -> usize {
    let based = matches!(
        line.get(i..i + 2),
        Some(b"0x" | b"0X" | b"0b" | b"0B" | b"0o" | b"0O")
    );
    let digit = |at: usize| line.get(at).is_some_and(u8::is_ascii_digit);
    let mut j = i;
    let mut dot = false;
    while let Some(&c) = line.get(j) {
        if c.is_ascii_alphanumeric() || c == b'_' {
            j += 1;
        } else if c == b'.' && !dot && !based && digit(j + 1) {
            dot = true;
            j += 2;
        } else if matches!(c, b'+' | b'-')
            && !based
            && matches!(line[j - 1], b'e' | b'E')
            && digit(j + 1)
        {
            j += 2;
        } else {
            break;
        }
    }
    j
}

/// Where the identifier that starts at `i` ends.
pub(super) fn word_end(line: &[u8], i: usize) -> usize {
    i + line[i..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
        .count()
}

/// The length of the char at `i`.
pub(super) fn step(line: &str, i: usize) -> usize {
    line[i..].chars().next().map_or(1, char::len_utf8)
}

/// Scans a string body from `i`: where it ends, and whether it was closed.
pub(super) fn string_end(
    line: &str,
    mut i: usize,
    close: &str,
    escape: Option<char>,
) -> (usize, bool) {
    while i < line.len() {
        if line[i..].starts_with(close) {
            let end = i + close.len();
            if escape.is_some_and(|c| close.starts_with(c)) && line[end..].starts_with(close) {
                i = end + close.len();
                continue;
            }
            return (end, true);
        }
        let c = line[i..].chars().next().unwrap_or_default();
        i += c.len_utf8();
        if Some(c) == escape && i < line.len() {
            i += step(line, i);
        }
    }
    (line.len(), false)
}

pub(super) fn line(rules: &CLike, line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
    let bytes = line.as_bytes();
    let mut i = 0;
    match (state.0 & KIND, rules.block_comment) {
        (COMMENT, Some((_, close))) => {
            let end = line.find(close).map(|at| at + close.len());
            push(out, 0, end.unwrap_or(line.len()), TokenKind::Comment);
            let Some(end) = end else {
                return state;
            };
            i = end;
        }
        (STRING, _) => {
            if let Some(quote) = rules.quotes.get((state.0 & !KIND) as usize) {
                let (end, closed) = string_end(line, 0, quote.close, quote.escape);
                push(out, 0, end, TokenKind::StringLit);
                if !closed {
                    return state;
                }
                i = end;
            }
        }
        _ => {}
    }
    while i < line.len() {
        let rest = &line[i..];
        if rules
            .line_comment
            .is_some_and(|mark| rest.starts_with(mark))
        {
            push(out, i, line.len(), TokenKind::Comment);
            break;
        }
        if let Some((open, close)) = rules.block_comment
            && rest.starts_with(open)
        {
            let body = i + open.len();
            let end = line[body..].find(close).map(|at| body + at + close.len());
            push(out, i, end.unwrap_or(line.len()), TokenKind::Comment);
            let Some(end) = end else {
                return LineState(COMMENT);
            };
            i = end;
            continue;
        }
        let quote = rules
            .quotes
            .iter()
            .enumerate()
            .find(|(_, q)| !q.open.is_empty() && rest.starts_with(q.open));
        if let Some((index, quote)) = quote {
            let (end, closed) = string_end(line, i + quote.open.len(), quote.close, quote.escape);
            push(out, i, end, TokenKind::StringLit);
            if !closed && quote.multiline {
                return LineState(STRING | index as u32);
            }
            i = end;
            continue;
        }
        let c = bytes[i];
        let (end, kind) = if c.is_ascii_digit() {
            (number_end(bytes, i), TokenKind::Number)
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = word_end(bytes, i);
            let word = &line[i..end];
            let kind = if rules.keywords.contains(&word) {
                TokenKind::Keyword
            } else if rules.types.contains(&word)
                || rules.capitalized_types && c.is_ascii_uppercase()
            {
                TokenKind::TypeName
            } else {
                TokenKind::Plain
            };
            (end, kind)
        } else {
            (i + step(line, i), TokenKind::Plain)
        };
        push(out, i, end, kind);
        i = end;
    }
    LineState::default()
}
