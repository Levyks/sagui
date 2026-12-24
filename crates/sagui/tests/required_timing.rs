//! Outside a form, "required" waits until the field was touched. Other errors do not.
#![cfg(feature = "headless")]

use sagui::core::accesskit::Invalid;
use sagui::headless::TestApp;
use sagui::prelude::*;

const REQUIRED: &str = "This field is required";

fn app<V: View>(view: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(600, 500).mount(view)
}

fn shows(ui: &TestApp, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

fn invalid(ui: &mut TestApp, label: &str) -> bool {
    ui.input(label).resolve().node.invalid() == Some(Invalid::True)
}

fn leave(ui: &mut TestApp) {
    ui.click_at(Point::new(590.0, 490.0));
}

#[test]
fn required_shows_once_the_field_was_left() {
    let mut ui = app(|| col![text_input(signal(String::new())).label("Name").required()]);
    assert!(!shows(&ui, REQUIRED));
    assert!(!invalid(&mut ui, "Name"));
    assert!(ui.input("Name").resolve().node.is_required());
    ui.input("Name").click();
    assert!(!shows(&ui, REQUIRED), "still in it");
    leave(&mut ui);
    assert!(shows(&ui, REQUIRED));
    assert!(invalid(&mut ui, "Name"));
}

#[test]
fn required_shows_once_the_user_emptied_the_field() {
    let mut ui = app(|| col![text_input(signal(String::new())).label("Name").required()]);
    ui.input("Name").click();
    ui.type_text("a");
    ui.press_key(Key::Backspace, Modifiers::empty());
    assert!(shows(&ui, REQUIRED));
}

#[test]
fn an_application_write_does_not_touch_the_field() {
    let name = signal("Ada".to_string());
    let mut ui = app(move || col![text_input(name).label("Name").required()]);
    name.set(String::new());
    ui.pump_frame();
    assert!(!shows(&ui, REQUIRED));
}

#[test]
fn enter_on_a_field_that_submits_shows_it() {
    let mut ui = app(|| {
        col![
            text_input(signal(String::new()))
                .label("Name")
                .required()
                .on_submit(|| {})
        ]
    });
    ui.input("Name").click();
    ui.press_key(Key::Enter, Modifiers::empty());
    assert!(shows(&ui, REQUIRED));
}

#[test]
fn an_error_about_a_value_shows_at_once() {
    let mut ui = app(|| {
        col![
            number_input(signal(99999u32))
                .label("Port")
                .required()
                .validate(|v| if *v < 65536 {
                    Ok(())
                } else {
                    Err("No such port")
                })
        ]
    });
    assert!(shows(&ui, "No such port"));
    assert!(invalid(&mut ui, "Port"));
}

#[test]
fn an_empty_required_field_hides_its_other_rules_too() {
    let ui = app(|| {
        col![
            text_input(signal(String::new()))
                .label("Email")
                .validate(|v| if v.contains('@') {
                    Ok(())
                } else {
                    Err("Bad address")
                })
                .required()
        ]
    });
    assert!(!shows(&ui, "Bad address") && !shows(&ui, REQUIRED));
}

#[test]
fn an_error_the_application_sets_shows_at_once() {
    let ui = app(|| {
        col![
            text_input(signal(String::new()))
                .label("Name")
                .required()
                .validation_error(Some("Taken".into()))
        ]
    });
    assert!(shows(&ui, "Taken"));
}

#[test]
fn every_kind_of_input_waits() {
    let ui = app(|| {
        col![
            number_input(signal(None::<u32>)).label("Number").required(),
            date_picker(signal(None::<SimpleDate>))
                .label("Date")
                .required(),
            time_input(signal(None::<SimpleTime>))
                .label("Time")
                .required(),
            date_range_picker(signal(None::<(SimpleDate, SimpleDate)>))
                .label("Range")
                .required(),
            select(signal(vec!["One"]), |w: &&str| *w)
                .field_label("Pick")
                .required(),
            password_input(signal(String::new()))
                .label("Secret")
                .required(),
        ]
    });
    assert!(!shows(&ui, REQUIRED), "{:?}", ui.drawn_texts());
}

#[cfg(feature = "derive")]
#[derive(Store, Form)]
struct Account {
    #[form(required)]
    email: String,
}

#[cfg(feature = "derive")]
#[test]
fn the_derived_rule_waits_too() {
    let account = store(Account {
        email: String::new(),
    });
    let mut ui = app(move || {
        col![
            text_input(account.email())
                .label("Email")
                .validation_error(move || account.with(|a| a.field_error("email")))
        ]
    });
    assert!(!shows(&ui, REQUIRED));
    ui.input("Email").click();
    leave(&mut ui);
    assert!(shows(&ui, REQUIRED));
}
