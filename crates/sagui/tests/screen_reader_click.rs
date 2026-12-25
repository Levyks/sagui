//! A screen reader has no Ctrl: its click ticks a multiple selection one by one,
//! in a list, a table and a tree alike.
#![cfg(all(feature = "headless", feature = "a11y"))]
use sagui::core::accesskit::{Action, Role};
use sagui::{headless::TestApp, prelude::*};
use std::collections::HashSet;

type Picked = RwSignal<HashSet<usize>>;

const NAMES: [&str; 3] = ["R0", "R1", "R2"];

fn items() -> RwSignal<Vec<usize>> {
    signal(vec![0, 1, 2])
}

#[test]
fn list() {
    let picked: Picked = signal(HashSet::from([0]));
    let mut ui = TestApp::builder().mount(move || {
        sagui::widgets::list(items(), |i| *i)
            .label(|i| NAMES[*i])
            .selected_many(picked)
    });
    ui.by_role(Role::ListBoxOption)
        .name("R2")
        .perform(Action::Click);
    assert_eq!(picked.get(), HashSet::from([0, 2]));
}

#[test]
fn table() {
    let picked: Picked = signal(HashSet::from([0]));
    let mut ui = TestApp::builder().mount(move || {
        sagui::widgets::table(items(), |i| *i)
            .columns([Column::computed("Name", |i: &usize| NAMES[*i].into())])
            .selected_many(picked)
    });
    ui.row("R2").perform(Action::Click);
    assert_eq!(picked.get(), HashSet::from([0, 2]));
}

#[test]
fn tree() {
    let picked: Picked = signal(HashSet::from([0]));
    let mut ui = TestApp::builder().mount(move || {
        sagui::widgets::tree(items(), |i| *i)
            .label(|i| NAMES[*i])
            .selected_many(picked)
    });
    ui.tree_item("R2").perform(Action::Click);
    assert_eq!(picked.get(), HashSet::from([0, 2]));
}
