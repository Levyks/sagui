//! Putting files on the clipboard.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use std::path::PathBuf;

#[test]
fn files_replace_what_was_on_the_clipboard() {
    let copied = signal(false);
    let files = vec![PathBuf::from("a.csv"), PathBuf::from("reports/b c.pdf")];
    let wanted = files.clone();
    let mut ui = TestApp::builder().clipboard("before").mount(move || {
        button("Copy").on_click_with(move |cx| {
            copied.set(cx.clipboard_set_files(&files));
        })
    });
    assert!(ui.clipboard_files().is_empty());
    ui.button("Copy").click();
    assert!(copied.get());
    assert_eq!(ui.clipboard_files(), wanted);
    assert_eq!(ui.clipboard_text(), None);
}
