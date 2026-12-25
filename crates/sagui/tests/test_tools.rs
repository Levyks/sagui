//! What the headless queries do for the tests of an application.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn table_of(rows: u32) -> impl View {
    table(signal((0..rows).collect::<Vec<u32>>()), |n| *n)
        .columns([Column::computed("Name", |n: &u32| format!("Customer {n}"))])
        .frame_height(200.0)
}

#[test]
fn a_cell_of_a_row_that_is_not_shown_scrolls_into_view() {
    let mut ui = TestApp::builder().mount(|| table_of(500));
    ui.cell("Customer 400").scroll_into_view();
    ui.cell("Customer 400").expect_visible();
    ui.row("Customer 5").cell("Customer 5").scroll_into_view();
    ui.row("Customer 5").cell("Customer 5").expect_visible();
}

#[test]
fn right_click_opens_a_context_menu_and_shortcuts_are_scoped() {
    let ran = Rc::new(Cell::new(false));
    let run = ran.clone();
    let on = signal(false);
    let mut ui = TestApp::builder().mount(move || {
        let run = run.clone();
        col![
            context_menu(
                label("Target"),
                vec![MenuItem::action("Delete", move |_| run.set(true))],
            ),
            group_box("Options", col![checkbox("Grid", on)]).test_id("options"),
        ]
    });
    ui.by_test_id("options").checkbox("Grid").click();
    assert!(on.get_untracked());
    ui.by_text("Target").right_click();
    ui.menu_item("Delete").click();
    assert!(ran.get());
}

#[test]
fn a_fields_error_is_expected_on_the_field() {
    let name = signal(String::new());
    let form_state = FormState::new();
    let shown = form_state.clone();
    let mut ui = TestApp::builder().mount(move || {
        form((
            field("City", text_box(name).required()),
            submit_button("Save"),
        ))
        .state(shown)
    });
    ui.button("Save").click();
    ui.input("City").expect_error("required");
}

#[test]
#[should_panic(expected = "expected one Button \"Save\", found 2")]
fn two_matches_are_named_in_words() {
    let mut ui = TestApp::builder().mount(|| col![button("Save"), button("Save")]);
    ui.button("Save").click();
}
