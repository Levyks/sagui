//! The error or hint under a narrow control takes the width the form offers.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

const ERROR: &str = "Accept the terms and the privacy notice to continue with the order";

fn app<V: View>(view: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(360, 600).mount(view)
}

/// The lines of the message, each drawn whole and inside the window.
fn message(ui: &TestApp) -> Vec<Rect> {
    let runs: Vec<_> = ui
        .text_runs()
        .into_iter()
        .filter(|run| ERROR.contains(run.text.as_str()) && run.text.len() > 3)
        .collect();
    let said: Vec<_> = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(said.join(" "), ERROR);
    for run in &runs {
        assert!(
            run.bounds.x1 <= run.clip.x1 + 0.5 && run.bounds.x1 <= 340.5,
            "{:?} ends at {} and is cut at {}",
            run.text,
            run.bounds.x1,
            run.clip.x1
        );
    }
    runs.iter().map(|run| run.bounds).collect()
}

#[test]
fn narrow_controls_show_the_whole_message() {
    let bad = || Some(ValidationError::new(ERROR));
    macro_rules! check {
        ($name:literal, $control:expr) => {{
            let mut ui = app(move || {
                form![$control.validation_error(bad()), submit_button("Go")].padding(20)
            });
            ui.button("Go").click();
            let lines = message(&ui);
            assert!(
                lines.iter().any(|line| line.x1 > 200.0),
                "{}: not the width of the form: {lines:?}",
                $name
            );
            assert_eq!(ui.performance_stats().overflow_count, 0, "{}", $name);
        }};
    }
    check!("checkbox", checkbox("I accept", signal(false)));
    check!("switch", toggle_switch("On", signal(false)));
    check!("radios", radio_group(["a", "b"], signal("a")).label(|s| s));
    check!("slider", slider(signal(1.0), 0.0, 10.0).width(90.0));
    check!("segmented", segmented(["a", "b"], signal("a")).label(|s| s));
    check!("number", number_input(signal(1u32)).width(90.0));
}

#[test]
fn the_control_is_no_wider_for_its_message() {
    let terms = signal(false);
    let mut ui = app(move || {
        form![
            checkbox("I accept", terms).validation_error(Some(ERROR.into())),
            submit_button("Go")
        ]
        .padding(20)
    });
    ui.button("Go").click();
    let line = ui.by_text("I accept").bounds();
    ui.click_at(Point::new(300.0, line.y0 + 10.0));
    assert!(!terms.get(), "a press beside the box ticked it");
    ui.click_at(Point::new(30.0, line.y0 + 10.0));
    assert!(terms.get());
}

/// Where nothing limits the width, as along a row, a long message wraps under the
/// control instead of pushing its neighbours away.
#[test]
fn a_message_does_not_widen_a_field_of_a_row() {
    let widths = |message: Option<&'static str>| {
        let mut ui = TestApp::builder().size(800, 400).mount(move || {
            let error = move || message.map(ValidationError::new);
            form![
                row![
                    text_input(signal(String::new()))
                        .label("Name")
                        .validation_error(error()),
                    number_input(signal(1u32))
                        .label("Qty")
                        .width(70.0)
                        .validation_error(error()),
                    checkbox("Gift", signal(false)).validation_error(error()),
                    submit_button("Add"),
                ]
                .gap(12)
            ]
            .padding(20)
        });
        ui.button("Add").click();
        for run in ui
            .text_runs()
            .iter()
            .filter(|r| r.text.len() > 4 && ERROR.contains(r.text.as_str()))
        {
            assert!(
                run.bounds.x1 <= run.clip.x1 + 0.5 && run.bounds.x1 <= 800.0,
                "{:?} is cut",
                run.text
            );
        }
        let gift = ui.by_text("Gift").bounds().width();
        [
            ui.input("Name").bounds().width(),
            ui.input("Qty").bounds().width(),
            gift,
        ]
    };
    let without = widths(None);
    let with = widths(Some(ERROR));
    for (without, with) in without.into_iter().zip(with) {
        assert!(
            with <= without.max(160.0) + 0.5,
            "{without} without a message, {with} with it"
        );
    }
}
