//! Shared syntax tokenizer used by [`SyntaxViewer`](crate::syntax_viewer::SyntaxViewer)
//! and the highlighting mode of [`MultiLineTextBox`](crate::multiline_textbox::MultiLineTextBox).
//!
//! [`tokenize`] splits a whole document into per-line runs of [`Token`]s. Positions are
//! **char** indices relative to the start of each line (lines are split on `'\n'`, so a
//! document with `n` newlines always yields `n + 1` lines). The XML tokenizer carries its
//! state across lines (inside a comment, CDATA section, processing instruction, tag or
//! attribute value). In every language, `{{placeholder}}` spans are highlighted as
//! [`TokenKind::Placeholder`].

use sagui_core::color::Color;
use sagui_core::reactive::{IntoReactive, ReactiveProp};
use sagui_core::style::Theme;

/// Language used for syntax highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyntaxLanguage {
    #[default]
    Rust,
    Json,
    CSharp,
    /// XML / SOAP envelopes / HTML-like markup.
    Xml,
    /// No highlighting beyond `{{placeholder}}` spans.
    Plain,
}

impl IntoReactive<SyntaxLanguage> for SyntaxLanguage {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

/// Classification of a highlighted run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// `{{placeholder}}` template variable (any language).
    Placeholder,
}

/// A run of `len` chars starting at char `start` within its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub len: usize,
    pub kind: TokenKind,
}

impl Token {
    pub fn end(&self) -> usize {
        self.start + self.len
    }
}

/// Theme-aware color for a token kind.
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

/// Run-length builder: one `push(kind)` per char, `newline()` per `'\n'`.
struct LineRuns {
    lines: Vec<Vec<Token>>,
    current: Vec<Token>,
    col: usize,
}

impl LineRuns {
    fn new() -> Self {
        Self {
            lines: Vec::new(),
            current: Vec::new(),
            col: 0,
        }
    }

    fn push(&mut self, kind: TokenKind) {
        match self.current.last_mut() {
            Some(last) if last.kind == kind && last.end() == self.col => last.len += 1,
            _ => self.current.push(Token {
                start: self.col,
                len: 1,
                kind,
            }),
        }
        self.col += 1;
    }

    fn push_n(&mut self, kind: TokenKind, n: usize) {
        for _ in 0..n {
            self.push(kind);
        }
    }

    fn newline(&mut self) {
        self.lines.push(std::mem::take(&mut self.current));
        self.col = 0;
    }

    fn finish(mut self) -> Vec<Vec<Token>> {
        self.newline();
        self.lines
    }
}

/// Tokenizes a whole document into per-line token runs (`text.split('\n')` lines).
pub fn tokenize(lang: SyntaxLanguage, text: &str) -> Vec<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut lines = match lang {
        SyntaxLanguage::Xml => tokenize_xml(&mut XmlState::default(), &chars),
        SyntaxLanguage::Plain => {
            let mut runs = LineRuns::new();
            for &c in &chars {
                if c == '\n' {
                    runs.newline();
                } else {
                    runs.push(TokenKind::Plain);
                }
            }
            runs.finish()
        }
        _ => {
            let mut out = Vec::new();
            for line in chars.split(|&c| c == '\n') {
                out.push(tokenize_code_line(lang, line));
            }
            out
        }
    };
    for (line_tokens, line_chars) in lines.iter_mut().zip(chars.split(|&c| c == '\n')) {
        apply_placeholders(line_tokens, line_chars);
    }
    lines
}

/// Finds `{{...}}` spans (closed on the same line) as `(start, end)` char ranges.
fn placeholder_ranges(line: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < line.len() {
        if line[i] == '{' && line[i + 1] == '{' {
            let mut j = i + 2;
            let mut close = None;
            while j + 1 < line.len() {
                if line[j] == '}' && line[j + 1] == '}' {
                    close = Some(j + 2);
                    break;
                }
                j += 1;
            }
            match close {
                Some(end) => {
                    out.push((i, end));
                    i = end;
                }
                None => break,
            }
        } else {
            i += 1;
        }
    }
    out
}

fn apply_placeholders(tokens: &mut Vec<Token>, line: &[char]) {
    let ranges = placeholder_ranges(line);
    if ranges.is_empty() {
        return;
    }
    let mut kinds = vec![TokenKind::Plain; line.len()];
    for t in tokens.iter() {
        for k in kinds.iter_mut().skip(t.start).take(t.len) {
            *k = t.kind;
        }
    }
    for (a, b) in ranges {
        for k in &mut kinds[a..b] {
            *k = TokenKind::Placeholder;
        }
    }
    let mut runs = LineRuns::new();
    for k in kinds {
        runs.push(k);
    }
    *tokens = runs.finish().swap_remove(0);
}

