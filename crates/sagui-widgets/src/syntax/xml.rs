//! XML and HTML-like markup. Comments, CDATA sections, processing instructions, tags and
//! attribute values may go over lines.

use super::c_like::step;
use super::{LineState, Token, TokenKind, push};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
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
    /// Inside a quoted attribute value; holds the quote.
    AttrValue(u8),
}

impl State {
    fn from(state: LineState) -> Self {
        match state.0 {
            1 => Self::Comment,
            2 => Self::CData,
            3 => Self::Pi,
            4 => Self::Decl,
            5 => Self::TagName,
            6 => Self::InTag,
            7 => Self::AttrValue(b'"'),
            8 => Self::AttrValue(b'\''),
            _ => Self::Text,
        }
    }

    fn kept(self) -> LineState {
        LineState(match self {
            Self::Text => 0,
            Self::Comment => 1,
            Self::CData => 2,
            Self::Pi => 3,
            Self::Decl => 4,
            Self::TagName => 5,
            Self::InTag => 6,
            Self::AttrValue(b'"') => 7,
            Self::AttrValue(_) => 8,
        })
    }
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

/// Length of an entity reference starting at `text`, which begins with `&`.
fn entity_len(text: &str) -> Option<usize> {
    for (i, c) in text.bytes().enumerate().skip(1).take(32) {
        if c == b';' {
            return (i > 1).then_some(i + 1);
        }
        if !(c.is_ascii_alphanumeric() || c == b'#') {
            return None;
        }
    }
    None
}

pub(super) fn line(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
    use TokenKind as K;
    let mut state = State::from(state);
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap_or_default();
        let one = step(line, i);
        // How far to go, and as what.
        let (len, kind) = match state {
            State::Text => {
                let opens = [
                    ("<!--", K::Comment, State::Comment),
                    ("<![CDATA[", K::CData, State::CData),
                    ("<?", K::ProcessingInstruction, State::Pi),
                    ("<!", K::ProcessingInstruction, State::Decl),
                    ("</", K::Tag, State::TagName),
                    ("<", K::Tag, State::TagName),
                ];
                if let Some(&(open, kind, next)) =
                    opens.iter().find(|(open, ..)| rest.starts_with(open))
                {
                    state = next;
                    (open.len(), kind)
                } else if let Some(len) = entity_len(rest).filter(|_| c == '&') {
                    (len, K::Entity)
                } else {
                    (one, K::Plain)
                }
            }
            State::Comment | State::CData | State::Pi => {
                let (close, kind) = match state {
                    State::Comment => ("-->", K::Comment),
                    State::CData => ("]]>", K::CData),
                    _ => ("?>", K::ProcessingInstruction),
                };
                if rest.starts_with(close) {
                    state = State::Text;
                    (close.len(), kind)
                } else {
                    (one, kind)
                }
            }
            State::Decl => {
                if c == '>' {
                    state = State::Text;
                }
                (one, K::ProcessingInstruction)
            }
            State::TagName => {
                if !is_name_char(c) {
                    state = State::InTag;
                    continue;
                }
                (one, K::Tag)
            }
            State::InTag => {
                if c == '>' || rest.starts_with("/>") {
                    state = State::Text;
                    (if c == '>' { 1 } else { 2 }, K::Tag)
                } else if c == '"' || c == '\'' {
                    state = State::AttrValue(c as u8);
                    (1, K::AttrValue)
                } else if is_name_char(c) {
                    (one, K::AttrName)
                } else {
                    (one, K::Plain)
                }
            }
            State::AttrValue(quote) => {
                if let Some(len) = entity_len(rest).filter(|_| c == '&') {
                    (len, K::Entity)
                } else {
                    if c == char::from(quote) {
                        state = State::InTag;
                    }
                    (one, K::AttrValue)
                }
            }
        };
        push(out, i, i + len, kind);
        i += len;
    }
    state.kept()
}
