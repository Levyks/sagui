//! A tree over several rows has a list's Space, Enter and Ctrl+A.
#![cfg(feature = "headless")]
use sagui::{core::event::Key, core::event::Modifiers, headless::TestApp, prelude::*};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

const NAMES: [&str; 4] = ["Alpha", "Bravo", "Charlie", "Delta"];

struct App {
    ui: TestApp,
    picked: RwSignal<HashSet<usize>>,
    activated: Rc<RefCell<Vec<usize>>>,
}

fn app() -> App {
    let picked = signal(HashSet::new());
    let activated: Rc<RefCell<Vec<usize>>> = Rc::default();
    let seen = activated.clone();
    let mut ui = TestApp::builder().mount(move || {
        tree(signal(vec![0usize, 1, 2, 3]), |i| *i)
            .label(|i| NAMES[*i])
            .selected_many(picked)
            .on_activate(move |k| seen.borrow_mut().push(*k))
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    App {
        ui,
        picked,
        activated,
    }
}

impl App {
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.ui.press_key(key, modifiers);
    }

    fn picked(&self) -> Vec<usize> {
        let mut keys: Vec<usize> = self.picked.get().into_iter().collect();
        keys.sort_unstable();
        keys
    }
}

#[test]
fn space_adds_and_removes_the_row() {
    let mut app = app();
    app.key(Key::Space, Modifiers::empty());
    app.key(Key::Down, Modifiers::empty());
    app.key(Key::Space, Modifiers::empty());
    assert_eq!(app.picked(), [0, 1]);
    app.key(Key::Space, Modifiers::empty());
    assert_eq!(app.picked(), [0]);
}

#[test]
fn enter_keeps_a_selection_that_holds_the_row() {
    let mut app = app();
    app.key(Key::Space, Modifiers::empty());
    app.key(Key::Down, Modifiers::empty());
    app.key(Key::Space, Modifiers::empty());
    app.key(Key::Enter, Modifiers::empty());
    assert_eq!(app.picked(), [0, 1]);
    assert_eq!(*app.activated.borrow(), [1]);
    app.key(Key::Down, Modifiers::empty());
    app.key(Key::Enter, Modifiers::empty());
    assert_eq!(app.picked(), [2]);
}

#[test]
fn ctrl_a_selects_every_row_on_screen() {
    for modifiers in [Modifiers::CTRL, Modifiers::META] {
        let mut app = app();
        app.key(Key::Char('a'), modifiers);
        assert_eq!(app.picked(), [0, 1, 2, 3]);
    }
}
