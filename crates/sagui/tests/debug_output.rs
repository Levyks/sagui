//! The public handles print something short, and nothing that was typed.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn handles_print_short_and_keep_secrets() {
    let secret = signal("hunter2".to_owned());
    let state = FormState::new();
    let shown = state.clone();
    let _ui = TestApp::builder()
        .mount(move || form((field("Password", password_box(secret)),)).state(shown));
    assert_eq!(format!("{state:?}"), "FormState { fields: 1 }");
    let item = MenuItem::submenu(
        "File",
        vec![MenuItem::action("Save", |_| {}), MenuItem::separator()],
    );
    assert_eq!(
        format!("{item:?}"),
        "Submenu { label: Static(\"File\"), items: [Action { label: Static(\"Save\"), .. }, Separator], .. }"
    );
    assert_eq!(format!("{:?}", toasts()), "Toasts { .. }");
    assert_eq!(format!("{:?}", action("Save")), "UiAction { .. }");
    let column: Column<&str> = Column::text("Name", |n: &&str| n).id("name");
    assert_eq!(
        format!("{column:?}"),
        "Column { id: Some(\"name\"), title: Static(\"Name\"), .. }"
    );
    let app = format!("{:?}", App::new().title("Ledger"));
    assert!(app.starts_with("App { title: \"Ledger\""), "{app}");
}
