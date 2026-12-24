//! An application's own picker, built with nothing but the prelude.
//!
//! A button opens a grid of emoji. Focus moves into the grid, the arrow keys walk
//! it, Enter or a click picks, Escape or a press outside leaves it unchanged.

use sagui::prelude::*;
use std::{cell::Cell, rc::Rc};

const COLUMNS: usize = 4;
const EMOJI: [(&str, &str); 8] = [
    ("🍎", "Apple"),
    ("🍌", "Banana"),
    ("🍒", "Cherry"),
    ("🍇", "Grapes"),
    ("🍋", "Lemon"),
    ("🥭", "Mango"),
    ("🍑", "Peach"),
    ("🍍", "Pineapple"),
];

fn open_grid(cx: &mut Cx<'_>, chosen: RwSignal<usize>) {
    let cells: Vec<NodeRef> = EMOJI.iter().map(|_| NodeRef::new()).collect();
    let rows: Vec<_> = (0..EMOJI.len())
        .step_by(COLUMNS)
        .map(|start| {
            let row: Vec<_> = (start..(start + COLUMNS).min(EMOJI.len()))
                .map(|i| {
                    button(EMOJI[i].0)
                        .accessible_label(EMOJI[i].1)
                        .bind_ref(cells[i].clone())
                        .on_click_with(move |cx| {
                            chosen.set(i);
                            cx.choose_popup();
                        })
                })
                .collect();
            hstack(row).spacing(4.0)
        })
        .collect();
    // MoveInside focuses the first cell.
    let current = Rc::new(Cell::new(0usize));
    cx.popup(card(vstack(rows).spacing(4.0)).padding(Insets::uniform(6.0)))
        .focus(PopupFocus::MoveInside)
        .on_key(move |cx, key, mods| {
            let at = current.get();
            let next = match key {
                Key::Left => at.saturating_sub(1),
                Key::Right => (at + 1).min(EMOJI.len() - 1),
                Key::Up if at >= COLUMNS => at - COLUMNS,
                Key::Down if at + COLUMNS < EMOJI.len() => at + COLUMNS,
                Key::Home => 0,
                Key::End => EMOJI.len() - 1,
                Key::Up | Key::Down => at,
                // Tab still moves focus itself; only keep track of the cell.
                Key::Tab => {
                    current.set(if mods.contains(Modifiers::SHIFT) {
                        at.saturating_sub(1)
                    } else {
                        (at + 1).min(EMOJI.len() - 1)
                    });
                    return false;
                }
                // Enter, Space and Escape keep their usual meaning.
                _ => return false,
            };
            current.set(next);
            if let Some(cell) = cells[next].id() {
                cx.focus(cell);
            }
            true
        })
        .open();
}

fn emoji_picker(chosen: RwSignal<usize>) -> impl View {
    button(move || format!("Fruit: {}", EMOJI[chosen.get()].1))
        .on_click_with(move |cx| open_grid(cx, chosen))
}

fn main() {
    App::new().title("Custom picker").run(|| {
        let chosen = signal(0);
        col![emoji_picker(chosen)].padding(Insets::uniform(16.0))
    });
}

#[cfg(all(test, feature = "headless"))]
mod tests {
    use super::*;
    use sagui::headless::TestHarness;

    fn key(ui: &mut TestHarness, key: Key) {
        ui.press_key(key, Modifiers::empty());
    }

    #[test]
    fn the_grid_is_picked_by_keyboard_or_pointer() {
        let chosen = signal(0);
        let mut ui = TestHarness::new(col![emoji_picker(chosen)]).with_size(320.0, 200.0);
        key(&mut ui, Key::Tab);
        key(&mut ui, Key::Enter);
        ui.button("Apple").expect_focused();
        key(&mut ui, Key::Right);
        key(&mut ui, Key::Down);
        ui.button("Mango").expect_focused();
        key(&mut ui, Key::Enter);
        assert_eq!(chosen.get(), 5);
        assert!(!ui.has_open_popups());
        ui.button("Fruit: Mango").expect_focused();

        // Arrows carry on from where Tab went.
        key(&mut ui, Key::Enter);
        key(&mut ui, Key::Tab);
        key(&mut ui, Key::Right);
        ui.button("Cherry").expect_focused();
        key(&mut ui, Key::Escape);

        ui.button("Fruit: Mango").click();
        ui.button("Peach").click();
        assert_eq!(chosen.get(), 6);

        ui.button("Fruit: Peach").click();
        key(&mut ui, Key::Escape);
        assert!(!ui.has_open_popups());
        assert_eq!(chosen.get(), 6);
    }
}
