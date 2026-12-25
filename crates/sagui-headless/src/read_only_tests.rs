//! Read-only date and time fields, and what the time field shares with the date
//! field.
use super::*;
use sagui_core::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
use sagui_core::event::{Key, Modifiers};
use sagui_core::geometry::Point;
use sagui_core::reactive::signal;
use sagui_widgets::{
    FormState, SimpleDate, SimpleTime, date_picker, date_range_picker, form, numeric_up_down,
    time_input, vstack,
};

const NONE: Modifiers = Modifiers::empty();
const CTRL: Modifiers = Modifiers::CTRL;

/// Everything a user or assistive technology can do to change a field.
fn poke(ui: &mut TestHarness) {
    for node in ui.semantics() {
        for action in [
            Action::Click,
            Action::SetValue,
            Action::Increment,
            Action::Decrement,
        ] {
            ui.perform_accessibility_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: node.id,
                data: Some(ActionData::Value("01/01/2001".into())),
            });
        }
        let center = node.bounds.center();
        if node.bounds.area() > 0.0 {
            ui.click_at(center);
            ui.click_at(Point::new(node.bounds.x1 - 12.0, center.y));
            ui.wheel_at(center, 0.0, 40.0);
        }
    }
    for key in [
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::Backspace,
        Key::Delete,
        Key::Enter,
        Key::Space,
        Key::F(4),
    ] {
        ui.press_key(key, NONE);
        ui.type_text("1");
    }
    ui.press_key(Key::Down, Modifiers::ALT);
    ui.press_key(Key::Char('x'), CTRL);
    ui.press_key(Key::Char('v'), CTRL);
    ui.pump_frame();
}

#[test]
fn read_only_date_and_time_fields_focus_and_copy_but_do_not_change() {
    let day = SimpleDate::new(2024, 3, 9);
    let date = signal(Some(day));
    let range = signal(Some((day, SimpleDate::new(2024, 3, 12))));
    let time = signal(Some(SimpleTime::new(14, 5)));
    type Mount = Box<dyn FnOnce() -> TestHarness>;
    let fields: [(Mount, &str); 3] = [
        (
            Box::new(move || {
                TestHarness::new(vstack((date_picker(date).clearable().read_only(true),)))
            }),
            "03/09/2024",
        ),
        (
            Box::new(move || {
                TestHarness::new(vstack((date_range_picker(range)
                    .clearable()
                    .read_only(true),)))
            }),
            "03/09/2024 – 03/12/2024",
        ),
        (
            Box::new(move || {
                TestHarness::new(vstack((time_input(time).clearable().read_only(true),)))
            }),
            "02:05 PM",
        ),
    ];
    for (mount, copied) in fields {
        let mut ui = mount().with_size(600.0, 600.0);
        ui.set_clipboard_text("12/12/2012");
        ui.press_key(Key::Tab, NONE);
        assert!(ui.focused().is_some(), "{copied} takes the focus");
        ui.press_key(Key::Char('c'), CTRL);
        assert_eq!(ui.clipboard_text().as_deref(), Some(copied));
        assert!(
            ui.semantics().iter().any(|n| n.node.is_read_only()),
            "{copied} is not announced as read-only"
        );
        ui.by_role(Role::Button).expect_count(0);
        poke(&mut ui);
        assert!(!ui.has_open_popups(), "{copied} opened");
    }
    assert_eq!(date.get(), Some(day));
    assert_eq!(range.get(), Some((day, SimpleDate::new(2024, 3, 12))));
    assert_eq!(time.get(), Some(SimpleTime::new(14, 5)));
}

#[test]
fn read_only_follows_its_signal() {
    let time = signal(Some(SimpleTime::new(14, 5)));
    let locked = signal(true);
    let mut ui = TestHarness::new(vstack((time_input(time).read_only(locked),)));
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Up, NONE);
    assert_eq!(time.get(), Some(SimpleTime::new(14, 5)));
    locked.set(false);
    ui.pump_frame();
    ui.press_key(Key::Up, NONE);
    assert_eq!(time.get(), Some(SimpleTime::new(15, 5)));
}

