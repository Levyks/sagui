//! A text box of one row beside a text input.
#![cfg(feature = "headless")]

use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn one_row_is_as_high_as_an_input_with_its_text_on_the_same_line() {
    for density in [Density::Compact, Density::Comfortable, Density::Touch] {
        let mut ui = TestApp::builder()
            .size(600, 300)
            .theme(Theme::sagui().density(density))
            .mount(|| {
                col![
                    hstack((
                        text_input(signal(String::from("Input"))).test_id("input"),
                        multi_line_text_box(signal(String::from("Box")))
                            .rows(1, 5)
                            .test_id("box"),
                    ))
                    .align(Alignment::Start)
                ]
            });
        let input = ui.by_test_id("input").bounds();
        let area = ui.by_test_id("box").bounds();
        assert!(
            (area.height() - input.height()).abs() < 0.01,
            "{density:?}: {area:?} beside {input:?}"
        );
        let top = |ui: &TestApp, wanted: &str| {
            ui.commands()
                .iter()
                .find_map(|c| match c {
                    RenderCommand::DrawText { text, origin, .. } if text == wanted => {
                        Some(origin.y)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (a, b) = (top(&ui, "Input"), top(&ui, "Box"));
        assert!((a - b).abs() < 0.51, "{density:?}: {a} and {b}");
    }
}
