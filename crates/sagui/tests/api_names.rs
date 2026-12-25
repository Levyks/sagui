//! Names that follow the application: a field's title and `accessible_label`.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn a_field_and_an_accessible_label_follow_the_language() {
    let german = signal(false);
    let name = signal(String::new());
    let mut ui = TestApp::builder().mount(move || {
        col![
            field(
                move || if german.get() { "Stadt" } else { "City" }.to_owned(),
                text_box(name),
            ),
            button("x")
                .accessible_label(move || if german.get() { "Zu" } else { "Close" }.to_owned()),
            text("!").accessible_label(String::from("Warning")),
        ]
    });
    ui.input("City").expect_visible();
    ui.button("Close").expect_visible();
    german.set(true);
    ui.input("Stadt").expect_visible();
    ui.button("Zu").expect_visible();
    ui.by_text("City").expect_count(0);
}
