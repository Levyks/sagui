#![cfg(feature = "headless")]
use sagui::prelude::*;

fn editor(dirty: Signal<bool>) -> impl View {
    let save = action("Save")
        .shortcut(KeyChord::ctrl(Key::Char('s')))
        .enabled(dirty)
        .run(move || dirty.set(false));

    col![
        menu_bar(vec![("File", vec![menu_item(save)])]),
        row![spacer(), button(save).primary()].fill_width(),
    ]
}

#[test]
fn migrated_action_and_menu() {
    let dirty = signal(true);
    let mut ui = sagui::headless::TestApp::builder().mount(|| editor(dirty));
    ui.button("Save").click();
    ui.button("Save").expect_disabled();
    assert!(!dirty.get());
}