fn is_keyword(lang: SyntaxLanguage, word: &str) -> bool {
    match lang {
        SyntaxLanguage::Rust => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "for"
                | "in"
                | "if"
                | "else"
                | "match"
                | "return"
                | "use"
                | "mod"
                | "move"
                | "true"
                | "false"
                | "const"
                | "static"
                | "where"
                | "as"
                | "while"
                | "loop"
                | "break"
                | "continue"
                | "async"
                | "await"
                | "self"
                | "Self"
        ),
        SyntaxLanguage::CSharp => matches!(
            word,
            "public"
                | "private"
                | "protected"
                | "internal"
                | "class"
                | "struct"
                | "record"
                | "interface"
                | "void"
                | "var"
                | "return"
                | "new"
                | "static"
                | "readonly"
                | "if"
                | "else"
                | "for"
                | "foreach"
                | "while"
                | "switch"
                | "case"
                | "using"
                | "namespace"
                | "true"
                | "false"
                | "null"
                | "async"
                | "await"
        ),
        SyntaxLanguage::Json => matches!(word, "true" | "false" | "null"),
        SyntaxLanguage::Xml | SyntaxLanguage::Plain => false,
    }
}

/// Stateless per-line tokenizer for the C-like languages (Rust / JSON / C#).
fn tokenize_code_line(lang: SyntaxLanguage, line: &[char]) -> Vec<Token> {
    let mut runs = LineRuns::new();
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        // Line comment
        if c == '/' && line.get(i + 1) == Some(&'/') {
            runs.push_n(TokenKind::Comment, line.len() - i);
            break;
        }
        // String literal
        if c == '"' {
            let start = i;
            i += 1;
            while i < line.len() {
                if line[i] == '\\' && i + 1 < line.len() {
                    i += 2;
                } else if line[i] == '"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            runs.push_n(TokenKind::StringLit, i - start);
            continue;
        }
        // Number
        if c.is_ascii_digit() {
            let start = i;
            while i < line.len()
                && (line[i].is_ascii_alphanumeric() || line[i] == '.' || line[i] == '_')
            {
                i += 1;
            }
            runs.push_n(TokenKind::Number, i - start);
            continue;
        }
        // Identifier / keyword / type
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < line.len() && (line[i].is_ascii_alphanumeric() || line[i] == '_') {
                i += 1;
            }
            let word: String = line[start..i].iter().collect();
            let kind = if is_keyword(lang, &word) {
                TokenKind::Keyword
            } else if c.is_ascii_uppercase() {
                TokenKind::TypeName
            } else {
                TokenKind::Plain
            };
            runs.push_n(kind, i - start);
            continue;
        }
        runs.push(TokenKind::Plain);
        i += 1;
    }
    runs.finish().swap_remove(0)
}

/// Where a line starts: what of an earlier line is still open. Only XML has such a state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum XmlState {
    #[default]
    Text,
    Comment,
    CData,
    /// `<? ... ?>`
    Pi,
    /// `<! ... >` (DOCTYPE and friends)
    Decl,
    /// Right after `<` / `</`: consuming the element name.
    TagName,
    /// Inside a start/end tag, between attributes.
    InTag,
    /// Inside a quoted attribute value; holds the quote char.
    AttrValue(char),
}

fn starts_with(chars: &[char], i: usize, pat: &str) -> bool {
    pat.chars()
        .enumerate()
        .all(|(k, p)| chars.get(i + k) == Some(&p))
}

fn is_xml_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

/// Length of an entity reference starting at `chars[i] == '&'`, if well-formed.
fn entity_len(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < chars.len() && j - i <= 32 {
        let c = chars[j];
        if c == ';' {
            return (j > i + 1).then_some(j + 1 - i);
        }
        if !(c.is_ascii_alphanumeric() || c == '#') {
            return None;
        }
        j += 1;
    }
    None
}

/// Tokenizes one line (without its `\n`) that starts in `state`, and leaves in `state`
/// where the next line starts. Line by line, this equals [`tokenize`].
pub(crate) fn tokenize_line(
    lang: SyntaxLanguage,
    state: &mut XmlState,
    line: &[char],
) -> Vec<Token> {
    let mut tokens = match lang {
        SyntaxLanguage::Xml => tokenize_xml(state, line).swap_remove(0),
        SyntaxLanguage::Plain => {
            let mut runs = LineRuns::new();
            runs.push_n(TokenKind::Plain, line.len());
            runs.finish().swap_remove(0)
        }
        _ => tokenize_code_line(lang, line),
    };
    apply_placeholders(&mut tokens, line);
    tokens
}

