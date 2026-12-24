//! Rust: comments nest, strings may go over lines and be raw, and `'` also starts a
//! lifetime, which the C family rules cannot tell.

use super::c_like::{COMMENT, KIND, STRING, number_end, step, string_end, word_end};
use super::{LineState, Token, TokenKind, push};

/// In a raw string; the low bits count its `#`.
const RAW: u32 = 3 << 30;

fn is_keyword(word: &str) -> bool {
    matches!(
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
    )
}

/// Where the comment that is `depth` deep at `i` ends, or how deep it still is.
fn comment(line: &[u8], mut i: usize, mut depth: u32) -> Result<usize, u32> {
    while i < line.len() {
        match line.get(i..i + 2) {
            Some(b"*/") => {
                i += 2;
                depth -= 1;
                if depth == 0 {
                    return Ok(i);
                }
            }
            Some(b"/*") => {
                i += 2;
                depth = depth.saturating_add(1);
            }
            _ => i += 1,
        }
    }
    Err(depth)
}

/// Where the raw string whose body starts at `i` ends, if it does on this line.
fn raw_end(line: &str, mut i: usize, hashes: u32) -> Option<usize> {
    while let Some(at) = line.get(i..)?.find('"') {
        let after = i + at + 1;
        let found = line[after..]
            .bytes()
            .take(hashes as usize)
            .take_while(|&c| c == b'#')
            .count();
        if found == hashes as usize {
            return Some(after + found);
        }
        i = after;
    }
    None
}

/// The `#`s of a raw string that starts at `i`, and where its body starts.
fn raw_open(line: &[u8], i: usize) -> Option<(u32, usize)> {
    let r = i + usize::from(matches!(line[i], b'b' | b'c'));
    if line.get(r) != Some(&b'r') {
        return None;
    }
    let hashes = line[r + 1..].iter().take_while(|&&c| c == b'#').count();
    let quote = r + 1 + hashes;
    (line.get(quote) == Some(&b'"')).then_some((hashes as u32, quote + 1))
}

/// Where a char literal that starts with the `'` at `i` ends; `None` for a lifetime.
fn char_end(line: &str, i: usize) -> Option<usize> {
    let body = i + 1;
    match line[body..].chars().next()? {
        '\\' => Some(string_end(line, body, "'", Some('\\')).0),
        c => {
            let end = body + c.len_utf8();
            (line.as_bytes().get(end) == Some(&b'\'')).then_some(end + 1)
        }
    }
}

pub(super) fn line(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
    let bytes = line.as_bytes();
    let count = state.0 & !KIND;
    let mut i = match state.0 & KIND {
        COMMENT => match comment(bytes, 0, count.max(1)) {
            Ok(end) => {
                push(out, 0, end, TokenKind::Comment);
                end
            }
            Err(depth) => {
                push(out, 0, line.len(), TokenKind::Comment);
                return LineState(COMMENT | depth);
            }
        },
        STRING => {
            let (end, closed) = string_end(line, 0, "\"", Some('\\'));
            push(out, 0, end, TokenKind::StringLit);
            if !closed {
                return state;
            }
            end
        }
        RAW => {
            let Some(end) = raw_end(line, 0, count) else {
                push(out, 0, line.len(), TokenKind::StringLit);
                return state;
            };
            push(out, 0, end, TokenKind::StringLit);
            end
        }
        _ => 0,
    };
    while i < line.len() {
        let c = bytes[i];
        let next = bytes.get(i + 1).copied();
        if c == b'/' && next == Some(b'/') {
            push(out, i, line.len(), TokenKind::Comment);
            break;
        }
        if c == b'/' && next == Some(b'*') {
            match comment(bytes, i + 2, 1) {
                Ok(end) => {
                    push(out, i, end, TokenKind::Comment);
                    i = end;
                }
                Err(depth) => {
                    push(out, i, line.len(), TokenKind::Comment);
                    return LineState(COMMENT | depth);
                }
            }
            continue;
        }
        if matches!(c, b'r' | b'b' | b'c')
            && let Some((hashes, body)) = raw_open(bytes, i)
        {
            let Some(end) = raw_end(line, body, hashes) else {
                push(out, i, line.len(), TokenKind::StringLit);
                return LineState(RAW | hashes);
            };
            push(out, i, end, TokenKind::StringLit);
            i = end;
            continue;
        }
        // `b"..."`, `c"..."` and `b'x'` are the literal with a letter before it.
        let prefix = usize::from(
            c == b'b' && matches!(next, Some(b'"' | b'\'')) || c == b'c' && next == Some(b'"'),
        );
        let quote = bytes[i + prefix];
        if quote == b'"' {
            let (end, closed) = string_end(line, i + prefix + 1, "\"", Some('\\'));
            push(out, i, end, TokenKind::StringLit);
            if !closed {
                return LineState(STRING);
            }
            i = end;
            continue;
        }
        let (end, kind) = if quote == b'\'' {
            match char_end(line, i + prefix) {
                Some(end) => (end, TokenKind::StringLit),
                None => (i + prefix + 1, TokenKind::Plain),
            }
        } else if c.is_ascii_digit() {
            (number_end(bytes, i), TokenKind::Number)
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = word_end(bytes, i);
            let kind = if is_keyword(&line[i..end]) {
                TokenKind::Keyword
            } else if c.is_ascii_uppercase() {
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
