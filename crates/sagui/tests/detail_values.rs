//! Values of `details` cut to one line, and copying a view value.
use sagui::{headless::TestApp, prelude::*};

const KEY: &str = "9f2c41d7a0b35e6812c4f7d9a1b0e3c5d8f60214b7a9c3e1f5d2087a6b4c9e10";

fn long_key() -> impl View {
    col![
        details().item(
            detail("Key", KEY)
                .monospace()
                .trimming(TextTrimming::MiddleEllipsis)
        )
    ]
}

#[test]
fn a_cut_value_stays_on_one_line_and_copies_the_whole_text() {
    let mut ui = TestApp::builder().size(360, 200).mount(long_key);
    ui.expect_no_overflow();
    ui.assert_accessible();
    let drawn = ui.drawn_texts().join("\n");
    assert!(drawn.contains("...") && !drawn.contains(KEY), "{drawn}");
    ui.by_text(KEY).click();
    assert_eq!(ui.clipboard_text().as_deref(), Some(KEY));
    ui.set_clipboard_text("");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    assert_eq!(ui.clipboard_text().as_deref(), Some(KEY));
}

#[test]
fn a_cut_value_that_fits_is_shown_whole() {
    let ui = TestApp::builder().size(1200, 200).mount(long_key);
    assert!(ui.drawn_texts().contains(&KEY));
}

#[test]
fn a_view_value_copies_the_text_it_was_given() {
    let mut ui = TestApp::builder().size(500, 200).mount(|| {
        col![details().item(detail_view("State", badge("Online")).copy_text("online since May"))]
    });
    ui.assert_accessible();
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(ui.clipboard_text().as_deref(), Some("online since May"));
}
