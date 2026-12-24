//! A form field counts as left only when focus leaves it and all it owns.
#![cfg(feature = "headless")]

use sagui::core::accesskit::Role;
use sagui::headless::TestApp;
use sagui::prelude::*;

const REQUIRED: &str = "This field is required";

fn mount<V: View>(build: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(600, 700)
        .today(2026, 12, 24)
        .mount(build)
}

fn errors(ui: &TestApp) -> usize {
    ui.drawn_texts().iter().filter(|t| **t == REQUIRED).count()
}

fn tab(ui: &mut TestApp) {
    ui.press_key(Key::Tab, Modifiers::empty());
}

#[test]
fn a_field_is_not_left_while_focus_is_in_its_popup() {
    let date = signal(None::<SimpleDate>);
    let mut ui = mount(move || {
        form((
            date_picker(date).label("Start").required(),
            button("elsewhere"),
        ))
    });
    tab(&mut ui);
    ui.press_key(Key::Down, Modifiers::ALT);
    assert!(ui.has_open_popups());
    assert_eq!(errors(&ui), 0, "still in the field");
    // From control to control inside the popup.
    tab(&mut ui);
    assert_eq!(errors(&ui), 0);
    ui.press_key(Key::Escape, Modifiers::empty());
    assert_eq!(errors(&ui), 0, "back in the field");
    tab(&mut ui);
    assert_eq!(errors(&ui), 1, "now it was left");
}

#[test]
fn leaving_from_inside_a_popup_leaves_the_field() {
    let date = signal(None::<SimpleDate>);
    let mut ui = mount(move || {
        form((
            button("elsewhere"),
            date_picker(date).label("Start").required(),
        ))
    });
    // Above the field, where the popup does not cover it.
    tab(&mut ui);
    tab(&mut ui);
    ui.press_key(Key::Down, Modifiers::ALT);
    let other = ui.by_role(Role::Button).name("elsewhere").bounds();
    // The first press only closes the popup.
    ui.click_at(other.center());
    ui.click_at(other.center());
    assert!(!ui.has_open_popups());
    assert_eq!(errors(&ui), 1);
}

#[test]
fn a_field_is_not_left_while_focus_is_on_its_own_button() {
    let secret = signal(String::new());
    let mut ui = mount(move || {
        form((
            password_box(secret).label("Password").required(),
            button("elsewhere"),
        ))
    });
    tab(&mut ui);
    ui.by_role(Role::Button).name("Show").click();
    assert_eq!(errors(&ui), 0, "pressing Show keeps the field");
    tab(&mut ui);
    assert_eq!(errors(&ui), 0, "Tab to the button keeps it too");
    ui.by_role(Role::Button).name("elsewhere").click();
    assert_eq!(errors(&ui), 1, "leaving from the button");
}

#[test]
fn leaving_a_field_with_nothing_inside_still_marks_it() {
    let text = signal(String::new());
    let mut ui =
        mount(move || form((text_box(text).label("Name").required(), button("elsewhere"))));
    tab(&mut ui);
    assert_eq!(errors(&ui), 0);
    tab(&mut ui);
    assert_eq!(errors(&ui), 1);
}

#[test]
fn a_select_is_not_left_while_focus_is_in_its_list() {
    let chosen = signal(None::<&str>);
    let mut ui = mount(move || {
        form((
            select(signal(vec!["Apple", "Pear"]), |s| *s)
                .label(|s| *s)
                .selected(chosen)
                .search()
                .required(),
            button("elsewhere"),
        ))
    });
    tab(&mut ui);
    ui.press_key(Key::Down, Modifiers::empty());
    assert!(ui.has_open_popups());
    assert_eq!(errors(&ui), 0);
    ui.press_key(Key::Escape, Modifiers::empty());
    assert_eq!(errors(&ui), 0);
    tab(&mut ui);
    assert_eq!(errors(&ui), 1);
}
