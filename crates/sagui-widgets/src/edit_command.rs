//! Text editing commands and the platform key tables that trigger them.
//!
//! Every text widget runs the same [`EditCommand`]s, so a shortcut added here works in all
//! of them, and the compiler rejects a command that a widget does not handle. The tables
//! follow Chromium's `editing_behavior.cc` (what browser text fields do on each platform),
//! completed with the native Windows context-menu keys.

use sagui_core::event::{Key, Modifiers};

/// A caret movement. Also names what [`EditCommand::Delete`] removes: everything between
/// the caret and the place the motion leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    PageUp,
    PageDown,
    /// Start of the visual row.
    LineStart,
    /// End of the visual row.
    LineEnd,
    ParagraphBackward,
    ParagraphForward,
    DocStart,
    DocEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum EditCommand {
    Move(Motion),
    /// Moves the caret and keeps the selection anchor (Shift + motion).
    Select(Motion),
    /// Deletes the selection, or up to where the motion leads if nothing is selected.
    Delete(Motion),
    SelectAll,
    Cut,
    Copy,
    Paste,
    Undo,
    Redo,
    InsertNewline,
    ContextMenu,
}

const NONE: Modifiers = Modifiers::empty();
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::CTRL;
const ALT: Modifiers = Modifiers::ALT;
const META: Modifiers = Modifiers::META;
const CTRL_SHIFT: Modifiers = CTRL.union(SHIFT);
const ALT_SHIFT: Modifiers = ALT.union(SHIFT);
const META_SHIFT: Modifiers = META.union(SHIFT);

/// Shortcuts of one platform.
pub(crate) struct KeyTable {
    /// Without Shift these move the caret; with Shift they extend the selection.
    pub motions: &'static [(Key, Modifiers, Motion)],
    pub commands: &'static [(Key, Modifiers, EditCommand)],
}

/// Windows and Linux.
pub(crate) const PC: KeyTable = {
    use EditCommand::*;
    use Motion::*;
    KeyTable {
        motions: &[
            (Key::Left, NONE, Left),
            (Key::Right, NONE, Right),
            (Key::Left, CTRL, WordLeft),
            (Key::Right, CTRL, WordRight),
            (Key::Up, NONE, Up),
            (Key::Down, NONE, Down),
            (Key::Up, CTRL, ParagraphBackward),
            (Key::Down, CTRL, ParagraphForward),
            (Key::PageUp, NONE, PageUp),
            (Key::PageDown, NONE, PageDown),
            (Key::Home, NONE, LineStart),
            (Key::End, NONE, LineEnd),
            (Key::Home, CTRL, DocStart),
            (Key::End, CTRL, DocEnd),
        ],
        commands: &[
            (Key::Backspace, NONE, Delete(Left)),
            (Key::Backspace, SHIFT, Delete(Left)),
            (Key::Backspace, CTRL, Delete(WordLeft)),
            (Key::Backspace, CTRL_SHIFT, Delete(LineStart)),
            (Key::Delete, NONE, Delete(Right)),
            (Key::Delete, CTRL, Delete(WordRight)),
            (Key::Enter, NONE, InsertNewline),
            (Key::Enter, SHIFT, InsertNewline),
            (Key::Enter, CTRL, InsertNewline),
            (Key::Enter, ALT, InsertNewline),
            (Key::Char('a'), CTRL, SelectAll),
            (Key::Char('c'), CTRL, Copy),
            (Key::Char('x'), CTRL, Cut),
            (Key::Char('v'), CTRL, Paste),
            (Key::Char('v'), CTRL_SHIFT, Paste),
            (Key::Char('z'), CTRL, Undo),
            (Key::Char('z'), CTRL_SHIFT, Redo),
            (Key::Char('y'), CTRL, Redo),
            (Key::Insert, CTRL, Copy),
            (Key::Insert, SHIFT, Paste),
            (Key::Delete, SHIFT, Cut),
            (Key::Backspace, ALT, Undo),
            (Key::Backspace, ALT_SHIFT, Redo),
            (Key::ContextMenu, NONE, ContextMenu),
            (Key::F(10), SHIFT, ContextMenu),
        ],
    }
};

