//! Failing tests for what writing the `orders` example ran into. Each is ignored
//! until it is decided and fixed: `cargo test -p sagui --features headless
//! --test m09_findings -- --ignored`.
//!
//! One more has no test because it does not compile:
//! `number_input(signal(1u32)).range(1, 999)` fails with "the trait
//! `IntoReactive<u32>` is not implemented", and the same for u8, u16 and u64,
//! which `number_input` edits.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui::widgets::{nav_item, navigation_view, toast_host};

#[test]
#[ignore = "M09: the first click after typing a suggestion only closes the list"]
fn one_click_saves_while_suggestions_are_open() {
    let name = signal(String::new());
    let saved = signal(0);
    let mut ui = TestApp::builder().size(600, 500).mount(|| {
        col![
            text_input(name)
                .label("City")
                .suggestions(signal(vec!["Porto", "Recife"])),
            button("Save").on_click(move || saved.update(|n| *n += 1)),
        ]
        .gap(120)
    });
    ui.input("City").fill("Porto");
    ui.button("Save").click();
    assert_eq!(saved.get(), 1);
}

#[test]
#[ignore = "M09: a toast is painted over an open dialog but screen readers do not get it"]
fn a_toast_shown_while_a_dialog_is_open_is_accessible() {
    let open = signal(true);
    let mut notes = None;
    let mut ui = TestApp::builder().size(600, 500).mount(|| {
        let toasts = toasts();
        notes = Some(toasts);
        toast_host(toasts, dialog(open, || button("Inside")))
    });
    ui.pump_frame();
    notes.expect("mounted").danger("Not saved").persistent();
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"Not saved"), "it is painted");
    assert!(ui.dump().contains("Not saved"), "{}", ui.dump());
}

#[test]
#[ignore = "M09: PaneDisplayMode::Auto behaves like Left"]
fn an_automatic_navigation_pane_collapses_in_a_narrow_window() {
    let mut ui = TestApp::builder().size(420, 500).mount(|| {
        navigation_view(
            signal(0),
            vec![nav_item("Home", button("Content").fill_width())],
        )
        .display_mode(PaneDisplayMode::Auto)
    });
    let content = ui.button("Content").bounds();
    assert!(content.x0 < 100.0, "the pane takes {} DIP", content.x0);
}
