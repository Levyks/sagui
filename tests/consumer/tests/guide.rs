#![cfg(feature = "headless")]
use sagui::{headless::TestApp, prelude::*};

#[test]
fn save_a_contact() {
    let mut ui = TestApp::builder()
        .size(400, 240)
        .scale(1.25)
        .theme(Theme::indigo().dark())
        .mount(|| {
            let name = signal(String::new());
            let saved = signal(false);
            col![
                text_input(name).label("Name"),
                button("Save")
                    .primary()
                    .enabled(move || !name.get().trim().is_empty())
                    .on_click(move || saved.set(true)),
                show(saved, text("Saved")),
            ]
            .gap(12)
            .padding(16)
        });

    ui.button("Save").expect_disabled();
    ui.input("Name").fill("Ada");
    ui.button("Save").click();
    ui.expect_text("Saved");
    ui.expect_no_overflow();
    ui.assert_accessible();
}
