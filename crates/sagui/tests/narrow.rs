//! Controls given less width than their texts want.
#![cfg(feature = "headless")]

use sagui::core::geometry::Rect;
use sagui::core::render::RenderCommand;
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::time::Duration;

const LONG: [&str; 3] = ["Day", "Permissions", "Notification history"];

fn segments(width: f64) -> TestApp {
    TestApp::builder().size(600, 300).mount(move || {
        col![
            segmented(LONG, signal("Day"))
                .label(|s| s)
                .width(width)
                .test_id("it")
        ]
    })
}

fn group(width: f64) -> TestApp {
    TestApp::builder().size(600, 300).mount(move || {
        col![
            radio_group(LONG, signal("Day"))
                .label(|s| s)
                .horizontal()
                .width(width)
                .test_id("it")
        ]
    })
}

fn texts(ui: &TestApp) -> Vec<String> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The options stay inside the control, keep their whole names and are drawn
/// one after another.
fn options_fit(ui: &mut TestApp) {
    let bounds = ui.by_test_id("it").bounds();
    let mut before = bounds.x0;
    for name in LONG {
        let option: Rect = ui.by_role(Role::RadioButton).name(name).bounds();
        assert!(option.x0 >= before - 0.01, "{name} at {option:?}");
        assert!(option.x1 <= bounds.x1 + 0.01, "{name} leaves {bounds:?}");
        before = option.x1;
    }
}

fn drawn_within(ui: &mut TestApp) {
    let bounds = ui.by_test_id("it").bounds();
    let list = ui.commands();
    let mut clips = Vec::new();
    for command in list {
        match command {
            RenderCommand::PushClip(rect) => clips.push(rect),
            RenderCommand::PopClip => {
                clips.pop();
            }
            RenderCommand::DrawText { text, origin, .. } => {
                let clipped = clips.last().is_some_and(|c| c.x1 <= bounds.x1 + 0.01);
                assert!(
                    clipped || origin.x < bounds.x1,
                    "{text:?} starts at {origin:?}, outside {bounds:?}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn padding_gives_way_before_any_text_is_cut() {
    for make in [segments, group] {
        let natural = make(560.0);
        natural.expect_no_overflow();
    }
    let mut roomy = TestApp::builder()
        .size(600, 300)
        .mount(|| col![segmented(LONG, signal("Day")).label(|s| s).test_id("it")]);
    let natural = roomy.by_test_id("it").bounds().width();
    let mut ui = segments(natural - 20.0);
    ui.expect_no_overflow();
    for name in LONG {
        assert!(texts(&ui).iter().any(|t| t == name), "{name} is whole");
    }
    options_fit(&mut ui);
}

#[test]
fn narrower_than_its_texts_it_ends_them_in_an_ellipsis() {
    for make in [segments, group] {
        let mut ui = make(220.0);
        ui.expect_no_overflow();
        options_fit(&mut ui);
        drawn_within(&mut ui);
        let texts = texts(&ui);
        assert!(texts.iter().any(|t| t == "Day"), "{texts:?}");
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("Noti") && t.ends_with("...")),
            "{texts:?}"
        );
    }
}

#[test]
fn a_cut_option_shows_its_text_after_the_pointer_rests() {
    for make in [segments, group] {
        let mut ui = make(220.0);
        let at = ui
            .by_role(Role::RadioButton)
            .name("Notification history")
            .bounds()
            .center();
        let whole = |ui: &TestApp| texts(ui).iter().any(|t| t == "Notification history");
        assert!(!whole(&ui));
        ui.move_to(at);
        ui.advance_time(Duration::from_millis(600));
        assert!(whole(&ui));
    }
}

#[test]
fn too_narrow_even_for_ellipses_is_reported() {
    for make in [segments, group] {
        let mut ui = make(50.0);
        let at = ui.by_test_id("it").bounds();
        assert_eq!(ui.performance_stats().overflow_count, 1, "{at:?}");
        drawn_within(&mut ui);
    }
}

#[test]
fn breadcrumbs_cut_the_last_step_with_an_ellipsis_and_report_no_room() {
    let trail = |width: f64| {
        TestApp::builder()
            .size(600, 300)
            .mount(move || col![breadcrumbs(LONG.map(crumb).to_vec()).width(width)])
    };
    let ui = trail(200.0);
    ui.expect_no_overflow();
    assert!(
        texts(&ui).iter().any(|t| t.ends_with("...")),
        "{:?}",
        texts(&ui)
    );
    assert_eq!(trail(30.0).performance_stats().overflow_count, 1);
}

fn buttons(width: f64) -> TestApp {
    TestApp::builder().size(600, 300).mount(move || {
        col![
            button_group((
                button("Day"),
                button("Permissions"),
                button("Notification history"),
            ))
            .width(width)
            .test_id("it")
        ]
    })
}

fn buttons_fit(ui: &mut TestApp) {
    let bounds = ui.by_test_id("it").bounds();
    let mut before = bounds.x0;
    for name in LONG {
        let button = ui.button(name).bounds();
        assert!(button.x0 >= before - 0.01, "{name} at {button:?}");
        assert!(button.x1 <= bounds.x1 + 0.01, "{name} leaves {bounds:?}");
        before = button.x1;
    }
}

#[test]
fn a_button_group_gives_up_padding_then_cuts_its_names() {
    let mut roomy = TestApp::builder().size(600, 300).mount(|| {
        col![
            button_group((
                button("Day"),
                button("Permissions"),
                button("Notification history"),
            ))
            .test_id("it")
        ]
    });
    let natural = roomy.by_test_id("it").bounds().width();
    let mut ui = buttons(natural - 20.0);
    ui.expect_no_overflow();
    buttons_fit(&mut ui);
    for name in LONG {
        assert!(texts(&ui).iter().any(|t| t == name), "{:?}", texts(&ui));
    }
    let mut ui = buttons(220.0);
    ui.expect_no_overflow();
    buttons_fit(&mut ui);
    drawn_within(&mut ui);
    let drawn = texts(&ui);
    assert!(drawn.iter().any(|t| t == "Day"), "{drawn:?}");
    assert!(
        drawn
            .iter()
            .any(|t| t.starts_with("Noti") && t.ends_with("...")),
        "{drawn:?}"
    );
}

#[test]
fn a_cut_button_of_a_group_has_a_tooltip() {
    let mut ui = buttons(220.0);
    let at = ui.button("Notification history").bounds().center();
    let whole = |ui: &TestApp| texts(ui).iter().any(|t| t == "Notification history");
    ui.move_to(at);
    ui.advance_time(Duration::from_millis(600));
    assert!(whole(&ui), "{:?}", texts(&ui));
    ui.move_to(sagui::core::geometry::Point::new(500.0, 200.0));
    assert!(!whole(&ui), "gone with the pointer");
    ui.move_to(at);
    ui.advance_time(Duration::from_millis(100));
    ui.move_to(sagui::core::geometry::Point::new(500.0, 200.0));
    ui.advance_time(Duration::from_millis(900));
    assert!(!whole(&ui), "not after the pointer has left");
    // A whole name needs none.
    let day = ui.button("Day").bounds().center();
    ui.move_to(day);
    ui.advance_time(Duration::from_millis(600));
    assert_eq!(texts(&ui).iter().filter(|t| *t == "Day").count(), 1);
}

#[test]
fn a_button_group_with_no_room_is_reported_and_paints_nothing_outside() {
    let mut ui = buttons(50.0);
    assert_eq!(ui.performance_stats().overflow_count, 1);
    drawn_within(&mut ui);
}
