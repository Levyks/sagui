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

const SENTENCE: &str = "Production: mark it with a warning colour everywhere in the application";

/// A checkbox, a radio button and a switch with a long label.
fn marks() -> [AnyView; 3] {
    [
        checkbox(SENTENCE, signal(false)).test_id("it").boxed(),
        radio_button(SENTENCE, 1, signal(0)).test_id("it").boxed(),
        toggle_switch(SENTENCE, signal(false)).test_id("it").boxed(),
    ]
}

#[test]
fn the_label_of_a_mark_wraps_beside_it() {
    let measure = |view: AnyView, width: u32| {
        let mut ui = TestApp::builder()
            .size(width, 300)
            .mount(move || col![view, text("below")].align(Alignment::Start));
        ui.expect_no_overflow();
        (ui.by_test_id("it").bounds(), ui.text_runs())
    };
    for (one, other) in marks().into_iter().zip(marks()) {
        let (wide, whole) = measure(one, 900);
        let (narrow, lines) = measure(other, 260);
        let lines = &lines[..lines.len() - 1];
        assert_eq!(whole.len(), 2, "one line where there is room");
        assert!(lines.len() > 1);
        let words: Vec<&str> = lines.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(words.join(" "), SENTENCE);
        // The first line stays where it was, and the others are below it.
        let first = whole[0].bounds;
        assert!((lines[0].bounds.y0 - first.y0).abs() < 0.01);
        for pair in lines.windows(2) {
            assert!(pair[1].bounds.y0 >= pair[0].bounds.y1 - 1.0, "{pair:?}");
            assert_eq!(pair[1].bounds.x0, first.x0);
        }
        assert!(lines.iter().all(|run| run.bounds.x1 <= 260.0), "{lines:?}");
        assert!(narrow.height() > wide.height());
        assert!(lines[lines.len() - 1].bounds.y1 <= narrow.y1);
    }
}

#[test]
fn a_mark_with_room_keeps_its_width_in_a_row() {
    for view in marks() {
        let mut ui = TestApp::builder()
            .size(900, 100)
            .mount(move || row![view, button("Save")]);
        let it = ui.by_test_id("it").bounds();
        assert_eq!(ui.text_runs().len(), 2);
        assert!((ui.button("Save").bounds().x0 - it.x1).abs() < 0.01);
        assert!((ui.text_runs()[0].bounds.x1 - it.x1).abs() < 0.01);
    }
}

#[test]
fn a_row_of_a_grid_is_as_tall_as_what_wraps_in_it() {
    for view in marks() {
        let mut ui = TestApp::builder().size(260, 400).mount(move || {
            grid![
                view.grid_cell(0, 0),
                text_block(SENTENCE).wrap().grid_cell(1, 0),
                text("below").test_id("below").grid_cell(2, 0),
            ]
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
        });
        ui.expect_no_overflow();
        let runs = ui.text_runs();
        for pair in runs.windows(2) {
            assert!(pair[1].bounds.y0 >= pair[0].bounds.y1 - 1.0, "{pair:?}");
        }
        assert!(ui.by_test_id("it").bounds().height() > 40.0);
    }
}

#[test]
fn text_that_is_cut_without_a_sign_is_an_overflow() {
    let count = |view: AnyView| {
        let ui = TestApp::builder()
            .size(600, 400)
            .mount(move || col![view].align(Alignment::Start));

        ui.performance_stats().overflow_count
    };
    let cut: [AnyView; 6] = [
        label(SENTENCE).width(100).boxed(),
        text_block(SENTENCE).width(100).boxed(),
        button(SENTENCE).width(100).boxed(),
        badge(SENTENCE).width(100).boxed(),
        checkbox("W", signal(false)).width(26).boxed(),
        show(true, label(SENTENCE)).width(100).boxed(),
    ];
    for (index, view) in cut.into_iter().enumerate() {
        assert_eq!(count(view), 1, "{index}");
    }
    // An ellipsis or a tooltip tells the reader, and wrapped text is all there.
    let told: [AnyView; 5] = [
        label(SENTENCE)
            .trimming(TextTrimming::CharacterEllipsis)
            .width(100)
            .boxed(),
        label(SENTENCE).tooltip_when_cut().width(100).boxed(),
        text_block(SENTENCE)
            .trimming(TextTrimming::WordEllipsis)
            .width(100)
            .boxed(),
        text_block(SENTENCE).wrap().width(100).boxed(),
        label(SENTENCE).boxed(),
    ];
    for (index, view) in told.into_iter().enumerate() {
        assert_eq!(count(view), 0, "{index}");
    }
}
