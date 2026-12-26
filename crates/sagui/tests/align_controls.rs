//! `align_controls`: a row lines its views up on their controls, whatever labels,
//! hints and errors surround them.
#![cfg(feature = "headless")]

use sagui::core::style::Density;
use sagui::headless::TestApp;
use sagui::prelude::*;

const LONG: &str = "Enter the name of the person who is going to receive the whole order";

const DENSITIES: [Density; 3] = [Density::Compact, Density::Comfortable, Density::Touch];

fn app<V: View>(density: Density, view: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder()
        .size(800, 600)
        .theme(Theme::sagui().density(density))
        .mount(view)
}

/// The middle of the line of text `text`, which stands in the middle of its control.
fn middle(ui: &TestApp, text: &str) -> f64 {
    let runs = ui.text_runs();
    let run = runs
        .iter()
        .find(|run| run.text == text)
        .unwrap_or_else(|| panic!("{text:?} is not drawn: {:?}", ui.drawn_texts()));
    run.bounds.center().y
}

#[track_caller]
fn level(ui: &TestApp, texts: &[&str]) {
    let first = middle(ui, texts[0]);
    for text in texts {
        let at = middle(ui, text);
        assert!(
            (at - first).abs() <= 1.0,
            "{text:?} at {at}, {:?} at {first}",
            texts[0]
        );
    }
}

fn places(ui: &TestApp, texts: &[&str]) -> Vec<f64> {
    texts.iter().map(|text| middle(ui, text)).collect()
}

