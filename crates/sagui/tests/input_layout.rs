#![cfg(feature = "headless")]
//! Built-in input messages.
use sagui::{headless::TestApp, prelude::*};

#[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
#[test]
fn required_message_follows_the_active_locale() {
    use sagui::localization::packs;
    let locale = signal(packs::brazilian_portuguese());
    let mut ui = TestApp::with_localization_signal(
        form![
            text_input(signal(String::new())).label("Nome").required(),
            password_input(signal(String::new()))
                .label("Senha")
                .required(),
            text_input(signal(String::new()))
                .label("Outro")
                .validate(|_| Err("This field is required".into())),
            submit_button("Ok"),
        ],
        locale,
    );
    ui.button("Ok").click();
    let count = |ui: &TestApp, text: &str| ui.drawn_texts().iter().filter(|t| **t == text).count();
    assert_eq!(count(&ui, "Este campo é obrigatório"), 2);
    assert_eq!(count(&ui, "This field is required"), 1);
    assert_eq!(
        ui.input("Nome").resolve().node.description(),
        Some("Este campo é obrigatório")
    );
    locale.set(packs::english());
    ui.pump_frame();
    assert_eq!(count(&ui, "Este campo é obrigatório"), 0);
    assert_eq!(count(&ui, "This field is required"), 3);
    assert_eq!(
        ui.input("Nome").resolve().node.description(),
        Some("This field is required")
    );
}
