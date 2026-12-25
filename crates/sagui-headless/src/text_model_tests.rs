//! Text fields against a model of them: what the field holds after every step.
use super::*;
use sagui_core::event::{Key, Modifiers};
use sagui_core::reactive::signal;
use sagui_widgets::{multi_line_text_box, password_box, text_box, vstack};

const NONE: Modifiers = Modifiers::empty();
const CTRL: Modifiers = Modifiers::CTRL;
const SHIFT: Modifiers = Modifiers::SHIFT;
/// None of these joins with a neighbour into one character.
const ATOMS: [&str; 6] = ["a", "b", " ", "é", "👨‍👩‍👧", "e\u{301}"];

/// The characters of a text made of [`ATOMS`] and line breaks.
fn characters(mut text: &str) -> impl Iterator<Item = String> {
    std::iter::from_fn(move || {
        let next = ATOMS
            .iter()
            .chain(&["\n"])
            // Deleting an accent leaves its letter.
            .chain(&["e"])
            .find(|atom| text.starts_with(**atom))?;
        text = &text[next.len()..];
        Some((*next).to_owned())
    })
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// The characters as the user sees them, and the two ends of the selection.
struct Model {
    text: Vec<String>,
    caret: usize,
    anchor: usize,
    max: usize,
}

impl Model {
    fn value(&self) -> String {
        self.text.concat()
    }

    fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    fn selected(&self) -> String {
        let (from, to) = self.selection();
        self.text[from..to].concat()
    }

    /// Puts as much of `new` as fits in place of the selection.
    fn insert(&mut self, new: &str) {
        let (from, to) = self.selection();
        let room = self.max - (self.text.len() - (to - from));
        let new: Vec<String> = characters(new).take(room).collect();
        if new.is_empty() && room == 0 {
            return;
        }
        self.caret = from + new.len();
        self.anchor = self.caret;
        self.text.splice(from..to, new);
    }

    fn delete(&mut self, from: usize, to: usize) {
        self.text.drain(from..to);
        (self.caret, self.anchor) = (from, from);
    }

    fn backspace(&mut self) {
        let (from, to) = self.selection();
        if from != to {
            self.delete(from, to);
        } else if from > 0 {
            // A wrong accent goes alone.
            if self.text[from - 1] == "e\u{301}" {
                self.text[from - 1] = "e".into();
            } else {
                self.delete(from - 1, from);
            }
        }
    }

    fn move_to(&mut self, at: usize, extend: bool) {
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
    }

    fn line_start(&self) -> usize {
        let before = &self.text[..self.caret];
        before.iter().rposition(|c| c == "\n").map_or(0, |i| i + 1)
    }

    fn line_end(&self) -> usize {
        let after = &self.text[self.caret..];
        let next = after.iter().position(|c| c == "\n");
        next.map_or(self.text.len(), |i| self.caret + i)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Line,
    Lines,
    Password,
}

fn run(field: Field, seed: u64) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let value = signal(String::new());
    let max = 12;
    let mut ui = match field {
        Field::Line => TestHarness::new(vstack((text_box(value).max_length(max),))),
        Field::Lines => TestHarness::new(vstack((multi_line_text_box(value).max_length(max),))),
        Field::Password => TestHarness::new(vstack((password_box(value).max_length(max),))),
    }
    .with_size(800.0, 600.0);
    ui.press_key(Key::Tab, NONE);
    let mut model = Model {
        text: Vec::new(),
        caret: 0,
        anchor: 0,
        max,
    };
    let mut clipboard = String::from("b");
    ui.set_clipboard_text(&clipboard);
    let mut log = Vec::new();
    for _ in 0..40 {
        let op = rng.below(12);
        let atom = ATOMS[rng.below(ATOMS.len())];
        let extend = rng.below(3) == 0;
        let shift = if extend { SHIFT } else { NONE };
        log.push((op, atom, extend));
        match op {
            0..=2 => {
                ui.type_text(atom);
                model.insert(atom);
            }
            3 => {
                ui.press_key(Key::Left, shift);
                let (from, to) = model.selection();
                let at = if from != to && !extend {
                    from
                } else {
                    model.caret.saturating_sub(1)
                };
                model.move_to(at, extend);
            }
            4 => {
                ui.press_key(Key::Right, shift);
                let (from, to) = model.selection();
                let at = if from != to && !extend {
                    to
                } else {
                    (model.caret + 1).min(model.text.len())
                };
                model.move_to(at, extend);
            }
            5 => {
                ui.press_key(Key::Home, shift);
                model.move_to(model.line_start(), extend);
            }
            6 => {
                ui.press_key(Key::End, shift);
                model.move_to(model.line_end(), extend);
            }
            7 => {
                ui.press_key(Key::Backspace, NONE);
                model.backspace();
            }
            8 => {
                ui.press_key(Key::Delete, NONE);
                let (from, to) = model.selection();
                if from != to {
                    model.delete(from, to);
                } else if from < model.text.len() {
                    model.delete(from, from + 1);
                }
            }
            9 => {
                let cut = rng.below(2) == 0;
                ui.press_key(Key::Char(if cut { 'x' } else { 'c' }), CTRL);
                // A password never reaches the clipboard.
                if field != Field::Password && !model.selected().is_empty() {
                    clipboard = model.selected();
                    if cut {
                        let (from, to) = model.selection();
                        model.delete(from, to);
                    }
                }
            }
            10 => {
                ui.press_key(Key::Char('v'), CTRL);
                model.insert(&clipboard);
            }
            _ if field == Field::Lines && rng.below(2) == 0 => {
                ui.press_key(Key::Enter, NONE);
                model.insert("\n");
            }
            _ => {
                ui.press_key(Key::Char('a'), CTRL);
                (model.anchor, model.caret) = (0, model.text.len());
            }
        }
        assert_eq!(value.get(), model.value(), "{field:?} seed {seed}: {log:?}");
    }
    let end = value.get();
    for _ in 0..50 {
        ui.press_key(Key::Char('z'), CTRL);
    }
    assert_eq!(value.get(), "", "{field:?} seed {seed}: undo of {log:?}");
    for _ in 0..50 {
        ui.press_key(Key::Char('y'), CTRL);
    }
    assert_eq!(value.get(), end, "{field:?} seed {seed}: redo of {log:?}");
}

#[test]
fn text_fields_hold_what_the_model_holds() {
    for field in [Field::Line, Field::Lines, Field::Password] {
        for seed in 1..=60 {
            run(field, seed);
        }
    }
}
