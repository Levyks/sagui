//! Syntax highlighting for [`code_box`](crate::code_box).
//!
//! A [`Language`] is a small value: a name and a function that highlights one line. The
//! built-in ones are constants ([`RUST`], [`CSHARP`], [`JSON`], [`XML`], [`PROTOBUF`],
//! [`PLAIN`]), and
//! an application makes its own with [`Language::new`] or, for languages in the C family,
//! [`Language::c_like`]. A program holds only the languages it names.
//!
//! A line is highlighted on its own, with the [`LineState`] the line before it ended in,
//! so that a comment or a string that goes over several lines carries on.
//!
//! ```
//! use sagui_widgets::syntax::{Language, LineState, Token, TokenKind};
//!
//! /// Lines that start with `#` are comments.
//! fn highlight(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
//!     if line.starts_with('#') {
//!         out.push(Token::new(0..line.len(), TokenKind::Comment));
//!     }
//!     state
//! }
//! const CONFIG: Language = Language::new("config", highlight);
//! ```

mod c_like;
mod rust;
mod xml;

pub use c_like::{CLike, Quote};

use sagui_core::color::Color;
use sagui_core::reactive::{IntoReactive, ReactiveProp};
use sagui_core::style::Theme;
use std::ops::Range;

/// Classification of a highlighted run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TokenKind {
    Plain,
    Keyword,
    StringLit,
    Comment,
    Number,
    TypeName,
    /// XML tag name and its `<`, `</`, `>`, `/>` brackets.
    Tag,
    /// XML attribute name.
    AttrName,
    /// XML attribute value, including its quotes.
    AttrValue,
    /// Character / entity reference (`&amp;`, `&#10;`, `&#x1F;`).
    Entity,
    /// `<![CDATA[ ... ]]>` section.
    CData,
    /// Processing instruction (`<?xml ... ?>`) or declaration (`<!DOCTYPE ...>`).
    ProcessingInstruction,
    /// `{{placeholder}}` template variable.
    Placeholder,
}

/// A highlighted run of one line: the bytes `start..end`.
///
/// What a language reports is not taken on trust: ranges are cut to the line and to char
/// boundaries, and where two overlap the one that starts first wins. What no token covers
/// is plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Token {
    pub start: usize,
    /// The byte after the last one of the token.
    pub end: usize,
    pub kind: TokenKind,
}

impl Token {
    /// A token of `kind` over the bytes in `range`.
    pub const fn new(range: Range<usize>, kind: TokenKind) -> Self {
        Self {
            start: range.start,
            end: range.end,
            kind,
        }
    }
}

/// Adds `start..end`, joined to the token before it if that has the same kind.
fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if end <= start {
        return;
    }
    match out.last_mut() {
        Some(last) if last.kind == kind && last.end == start => last.end = end,
        _ => out.push(Token::new(start..end, kind)),
    }
}

/// What a line leaves open for the next one, such as a comment. The meaning of the number
/// is up to the language; the first line of a document starts with the default, 0.
///
/// After an edit, lines are highlighted again from the edited one until a line starts in
/// the same state as before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LineState(pub u32);

/// Highlights one line, without its line break: pushes its tokens to `out` and returns
/// what the line leaves open.
pub type HighlightLine = fn(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState;

/// A language of [`code_box`](crate::code_box). Two are equal if they have the same name
/// and highlight with the same function and data.
#[derive(Clone, Copy)]
pub struct Language {
    name: &'static str,
    run: Run,
    indent_after: &'static str,
}

#[derive(Clone, Copy)]
enum Run {
    Line(HighlightLine),
    Data(
        fn(&CLike, &str, LineState, &mut Vec<Token>) -> LineState,
        &'static CLike,
    ),
}

impl Language {
    /// A language that `highlight` knows how to colour.
    pub const fn new(name: &'static str, highlight: HighlightLine) -> Self {
        Self {
            name,
            run: Run::Line(highlight),
            indent_after: "",
        }
    }

    /// A language of the C family, described by its words, comments and strings.
    pub const fn c_like(name: &'static str, rules: &'static CLike) -> Self {
        Self {
            name,
            run: Run::Data(c_like::line, rules),
            indent_after: "",
        }
    }

    /// The characters after which Enter in [`code_box`](crate::code_box) indents the new
    /// line one level more, such as `"{[("`. None unless this is called.
    pub const fn indent_after(mut self, chars: &'static str) -> Self {
        self.indent_after = chars;
        self
    }

    pub(crate) const fn opening(&self) -> &'static str {
        self.indent_after
    }

    /// The name of the language, as shown to the user.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Highlights one line, as [`code_box`](crate::code_box) does.
    pub fn highlight(&self, line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
        match self.run {
            Run::Line(highlight) => highlight(line, state, out),
            Run::Data(highlight, rules) => highlight(rules, line, state, out),
        }
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.indent_after == other.indent_after
            && match (self.run, other.run) {
                (Run::Line(a), Run::Line(b)) => std::ptr::eq(a as *const (), b as *const ()),
                (Run::Data(a, x), Run::Data(b, y)) => {
                    std::ptr::eq(a as *const (), b as *const ()) && std::ptr::eq(x, y)
                }
                _ => false,
            }
    }
}