/// XML tokenizer whose state survives across lines.
fn tokenize_xml(state: &mut XmlState, chars: &[char]) -> Vec<Vec<Token>> {
    use TokenKind as K;
    let mut runs = LineRuns::new();
    let mut i = 0;
    // Emits `n` chars with `kind`, honoring embedded newlines.
    let emit = |runs: &mut LineRuns, i: &mut usize, n: usize, kind: TokenKind| {
        for _ in 0..n {
            if *i >= chars.len() {
                break;
            }
            if chars[*i] == '\n' {
                runs.newline();
            } else {
                runs.push(kind);
            }
            *i += 1;
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            runs.newline();
            i += 1;
            continue;
        }
        match *state {
            XmlState::Text => {
                if starts_with(chars, i, "<!--") {
                    emit(&mut runs, &mut i, 4, K::Comment);
                    *state = XmlState::Comment;
                } else if starts_with(chars, i, "<![CDATA[") {
                    emit(&mut runs, &mut i, 9, K::CData);
                    *state = XmlState::CData;
                } else if starts_with(chars, i, "<?") {
                    emit(&mut runs, &mut i, 2, K::ProcessingInstruction);
                    *state = XmlState::Pi;
                } else if starts_with(chars, i, "<!") {
                    emit(&mut runs, &mut i, 2, K::ProcessingInstruction);
                    *state = XmlState::Decl;
                } else if starts_with(chars, i, "</") {
                    emit(&mut runs, &mut i, 2, K::Tag);
                    *state = XmlState::TagName;
                } else if c == '<' {
                    emit(&mut runs, &mut i, 1, K::Tag);
                    *state = XmlState::TagName;
                } else if c == '&' {
                    match entity_len(chars, i) {
                        Some(n) => emit(&mut runs, &mut i, n, K::Entity),
                        None => emit(&mut runs, &mut i, 1, K::Plain),
                    }
                } else {
                    emit(&mut runs, &mut i, 1, K::Plain);
                }
            }
            XmlState::Comment => {
                if starts_with(chars, i, "-->") {
                    emit(&mut runs, &mut i, 3, K::Comment);
                    *state = XmlState::Text;
                } else {
                    emit(&mut runs, &mut i, 1, K::Comment);
                }
            }
            XmlState::CData => {
                if starts_with(chars, i, "]]>") {
                    emit(&mut runs, &mut i, 3, K::CData);
                    *state = XmlState::Text;
                } else {
                    emit(&mut runs, &mut i, 1, K::CData);
                }
            }
            XmlState::Pi => {
                if starts_with(chars, i, "?>") {
                    emit(&mut runs, &mut i, 2, K::ProcessingInstruction);
                    *state = XmlState::Text;
                } else {
                    emit(&mut runs, &mut i, 1, K::ProcessingInstruction);
                }
            }
            XmlState::Decl => {
                emit(&mut runs, &mut i, 1, K::ProcessingInstruction);
                if c == '>' {
                    *state = XmlState::Text;
                }
            }
            XmlState::TagName => {
                if is_xml_name_char(c) {
                    emit(&mut runs, &mut i, 1, K::Tag);
                } else {
                    *state = XmlState::InTag;
                }
            }
            XmlState::InTag => {
                if c == '>' {
                    emit(&mut runs, &mut i, 1, K::Tag);
                    *state = XmlState::Text;
                } else if starts_with(chars, i, "/>") {
                    emit(&mut runs, &mut i, 2, K::Tag);
                    *state = XmlState::Text;
                } else if c == '"' || c == '\'' {
                    emit(&mut runs, &mut i, 1, K::AttrValue);
                    *state = XmlState::AttrValue(c);
                } else if is_xml_name_char(c) {
                    emit(&mut runs, &mut i, 1, K::AttrName);
                } else {
                    emit(&mut runs, &mut i, 1, K::Plain);
                }
            }
            XmlState::AttrValue(q) => {
                if c == '&' {
                    match entity_len(chars, i) {
                        Some(n) => emit(&mut runs, &mut i, n, K::Entity),
                        None => emit(&mut runs, &mut i, 1, K::AttrValue),
                    }
                } else {
                    emit(&mut runs, &mut i, 1, K::AttrValue);
                    if c == q {
                        *state = XmlState::InTag;
                    }
                }
            }
        }
    }
    runs.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(lang: SyntaxLanguage, text: &str) -> Vec<Vec<(String, TokenKind)>> {
        let lines: Vec<Vec<char>> = text.split('\n').map(|l| l.chars().collect()).collect();
        tokenize(lang, text)
            .into_iter()
            .zip(lines)
            .map(|(toks, line)| {
                toks.into_iter()
                    .map(|t| (line[t.start..t.end()].iter().collect(), t.kind))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn tokens_cover_every_char_of_every_line() {
        let text = "<a x=\"1\">\n  &amp; {{v}}\n<!-- c\n -->é</a>\n";
        let toks = tokenize(SyntaxLanguage::Xml, text);
        assert_eq!(toks.len(), text.split('\n').count());
        for (line, ts) in text.split('\n').zip(&toks) {
            let covered: usize = ts.iter().map(|t| t.len).sum();
            assert_eq!(covered, line.chars().count());
            let mut col = 0;
            for t in ts {
                assert_eq!(t.start, col);
                col = t.end();
            }
        }
    }

    #[test]
    fn xml_tags_attributes_entities() {
        let s = spans(
            SyntaxLanguage::Xml,
            "<soap:Body id='b1'>a &lt; b</soap:Body>",
        );
        assert_eq!(
            s[0],
            vec![
                ("<soap:Body".into(), TokenKind::Tag),
                (" ".into(), TokenKind::Plain),
                ("id".into(), TokenKind::AttrName),
                ("=".into(), TokenKind::Plain),
                ("'b1'".into(), TokenKind::AttrValue),
                (">".into(), TokenKind::Tag),
                ("a ".into(), TokenKind::Plain),
                ("&lt;".into(), TokenKind::Entity),
                (" b".into(), TokenKind::Plain),
                ("</soap:Body>".into(), TokenKind::Tag),
            ]
        );
    }

    #[test]
    fn xml_state_carries_across_lines() {
        let s = spans(
            SyntaxLanguage::Xml,
            "<?xml version=\"1.0\"?>\n<!-- one\ntwo -->\n<a\n  b=\"multi\nline\">\n<![CDATA[x\n<y>]]>",
        );
        assert_eq!(
            s[0],
            vec![(
                "<?xml version=\"1.0\"?>".into(),
                TokenKind::ProcessingInstruction
            )]
        );
        assert_eq!(s[1], vec![("<!-- one".into(), TokenKind::Comment)]);
        assert_eq!(s[2], vec![("two -->".into(), TokenKind::Comment)]);
        assert_eq!(s[3], vec![("<a".into(), TokenKind::Tag)]);
        assert_eq!(
            s[4],
            vec![
                ("  ".into(), TokenKind::Plain),
                ("b".into(), TokenKind::AttrName),
                ("=".into(), TokenKind::Plain),
                ("\"multi".into(), TokenKind::AttrValue),
            ]
        );
        assert_eq!(
            s[5],
            vec![
                ("line\"".into(), TokenKind::AttrValue),
                (">".into(), TokenKind::Tag)
            ]
        );
        assert_eq!(s[6], vec![("<![CDATA[x".into(), TokenKind::CData)]);
        assert_eq!(s[7], vec![("<y>]]>".into(), TokenKind::CData)]);
    }

    #[test]
    fn placeholders_in_any_language() {
        let s = spans(SyntaxLanguage::Xml, "<id attr=\"{{a}}\">{{ b }}</id>");
        assert!(s[0].contains(&("{{a}}".into(), TokenKind::Placeholder)));
        assert!(s[0].contains(&("{{ b }}".into(), TokenKind::Placeholder)));
        let s = spans(SyntaxLanguage::Plain, "x {{y}} {{unclosed");
        assert_eq!(
            s[0],
            vec![
                ("x ".into(), TokenKind::Plain),
                ("{{y}}".into(), TokenKind::Placeholder),
                (" {{unclosed".into(), TokenKind::Plain),
            ]
        );
        let s = spans(SyntaxLanguage::Rust, "let s = \"{{name}}\";");
        assert!(s[0].contains(&("{{name}}".into(), TokenKind::Placeholder)));
    }

    #[test]
    fn rust_tokens_still_classified() {
        let s = spans(SyntaxLanguage::Rust, "fn main() { let x = 42; } // hi");
        assert_eq!(s[0][0], ("fn".into(), TokenKind::Keyword));
        assert!(s[0].contains(&("42".into(), TokenKind::Number)));
        assert_eq!(s[0].last().unwrap(), &("// hi".into(), TokenKind::Comment));
    }
}
