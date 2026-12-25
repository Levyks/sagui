//! Suggestions that have nothing left to offer.
#![cfg(feature = "headless")]

use sagui::core::event::{Key, Modifiers};
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::time::Duration;

fn app() -> TestApp {
    TestApp::builder().size(400, 400).mount(|| {
        col![
            text_input(signal(String::new()))
                .suggestions(signal(vec!["Porto", "Porto Alegre", "Recife"]))
                .test_id("city"),
        ]
    })
}

fn offered(ui: &TestApp) -> usize {
    ui.semantics()
        .iter()
        .filter(|n| n.node.role() == Role::ListBoxOption)
        .count()
}

fn type_in(ui: &mut TestApp, text: &str) {
    ui.by_test_id("city").type_text(text);
    ui.pump_frame();
}

#[test]
fn it_stays_closed_for_the_only_suggestion_itself() {
    let mut ui = app();
    type_in(&mut ui, "Recif");
    assert_eq!(offered(&ui), 1);
    type_in(&mut ui, "e");
    assert_eq!(offered(&ui), 0);
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(offered(&ui), 1, "Down still opens it");
}

#[test]
fn it_opens_where_choosing_would_change_the_text_or_there_is_a_choice() {
    let mut ui = app();
    type_in(&mut ui, "recife");
    assert_eq!(offered(&ui), 1, "choosing would capitalise it");
    let mut ui = app();
    type_in(&mut ui, "Porto");
    assert_eq!(offered(&ui), 2);
}

#[test]
fn a_late_answer_that_is_the_text_itself_closes_the_list() {
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        col![
            text_input(signal(String::new()))
                .suggestions(remote(|query: Query, reply: Reply<&'static str>| {
                    let found = ["Recife"]
                        .into_iter()
                        .filter(|city| city.starts_with(&query.text))
                        .collect::<Vec<_>>();
                    reply.page(found, false);
                }))
                .test_id("city"),
        ]
    });
    type_in(&mut ui, "Recife");
    ui.advance_time(Duration::from_secs(1));
    ui.pump_frame();
    assert_eq!(offered(&ui), 0);
}