impl Eq for Language {}

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Language({:?})", self.name)
    }
}

/// [`PLAIN`].
impl Default for Language {
    fn default() -> Self {
        PLAIN
    }
}

impl IntoReactive<Language> for Language {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

fn plain(_: &str, state: LineState, _: &mut Vec<Token>) -> LineState {
    state
}

/// No highlighting.
pub const PLAIN: Language = Language::new("Plain text", plain);

/// Rust, with nested comments, raw strings and lifetimes.
pub const RUST: Language = Language::new("Rust", rust::line).indent_after("{[(");

/// XML, SOAP envelopes and HTML-like markup.
pub const XML: Language = Language::new("XML", xml::line);

/// JSON, also with the comments some tools allow.
pub const JSON: Language = Language::c_like(
    "JSON",
    &CLike {
        keywords: &["true", "false", "null"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        quotes: &[Quote::new("\"", "\"")],
        ..CLike::EMPTY
    },
)
.indent_after("{[(");

/// C#, with verbatim and raw strings.
pub const CSHARP: Language = Language::c_like(
    "C#",
    &CLike {
        keywords: &[
            "public",
            "private",
            "protected",
            "internal",
            "class",
            "struct",
            "record",
            "interface",
            "void",
            "var",
            "return",
            "new",
            "static",
            "readonly",
            "if",
            "else",
            "for",
            "foreach",
            "while",
            "switch",
            "case",
            "using",
            "namespace",
            "true",
            "false",
            "null",
            "async",
            "await",
        ],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        // The longer openings first.
        quotes: &[
            Quote::new("\"\"\"", "\"\"\"").multiline().no_escape(),
            Quote::new("$@\"", "\"").multiline().doubled(),
            Quote::new("@$\"", "\"").multiline().doubled(),
            Quote::new("@\"", "\"").multiline().doubled(),
            Quote::new("\"", "\""),
            Quote::new("'", "'"),
        ],
        capitalized_types: true,
        ..CLike::EMPTY
    },
)
.indent_after("{[(");

/// Protocol Buffers: `.proto` files of proto2 and proto3.
pub const PROTOBUF: Language = Language::c_like(
    "Protocol Buffers",
    &CLike {
        keywords: &[
            "syntax",
            "edition",
            "package",
            "import",
            "public",
            "weak",
            "option",
            "message",
            "enum",
            "service",
            "rpc",
            "returns",
            "stream",
            "oneof",
            "map",
            "reserved",
            "extensions",
            "extend",
            "group",
            "optional",
            "required",
            "repeated",
            "true",
            "false",
        ],
        types: &[
            "double", "float", "int32", "int64", "uint32", "uint64", "sint32", "sint64", "fixed32",
            "fixed64", "sfixed32", "sfixed64", "bool", "string", "bytes",
        ],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        quotes: &[Quote::new("\"", "\""), Quote::new("'", "'")],
        capitalized_types: true,
        ..CLike::EMPTY
    },
)
.indent_after("{[(");

/// The colour of a token kind in `theme`.
pub fn token_color(kind: TokenKind, theme: &Theme) -> Color {
    let dark = theme.dark;
    let pick = |d: u32, l: u32| Color::from_hex(if dark { d } else { l });
    match kind {
        TokenKind::Plain => theme.colors.text,
        TokenKind::Comment => theme.colors.muted,
        TokenKind::Keyword => pick(0xC084FC, 0x7C3AED),
        TokenKind::StringLit | TokenKind::AttrValue => pick(0x86EFAC, 0x15803D),
        TokenKind::Number => pick(0xFCA5A5, 0xDC2626),
        TokenKind::TypeName | TokenKind::Tag => pick(0x60A5FA, 0x2563EB),
        TokenKind::AttrName => pick(0xFDBA74, 0xB45309),
        TokenKind::Entity => pick(0xF9A8D4, 0xBE185D),
        TokenKind::CData => pick(0x94A3B8, 0x64748B),
        TokenKind::ProcessingInstruction => pick(0xA5B4FC, 0x4F46E5),
        TokenKind::Placeholder => pick(0xFDE047, 0xC2410C),
    }
}

#[cfg(test)]
mod tests;
