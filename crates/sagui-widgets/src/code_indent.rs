//! Indenting in `code_box`: what Enter, Tab, Shift+Tab and Escape do there.

use crate::edit_command::{EditCommand, command_for};
use crate::text_edit::{EditPolicy, Outcome, TextBuffer};
use sagui_core::event::{Event, ImeEvent, Key, Modifiers};
use unicode_segmentation::UnicodeSegmentation;

/// Why the next Tab moves the focus instead of indenting.
#[derive(Default, PartialEq)]
enum Leave {
    #[default]
    No,
    /// The focus came in by Tab and nothing was typed, selected or moved since.
    Arrived,
    /// Escape was pressed.
    Escaped,
}

#[derive(Default)]
pub(crate) struct Keys {
    leave: Leave,
}

/// How this box indents.
#[derive(Clone, Copy)]
pub(crate) struct Style {
    /// Tab indents.
    pub tab: bool,
    pub tab_width: usize,
    /// The characters after which Enter goes one level deeper.
    pub after: &'static str,
}

impl Keys {
    pub fn focused_by_tab(&mut self) {
        self.leave = Leave::Arrived;
    }

    pub fn touched(&mut self) {
        self.leave = Leave::No;
    }

    /// Sees every key before anything else does. True for the Escape that stays here.
    pub fn preview(&mut self, key: Key, modifiers: Modifiers, tab_indents: bool) -> bool {
        if self.leave == Leave::Escaped {
            if key != Key::Tab || !(modifiers - Modifiers::SHIFT).is_empty() {
                self.leave = Leave::No;
            }
            return false;
        }
        let taken = tab_indents && key == Key::Escape && modifiers.is_empty();
        if taken {
            self.leave = Leave::Escaped;
        }
        taken
    }

    /// What the box does with `event` itself. `None` leaves it to the text editor.
    pub fn event(
        &mut self,
        buf: &mut TextBuffer,
        event: &Event,
        policy: EditPolicy,
        style: Style,
    ) -> Option<Outcome> {
        match event {
            Event::FocusLost
            | Event::PointerDown { .. }
            | Event::TextInput(_)
            | Event::ReplaceText { .. } => self.touched(),
            Event::Ime(ImeEvent::Preedit { text, .. } | ImeEvent::Commit(text))
                if !text.is_empty() =>
            {
                self.touched()
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
            } if policy.editable
                && style.tab
                && self.leave == Leave::No
                && (*modifiers - Modifiers::SHIFT).is_empty() =>
            {
                buf.end_composition();
                let back = modifiers.contains(Modifiers::SHIFT);
                return Some(outcome(tab(buf, policy, style, back)));
            }
            Event::KeyDown { key, modifiers } => {
                let command = command_for(*key, *modifiers);
                if command.is_some_and(|c| c != EditCommand::Copy) {
                    self.touched();
                }
                if command == Some(EditCommand::InsertNewline) && policy.editable {
                    buf.end_composition();
                    return Some(outcome(newline(buf, policy, style)));
                }
            }
            _ => {}
        }
        None
    }
}

fn outcome(changed: bool) -> Outcome {
    if changed {
        Outcome::Edited
    } else {
        Outcome::Handled
    }
}

/// One level: `tab_width` spaces, or a tab if the text is already indented with tabs.
fn unit(text: &str, tab_width: usize) -> String {
    if text.split('\n').any(|line| line.starts_with('\t')) {
        "\t".into()
    } else {
        " ".repeat(tab_width)
    }
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

/// The break and the indentation of the new line, together or not at all.
fn newline(buf: &mut TextBuffer, policy: EditPolicy, style: Style) -> bool {
    let (start, end) = buf.selection_or_caret();
    let text = &buf.cached_text;
    let head = &text[..byte_at(text, start)];
    let line = &head[head.rfind('\n').map_or(0, |i| i + 1)..];
    let kept = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut with = format!("\n{}", &line[..kept]);
    let opens = line
        .trim_end_matches([' ', '\t'])
        .chars()
        .next_back()
        .is_some_and(|c| style.after.contains(c));
    if opens {
        with += &unit(text, style.tab_width);
    }
    buf.insert_whole(policy, (start, end), &with)
}

/// The columns `line` takes, with its tabs going to the next stop.
fn columns(line: &str, tab_width: usize) -> usize {
    line.graphemes(true).fold(0, |column, g| {
        column
            + if g == "\t" {
                tab_width - column % tab_width
            } else {
                1
            }
    })
}

/// How many characters one level is at the start of `line`.
fn level(line: &str, tab_width: usize) -> usize {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    // A tab after too few spaces for a level completes it.
    if spaces < tab_width && line[spaces..].starts_with('\t') {
        spaces + 1
    } else {
        spaces.min(tab_width)
    }
}

fn tab(buf: &mut TextBuffer, policy: EditPolicy, style: Style, back: bool) -> bool {
    let (start, end) = buf.selection_or_caret();
    let text = &buf.cached_text;
    let (b0, b1) = (byte_at(text, start), byte_at(text, end));
    let line_start = |byte: usize| text[..byte].rfind('\n').map_or(0, |i| i + 1);
    let several = text[b0..b1].contains('\n');
    let width = style.tab_width;
    if !back && !several {
        let unit = unit(text, width);
        let with = if unit == "\t" {
            unit
        } else {
            " ".repeat(width - columns(&text[line_start(b0)..b0], width) % width)
        };
        return buf.insert_whole(policy, (start, end), &with);
    }

    // Whole lines. A selection that ends at the start of a line leaves that one out.
    let last = if several && text[..b1].ends_with('\n') {
        b1 - 1
    } else {
        b1
    };
    let from = line_start(b0);
    let to = text[last..].find('\n').map_or(text.len(), |i| last + i);
    let unit = unit(text, width);
    let block_start = text[..from].chars().count();
    let block = &text[from..to];
    let selection = (buf.anchor, buf.caret);

    let mut out = String::with_capacity(block.len());
    // The old position of each line, what was added or removed there, and its new one.
    let mut lines = Vec::new();
    let (mut old_at, mut new_at) = (block_start, block_start);
    for (i, line) in block.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let old_len = line.chars().count();
        let (added, removed) = if back {
            (0, level(line, width))
        } else if line.is_empty() {
            (0, 0)
        } else {
            out.push_str(&unit);
            (unit.len(), 0)
        };
        out.push_str(&line[removed..]);
        lines.push((old_at, old_len, new_at, added, removed));
        old_at += old_len + 1;
        new_at += old_len + added - removed + 1;
    }
    if out == block {
        return false;
    }
    let block_end = old_at - 1;
    let grown = new_at as isize - old_at as isize;
    let moved = |pos: usize| {
        if pos < block_start {
            return pos;
        }
        if pos > block_end {
            return pos.saturating_add_signed(grown);
        }
        let &(old, _, new, added, removed) = lines
            .iter()
            .rfind(|line| line.0 <= pos)
            .unwrap_or(&lines[0]);
        let column = pos - old;
        // A selection that begins at the start of a line keeps the new indentation in it.
        let keep = several && column == 0 && pos == start;
        new + if keep {
            0
        } else {
            (column + added).saturating_sub(removed)
        }
    };
    let (anchor, caret) = (moved(selection.0), moved(selection.1));
    let changed = buf.insert_whole(policy, (block_start, block_end), &out);
    if changed {
        buf.select(anchor, caret);
    }
    changed
}
