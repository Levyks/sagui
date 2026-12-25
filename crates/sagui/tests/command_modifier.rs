//! Cmd does what Ctrl does where a key or click is a command.
#![cfg(feature = "headless")]
use sagui::widgets::{nav_item, navigation_view};
use sagui::{
    core::accesskit::Role, core::event::Key, core::event::Modifiers, headless::TestApp, prelude::*,
};
use std::collections::HashSet;

#[test]
fn cmd_click_adds_a_tree_node_to_the_selection() {
    let picked: RwSignal<HashSet<u32>> = signal(HashSet::from([0]));
    let mut ui = TestApp::builder().mount(move || {
        tree(signal(vec![0u32, 1, 2]), |i: &u32| *i)
            .label(|i| ["T0", "T1", "T2"][*i as usize])
            .selected_many(picked)
    });
    let at = ui.tree_item("T2").center();
    ui.click_at_with_modifiers(at, Modifiers::META);
    assert_eq!(picked.get(), HashSet::from([0, 2]));
}

#[test]
fn cmd_and_an_arrow_move_the_column_at_the_header_cursor() {
    let state = table_state();
    let mut ui = TestApp::builder().mount(|| {
        table(signal(vec![0u32]), |i: &u32| *i)
            .columns([
                Column::computed("One", |i: &u32| format!("a{i}")),
                Column::computed("Two", |i: &u32| format!("b{i}")),
            ])
            .state(state)
            .configurable_columns()
    });
    let at = ui.row("a0").cell("a0").center();
    ui.click_at(at);
    ui.press_key(Key::Up, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::META);
    ui.pump_frame();
    assert_eq!(state.order(), ["Two", "One"]);
}

#[test]
fn cmd_and_a_letter_is_no_type_ahead_in_the_navigation_pane() {
    let page = signal(0);
    let mut ui = TestApp::builder().size(900, 500).mount(move || {
        navigation_view(
            page,
            vec![
                nav_item("Home", text("One")),
                nav_item("Settings", text("Two")),
            ],
        )
    });
    ui.by_role(Role::Link).name("Home").click();
    ui.press_key(Key::Char('s'), Modifiers::META);
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(page.get(), 0);
}
