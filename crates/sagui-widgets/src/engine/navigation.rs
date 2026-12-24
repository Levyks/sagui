//! Moving the highlight over rows on screen, skipping the ones that cannot be
//! chosen.
use sagui_core::timer::{Debounced, debounce};
use std::{cell::RefCell, rc::Rc, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// The row a key press moves to. `None` when no row is enabled. With nothing
/// highlighted yet, moving down starts at the top.
pub(crate) fn step(
    current: Option<usize>,
    by: Move,
    page: usize,
    len: usize,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let at = current.map(|row| row.min(last));
    let (target, forward) = match by {
        Move::Home => (0, true),
        Move::End => (last, false),
        Move::Up => (at.unwrap_or(0).saturating_sub(1), false),
        Move::Down => (at.map_or(0, |row| (row + 1).min(last)), true),
        Move::PageUp => (at.unwrap_or(0).saturating_sub(page.max(1)), false),
        Move::PageDown => (at.map_or(0, |row| (row + page.max(1)).min(last)), true),
    };
    let after = || (target..len).find(|&row| enabled(row));
    let before = || (0..=target).rev().find(|&row| enabled(row));
    if forward {
        // Nothing further on: fall back, but never past where we were.
        after().or_else(before)
    } else {
        before().or_else(after)
    }
}

/// Jumps to a row by typing the start of its label.
pub(crate) struct TypeAhead {
    typed: Rc<RefCell<String>>,
    forget: Debounced,
}

impl TypeAhead {
    /// Create inside a mounted view. A pause of one second starts a new word.
    pub fn new() -> Self {
        let typed = Rc::new(RefCell::new(String::new()));
        let old = typed.clone();
        Self {
            typed,
            forget: debounce(Duration::from_secs(1), move || old.borrow_mut().clear()),
        }
    }

    /// Adds a character and finds the match. Repeating one letter cycles through
    /// the rows that start with it.
    pub fn push(
        &self,
        typed: char,
        current: Option<usize>,
        len: usize,
        label: impl Fn(usize) -> Option<String>,
    ) -> Option<usize> {
        self.forget.call();
        let mut word = self.typed.borrow_mut();
        word.extend(typed.to_lowercase());
        let first = word.chars().next()?;
        let repeated = word.chars().all(|c| c == first);
        let prefix = if repeated {
            first.to_string()
        } else {
            word.clone()
        };
        // A longer word may still match the current row; a letter moves on.
        let start = current.map_or(0, |row| row + usize::from(repeated));
        (0..len)
            .map(|offset| (start + offset) % len)
            .find(|&row| label(row).is_some_and(|text| text.to_lowercase().starts_with(&prefix)))
    }
}