#[test]
fn fields_and_a_button_as_errors_come_and_go() {
    for density in DENSITIES {
        let error = signal(None::<&'static str>);
        let shown = move || error.get().map(ValidationError::new);
        let mut ui = app(density, move || {
            col![
                row![
                    text_input(signal("ada".to_string()))
                        .label("Name")
                        .hint("As on the card")
                        .validation_error(shown),
                    number_input(signal(7u32))
                        .label("Qty")
                        .validation_error(shown),
                    text_input(signal("oslo".to_string())),
                    checkbox("Gift", signal(false)),
                    button("Add"),
                ]
                .gap(12)
                .align_controls(),
                label("below"),
            ]
        });
        let all = ["ada", "7", "oslo", "Gift", "Add"];
        level(&ui, &all);
        let before = places(&ui, &all);
        let below = middle(&ui, "below");
        for message in [Some("Required"), Some(LONG), None] {
            error.set(message);
            ui.pump_frame();
            level(&ui, &all);
            assert_eq!(places(&ui, &all), before, "{density:?}: {message:?} moved");
        }
        error.set(Some(LONG));
        ui.pump_frame();
        assert!(middle(&ui, "below") > below, "the row grew");
        let lowest = ui
            .text_runs()
            .iter()
            .filter(|run| LONG.contains(run.text.as_str()) && run.text.len() > 4)
            .map(|run| run.bounds.y1)
            .fold(0.0, f64::max);
        assert!(lowest <= middle(&ui, "below"), "the message is inside it");
    }
}

#[test]
fn nested_rows_wrappers_and_first_rows() {
    for density in DENSITIES {
        let pick = signal("First".to_string());
        let ui = app(density, move || {
            row![
                row![
                    text_input(signal("ada".to_string())).label("Name"),
                    button("Find"),
                ]
                .align_controls(),
                radio_group(["First".to_string(), "Second".to_string()], pick)
                    .label(|s: &String| s)
                    .field_label("Choice"),
                field("Code", text_input(signal("x1".to_string()))),
                show(true, text_input(signal("shown".to_string())).label("Shown")),
                col![text_input(signal("padded".to_string())).label("Padded")].padding(0),
                form_field(
                    signal(0u8),
                    col![button("Star"), button("Moon")].align(Alignment::Start)
                )
                .label("Rating"),
                button("Add").margin(4),
            ]
            .gap(8)
            .align_controls()
        });
        level(&ui, &["ada", "Find", "First", "x1", "shown", "Star", "Add"]);
    }
}

#[test]
fn a_row_told_to_stays_at_the_top() {
    let ui = app(Density::Comfortable, || {
        row![
            text_input(signal("ada".to_string())).label("Name"),
            button("Add")
        ]
        .align(Alignment::Start)
    });
    assert!(middle(&ui, "Add") < middle(&ui, "ada"));
}

#[test]
fn each_line_of_a_wrap_panel() {
    for density in DENSITIES {
        let mut ui = TestApp::builder()
            .size(520, 600)
            .theme(Theme::sagui().density(density))
            .mount(|| {
                wrap_panel((
                    text_input(signal("ada".to_string()))
                        .label("Name")
                        .width(200.0),
                    checkbox("Gift", signal(false)).validation_error(Some(LONG.into())),
                    button("Add"),
                    text_input(signal("oslo".to_string()))
                        .label("City")
                        .width(400.0),
                    button("Go"),
                ))
                .spacing(8.0)
                .align_controls()
            });
        ui.pump_frame();
        level(&ui, &["ada", "Gift", "Add"]);
        level(&ui, &["oslo", "Go"]);
        assert!(middle(&ui, "oslo") > middle(&ui, "ada") + 20.0, "two lines");
    }
}

/// The message of a field in a wrapping panel does not take the whole line.
#[test]
fn a_message_in_a_wrap_panel_keeps_its_field_narrow() {
    let ui = app(Density::Comfortable, || {
        wrap_panel((
            checkbox("Gift", signal(false)).validation_error(Some(LONG.into())),
            button("Add"),
        ))
        .spacing(8.0)
    });
    let add = ui
        .text_runs()
        .into_iter()
        .find(|run| run.text == "Add")
        .unwrap()
        .bounds;
    assert!(add.x0 < 200.0 && add.y0 < 40.0, "pushed to {add:?}");
}

/// A width of its own is all for what is inside.
#[test]
fn a_column_of_a_given_width_in_a_wrap_panel() {
    let ui = app(Density::Comfortable, || {
        wrap_panel((
            col![checkbox("Gift", signal(false)).validation_error(Some(LONG.into()))].width(600.0),
        ))
    });
    assert!(ui.drawn_texts().contains(&LONG));
}

#[test]
fn selects_switches_and_sliders() {
    let ui = app(Density::Comfortable, || {
        row![
            select(signal(vec!["Engineer"]), |s| *s)
                .label(|s| s)
                .field_label("Role")
                .selected(signal(Some("Engineer"))),
            toggle_switch("Sync", signal(true)).validation_error(Some(LONG.into())),
            slider(signal(1.0), 0.0, 2.0).width(120.0),
            button("Add"),
        ]
        .gap(12)
        .align_controls()
    });
    level(&ui, &["Engineer", "Sync", "Add"]);
}

#[test]
fn switched_views_pass_their_control_on() {
    let ui = app(Density::Comfortable, || {
        row![
            switch(signal(1u8), |_: &u8| {
                text_input(signal("ada".to_string())).label("Name")
            }),
            dyn_view(
                || 1,
                |_| text_input(signal("oslo".to_string())).label("City")
            ),
            button("Add"),
        ]
        .align_controls()
    });
    level(&ui, &["ada", "oslo", "Add"]);
}

#[test]
fn a_view_with_its_own_v_align_is_placed_by_it() {
    for wrapped in [false, true] {
        let ui = app(Density::Comfortable, move || {
            let views = (
                text_input(signal("ada".to_string()))
                    .label("Name")
                    .hint("As on the card"),
                button("Top").v_align(Alignment::Start),
                button("End").v_align(Alignment::End),
                button("Add"),
            );
            col![
                if wrapped {
                    wrap_panel(views).spacing(8.0).align_controls().boxed()
                } else {
                    hstack(views).gap(8).align_controls().boxed()
                },
                label("below"),
            ]
        });
        level(&ui, &["ada", "Add"]);
        assert!(middle(&ui, "Top") < middle(&ui, "ada") - 10.0, "{wrapped}");
        assert!(middle(&ui, "End") > middle(&ui, "ada") + 10.0, "{wrapped}");
        assert!(middle(&ui, "End") < middle(&ui, "below"), "{wrapped}");
    }
}
