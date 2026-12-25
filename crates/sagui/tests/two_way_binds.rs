//! Widgets that write what they show take anything that binds it, not only a
//! signal, and behave as with a signal.
#![cfg(feature = "headless")]

use sagui::core::accesskit::Action;
use sagui::core::event::{Key, Modifiers};
use sagui::core::reactive::Binding;
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use sagui::widgets::dynamic::switch;
use std::cell::RefCell;
use std::rc::Rc;

/// A binding that is not a signal, and the values written through it.
fn recorded<T: Clone + PartialEq + 'static>(start: T) -> (Binding<T>, Rc<RefCell<Vec<T>>>) {
    let value = signal(start);
    let written = Rc::new(RefCell::new(Vec::new()));
    let log = written.clone();
    let binding = Binding::new(
        move || value.get(),
        move |next: T| {
            log.borrow_mut().push(next.clone());
            value.set(next);
        },
    );
    (binding, written)
}

#[test]
fn an_expander_reports_the_users_changes_only() {
    let (open, written) = recorded(false);
    let outside = open.clone();
    let told = Rc::new(RefCell::new(Vec::new()));
    let log = told.clone();
    let mut ui = TestApp::builder().mount(move || {
        expander("Details", open, label("inside"))
            .on_change(move |open| log.borrow_mut().push(open))
    });
    // The header, at the top: the middle of an open expander is its content.
    let header = ui.button("Details").bounds();
    ui.click_at((header.x0 + 20.0, header.y0 + 10.0).into());
    ui.press_key(Key::Enter, Modifiers::default());
    assert_eq!(*written.borrow(), [true, false]);
    assert_eq!(*told.borrow(), [true, false]);
    outside.set(true);
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.expect_text("inside");
    assert_eq!(*told.borrow(), [true, false], "the application's own write");
}

#[test]
fn a_popup_closes_through_its_binding() {
    let (open, written) = recorded(true);
    let mut ui = TestApp::builder().mount(move || popup(open, button("anchor"), || label("body")));
    ui.expect_text("body");
    ui.press_key(Key::Escape, Modifiers::default());
    assert_eq!(*written.borrow(), [false]);
    ui.by_text("body").expect_count(0);
}

#[test]
fn a_popup_that_goes_away_closes_its_signal() {
    let shown = signal(true);
    let open = signal(true);
    let mut ui = TestApp::builder().mount(move || {
        switch(shown, move |shown| {
            if *shown {
                popup(open, button("anchor"), || label("body")).boxed()
            } else {
                label("gone").boxed()
            }
        })
    });
    ui.expect_text("body");
    shown.set(false);
    ui.expect_text("gone");
    assert!(!open.get_untracked());
}

#[test]
fn tabs_navigation_and_splitters_write_through_their_bindings() {
    let (tab, tabs_written) = recorded(0usize);
    let (page, pages_written) = recorded(0usize);
    let (ratio, ratios_written) = recorded(0.5f64);
    let mut ui = TestApp::builder().mount(move || {
        col![
            tab_control(
                tab,
                vec![
                    tab_item("First", label("1")),
                    tab_item("Second", label("2")),
                ],
            ),
            navigation_view(
                page,
                vec![
                    nav_item("Home", label("home")),
                    nav_item("Settings", label("settings")),
                ],
            )
            .frame_height(200.0),
            hsplitter(ratio, label("left"), label("right")).frame_height(60.0),
        ]
    });
    ui.tab("Second").click();
    assert_eq!(*tabs_written.borrow(), [1]);
    ui.by_role(Role::Link).name("Settings").click();
    assert_eq!(*pages_written.borrow(), [1]);
    ui.by_role(Role::Splitter).perform(Action::Increment);
    assert!(ratios_written.borrow().last().is_some_and(|r| *r > 0.5));
}

#[test]
fn check_marks_write_through_their_bindings() {
    let (mixed, mixed_written) = recorded(true);
    let checked = signal(false);
    let mut ui = TestApp::builder().mount(move || checkbox("All", checked).indeterminate(mixed));
    ui.checkbox("All").click();
    assert_eq!(*mixed_written.borrow(), [false]);

    let (on, on_written) = recorded(false);
    let mut ui = TestApp::builder().mount(move || {
        menu_bar(vec![(
            "View",
            vec![MenuItem::checkable("Grid", on.clone())],
        )])
    });
    ui.by_text("View").click();
    ui.by_role(Role::MenuItemCheckBox).name("Grid").click();
    assert_eq!(*on_written.borrow(), [true]);
}

struct Node(u32, Vec<Node>);

#[test]
fn a_tree_reads_and_writes_bindings() {
    let (selected, selected_written) = recorded(None::<u32>);
    let (expanded, expanded_written) = recorded(std::collections::HashSet::new());
    let outside = expanded.clone();
    let mut ui = TestApp::builder().mount(move || {
        tree(signal(vec![Node(1, vec![Node(10, vec![])])]), |n: &Node| {
            n.0
        })
        .label(|n| if n.0 == 1 { "Node 1" } else { "Node 10" })
        .children(|n| &n.1)
        .selected(selected)
        .expanded(expanded)
        .frame_height(200.0)
    });
    ui.tree_item("Node 1").click();
    assert_eq!(*selected_written.borrow(), [Some(1)]);
    ui.tree_item("Node 1").expand();
    assert!(
        expanded_written
            .borrow()
            .last()
            .is_some_and(|s| s.contains(&1))
    );
    ui.tree_item("Node 10").expect_visible();
    outside.set(std::collections::HashSet::new());
    ui.by_text("Node 10").expect_count(0);
}