pub(crate) const MAC: KeyTable = {
    use EditCommand::*;
    use Motion::*;
    KeyTable {
        motions: &[
            (Key::Left, NONE, Left),
            (Key::Right, NONE, Right),
            (Key::Left, ALT, WordLeft),
            (Key::Right, ALT, WordRight),
            (Key::Left, META, LineStart),
            (Key::Right, META, LineEnd),
            (Key::Up, NONE, Up),
            (Key::Down, NONE, Down),
            (Key::Up, ALT, ParagraphBackward),
            (Key::Down, ALT, ParagraphForward),
            (Key::Up, META, DocStart),
            (Key::Down, META, DocEnd),
            (Key::PageUp, NONE, PageUp),
            (Key::PageDown, NONE, PageDown),
            (Key::PageUp, ALT, PageUp),
            (Key::PageDown, ALT, PageDown),
            (Key::Home, NONE, LineStart),
            (Key::End, NONE, LineEnd),
            // The Emacs bindings every Cocoa text field has.
            (Key::Char('b'), CTRL, Left),
            (Key::Char('f'), CTRL, Right),
            (Key::Char('p'), CTRL, Up),
            (Key::Char('n'), CTRL, Down),
            (Key::Char('a'), CTRL, LineStart),
            (Key::Char('e'), CTRL, LineEnd),
        ],
        commands: &[
            (Key::Backspace, NONE, Delete(Left)),
            (Key::Backspace, SHIFT, Delete(Left)),
            (Key::Backspace, ALT, Delete(WordLeft)),
            (Key::Backspace, META, Delete(LineStart)),
            (Key::Char('h'), CTRL, Delete(Left)),
            (Key::Delete, NONE, Delete(Right)),
            (Key::Delete, ALT, Delete(WordRight)),
            (Key::Char('d'), CTRL, Delete(Right)),
            (Key::Char('k'), CTRL, Delete(LineEnd)),
            (Key::Enter, NONE, InsertNewline),
            (Key::Enter, SHIFT, InsertNewline),
            (Key::Enter, CTRL, InsertNewline),
            (Key::Enter, ALT, InsertNewline),
            (Key::Char('a'), META, SelectAll),
            (Key::Char('c'), META, Copy),
            (Key::Char('x'), META, Cut),
            (Key::Char('v'), META, Paste),
            (Key::Char('v'), META_SHIFT, Paste),
            (Key::Char('z'), META, Undo),
            (Key::Char('z'), META_SHIFT, Redo),
        ],
    }
};

impl KeyTable {
    pub fn lookup(&self, key: Key, modifiers: Modifiers) -> Option<EditCommand> {
        // Caps Lock and Shift change the character, not the shortcut.
        let key = match key {
            Key::Char(c) => Key::Char(c.to_ascii_lowercase()),
            other => other,
        };
        if let Some(&(.., command)) = self
            .commands
            .iter()
            .find(|(k, m, _)| *k == key && *m == modifiers)
        {
            return Some(command);
        }
        let shift = modifiers.contains(SHIFT);
        let base = modifiers.difference(SHIFT);
        self.motions
            .iter()
            .find(|(k, m, _)| *k == key && *m == base)
            .map(|&(.., motion)| {
                if shift {
                    EditCommand::Select(motion)
                } else {
                    EditCommand::Move(motion)
                }
            })
    }
}

/// The command bound to a key press on the current platform.
pub(crate) fn command_for(key: Key, modifiers: Modifiers) -> Option<EditCommand> {
    let mac = cfg!(target_os = "macos");
    if mac && !sagui_core::host::pc_shortcuts() {
        return MAC.lookup(key, modifiers);
    }
    let command = PC.lookup(key, modifiers);
    if mac || cfg!(target_arch = "wasm32") {
        // A browser may run on a Mac, and a test may be written for either; the extra
        // shortcuts of the Mac do not clash with the PC ones.
        return command.or_else(|| MAC.lookup(key, modifiers));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_table_row_is_reachable_and_unambiguous() {
        for (name, table) in [("pc", &PC), ("mac", &MAC)] {
            let mut seen = HashSet::new();
            for &(key, mods, command) in table.commands {
                assert!(
                    seen.insert((key, mods)),
                    "{name}: duplicate {key:?} {mods:?}"
                );
                assert_eq!(table.lookup(key, mods), Some(command));
            }
            for &(key, mods, motion) in table.motions {
                assert!(!mods.contains(SHIFT), "{name}: Shift is implied");
                assert!(
                    seen.insert((key, mods)),
                    "{name}: duplicate {key:?} {mods:?}"
                );
                assert_eq!(table.lookup(key, mods), Some(EditCommand::Move(motion)));
                assert_eq!(
                    table.lookup(key, mods | SHIFT),
                    Some(EditCommand::Select(motion)),
                    "{name}: {key:?} {mods:?} must extend the selection with Shift",
                );
            }
        }
    }

    #[test]
    fn letters_match_regardless_of_caps_lock_and_extra_modifiers_do_not_match() {
        assert_eq!(PC.lookup(Key::Char('C'), CTRL), Some(EditCommand::Copy));
        assert_eq!(
            PC.lookup(Key::Char('Z'), CTRL_SHIFT),
            Some(EditCommand::Redo)
        );
        assert_eq!(PC.lookup(Key::Char('c'), CTRL | ALT), None);
        assert_eq!(PC.lookup(Key::Char('c'), NONE), None);
        assert_eq!(MAC.lookup(Key::Char('c'), CTRL), None);
    }
}
