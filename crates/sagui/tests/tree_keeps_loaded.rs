//! What is selected or checked among loaded children stays so while their rows
//! are not there, and goes when the source or a later load no longer has them.
#![cfg(feature = "headless")]
use sagui::{core::event::Modifiers, headless::TestApp, prelude::*, widgets::Reply};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

/// A branch 1 with children 10 and 11, loaded by hand, beside a leaf 2.
struct App {
    ui: TestApp,
    source: RwSignal<Vec<u32>>,
    loads: Rc<RefCell<Vec<Reply<u32>>>>,
    selected: RwSignal<HashSet<u32>>,
    checks: RwSignal<CheckSet<u32>>,
}

impl App {
    fn new() -> Self {
        let source = signal(vec![1u32, 2]);
        let loads: Rc<RefCell<Vec<Reply<u32>>>> = Rc::default();
        let selected = signal(HashSet::new());
        let checks = signal(CheckSet::default());
        let pending = loads.clone();
        let ui = TestApp::builder().mount(move || {
            tree(source, |i: &u32| *i)
                .label(|i| ["2", "B", "L", "", "", "", "", "", "", "", "X", "Y"][*i as usize])
                .load_children(
                    |i| *i == 1,
                    move |_, reply| pending.borrow_mut().push(reply),
                )
                .checkboxes()
                .checked(checks)
                .selected_many(selected)
        });
        let mut app = Self {
            ui,
            source,
            loads,
            selected,
            checks,
        };
        app.ui.tree_item("B").expand();
        app.answer(&[10, 11]);
        app
    }

    fn answer(&mut self, children: &[u32]) {
        let load = self.loads.borrow_mut().pop().expect("no load asked for");
        load.page(children.to_vec(), false);
        self.ui.run_tasks();
    }

    /// Selects and checks X, closes B and writes the source.
    fn tick_x_and_drop_the_rows(&mut self) {
        self.ui.tree_item("X").check();
        let at = self.ui.tree_item("X").center();
        self.ui.click_at_with_modifiers(at, Modifiers::CTRL);
        self.ui.tree_item("B").collapse();
        self.source.set(vec![1, 2]);
        self.ui.pump_frame();
    }

    fn checked(&self) -> Vec<u32> {
        let mut keys: Vec<u32> = self.checks.get().checked().copied().collect();
        keys.sort_unstable();
        keys
    }

    fn selected(&self, key: u32) -> bool {
        self.selected.get().contains(&key)
    }
}

#[test]
fn unloaded_rows_stay_selected_and_checked() {
    let mut app = App::new();
    app.tick_x_and_drop_the_rows();
    assert!(app.selected(10));
    assert_eq!(app.checked(), [10]);
    app.ui.tree_item("B").expand();
    app.answer(&[10, 11]);
    app.ui.tree_item("X").expect_checked();
    assert!(app.selected(10));
}

#[test]
fn a_load_that_answers_without_them_prunes_them() {
    let mut app = App::new();
    app.tick_x_and_drop_the_rows();
    app.ui.tree_item("B").expand();
    app.answer(&[11]);
    assert!(!app.selected(10));
    assert_eq!(app.checked(), [] as [u32; 0]);
}

#[test]
fn a_branch_that_leaves_the_source_takes_its_keys_along() {
    let mut app = App::new();
    app.tick_x_and_drop_the_rows();
    app.source.set(vec![2]);
    app.ui.pump_frame();
    assert!(!app.selected(10));
    assert_eq!(app.checked(), [] as [u32; 0]);
}

#[test]
fn unchecking_the_branch_unchecks_the_rows_not_loaded() {
    let mut app = App::new();
    app.tick_x_and_drop_the_rows();
    app.ui.tree_item("B").check();
    app.ui.tree_item("B").uncheck();
    assert_eq!(app.checked(), [] as [u32; 0]);
}