#[test]
fn a_time_field_clears_shows_a_placeholder_and_keeps_an_out_of_range_time() {
    let time = signal(None::<SimpleTime>);
    let state = FormState::new();
    let mut ui = TestHarness::new(vstack((form((time_input(time)
        .clearable()
        .placeholder("Opening time")
        .min(SimpleTime::new(9, 0))
        .max(SimpleTime::new(18, 0)),))
    .state(state.clone()),)));
    ui.expect_text("Opening time");
    ui.press_key(Key::Tab, NONE);
    ui.type_text("0730");
    ui.pump_frame();
    assert_eq!(time.get(), Some(SimpleTime::new(7, 30)), "kept as typed");
    assert!(!state.is_valid());
    ui.expect_text("Must be at least 09:00 AM");
    time.set(Some(SimpleTime::new(19, 0)));
    ui.pump_frame();
    ui.expect_text("Must be at most 06:00 PM");
    ui.button("Clear").click();
    assert_eq!(time.get(), None);
    assert!(state.is_valid());
}

#[test]
fn a_number_field_shows_its_placeholder_while_empty() {
    let value = signal(None::<i32>);
    let mut ui = TestHarness::new(vstack((numeric_up_down(value).placeholder("Any"),)));
    assert!(ui.drawn_texts().contains(&"Any"));
    value.set(Some(3));
    ui.pump_frame();
    assert!(!ui.drawn_texts().contains(&"Any"));
}

#[test]
fn a_date_or_time_that_does_not_exist_can_be_refused() {
    let wrong = SimpleDate::new(2023, 2, 31);
    assert_eq!((wrong.month, wrong.day, wrong.is_valid()), (2, 31, false));
    assert_eq!(SimpleDate::try_new(2023, 2, 29), None);
    assert_eq!(SimpleDate::try_new(2024, 13, 1), None);
    assert_eq!(
        SimpleDate::try_new(2024, 2, 29),
        Some(SimpleDate::new(2024, 2, 29))
    );
    assert_eq!(SimpleTime::try_new(24, 0), None);
    assert_eq!(SimpleTime::try_new(23, 59), Some(SimpleTime::new(23, 59)));
}

/// `new` keeps what it is given, so every control has to live with it.
#[test]
fn a_date_that_does_not_exist_reaches_no_panic() {
    use sagui_widgets::calendar;
    let odd = [
        SimpleDate::new(2023, 2, 31),
        SimpleDate::new(2024, 0, 0),
        SimpleDate::new(2024, 13, 40),
        SimpleDate::new(2024, 255, 255),
        SimpleDate::new(0, 0, 0),
        SimpleDate::new(9999, 12, 255),
        SimpleDate::new(-5, 200, 1),
    ];
    let keys = [
        Key::Enter,
        Key::Down,
        Key::Up,
        Key::Left,
        Key::Right,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::Tab,
        Key::Escape,
    ];
    for date in odd {
        for other in odd {
            let day = signal(date);
            let due = signal(Some(date));
            let span = signal(Some((date, other)));
            let fields: [Box<dyn FnOnce() -> TestHarness>; 3] = [
                Box::new(move || TestHarness::new(vstack((calendar(day).min(other),)))),
                Box::new(move || {
                    TestHarness::new(vstack((date_picker(due).min(other).max(date),)))
                }),
                Box::new(move || TestHarness::new(vstack((date_range_picker(span).max(other),)))),
            ];
            for mount in fields {
                let mut ui = mount().with_size(700.0, 700.0);
                ui.press_key(Key::Tab, NONE);
                ui.press_key(Key::Down, Modifiers::ALT);
                for key in keys {
                    ui.press_key(key, NONE);
                    ui.press_key(key, Modifiers::SHIFT);
                }
                ui.press_key(Key::Down, Modifiers::ALT);
                for node in ui.semantics().into_iter().take(12) {
                    ui.click_at(node.bounds.center());
                }
                ui.pump_frame();
            }
        }
    }
}
