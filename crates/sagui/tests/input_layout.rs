#![cfg(feature = "headless")]
//! Inputs keep their natural height when their surroundings are taller.
use sagui::core::render::RenderCommand;
use sagui::{headless::TestApp, prelude::*};

/// Editor boxes in drawing order.
fn editors(ui: &TestApp) -> Vec<Rect> {
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::FillRoundedRect { rect, .. } if rect.rect().width() > 100. => {
                Some(rect.rect())
            }
            _ => None,
        })
        .collect()
}

fn heights(ui: &TestApp) -> Vec<f64> {
    editors(ui).iter().map(Rect::height).collect()
}

fn mount<V: View + 'static>(build: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(600, 400).mount(build)
}

/// The height every single-line editor has on its own.
fn natural() -> f64 {
    heights(&mount(|| col![text_input(signal(String::new()))]))[0]
}

fn pair(rows: GridLength) -> impl FnOnce() -> (TestApp, Signal<String>) {
    move || {
        let name = signal("x".to_string());
        let ui = mount(move || {
            grid![
                text_input(name).label("A").required().grid_cell(0, 0),
                text_input(signal(String::new())).label("B").grid_cell(0, 1),
            ]
            .rows([rows])
            .columns([GridLength::STAR, GridLength::STAR])
        });
        (ui, name)
    }
}

#[test]
fn error_does_not_resize_the_neighbour_in_a_grid_row() {
    let natural = natural();
    for rows in [GridLength::Auto, GridLength::STAR] {
        let (mut ui, name) = pair(rows)();
        let before = editors(&ui);
        assert_eq!(heights(&ui), [natural; 2]);
        name.set(String::new());
        ui.pump_frame();
        assert_eq!(editors(&ui), before);
    }
}

#[test]
fn every_single_line_input_keeps_its_height_beside_a_taller_cell() {
    let natural = natural();
    let ui = mount(|| {
        grid![
            text_input(signal(String::new()))
                .label("Tall")
                .hint("hint")
                .grid_cell(0, 0),
            text_input(signal(String::new())).grid_cell(0, 1),
            password_input(signal(String::new())).grid_cell(0, 2),
            number_input(signal(1.0)).grid_cell(0, 3),
        ]
        .rows([GridLength::Auto])
        .columns([GridLength::STAR; 4])
    });
    assert_eq!(heights(&ui), [natural; 4]);
}

#[test]
fn stretched_stacks_and_flex_leave_the_editor_natural() {
    let natural = natural();
    let ui = mount(|| {
        row![
            col![
                text_input(signal(String::new())).label("Flexed").flex(1),
                password_input(signal(String::new())).label("P").flex(1),
            ]
            .width(200),
            number_input(signal(1.0)).label("N"),
        ]
        .stretch()
    });
    assert_eq!(heights(&ui), [natural; 3]);
}

#[test]
fn explicit_height_still_covers_label_editor_and_message() {
    let natural = natural();
    let ui = mount(|| {
        col![
            text_input(signal(String::new())).height(70),
            text_input(signal(String::new())).label("L").height(90),
            number_input(signal(1.0)).hint("h").height(80),
            password_input(signal(String::new())).min_size(0, 60),
        ]
    });
    let heights = heights(&ui);
    assert_eq!(heights[0], 70.);
    assert!(heights[1] > natural && heights[1] < 90.);
    assert!(heights[2] > natural && heights[2] < 80.);
    assert_eq!(heights[3], 60.);
}

#[test]
fn multiline_editor_still_fills() {
    let ui = mount(|| {
        grid![
            multi_line_text_box(signal(String::new())).grid_cell(0, 0),
            text_input(signal(String::new())).grid_cell(0, 1),
        ]
        .rows([GridLength::Px(200.)])
        .columns([GridLength::STAR, GridLength::STAR])
    });
    assert!(heights(&ui).contains(&200.));
}

#[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
#[test]
fn required_message_follows_the_active_locale() {
    use sagui::localization::packs;
    let locale = signal(packs::brazilian_portuguese());
    let mut ui = TestApp::with_localization_signal(
        form![
            text_input(signal(String::new())).label("Nome").required(),
            password_input(signal(String::new()))
                .label("Senha")
                .required(),
            text_input(signal(String::new()))
                .label("Outro")
                .validate(|_| Err("This field is required".into())),
            submit_button("Ok"),
        ],
        locale,
    );
    ui.button("Ok").click();
    let count = |ui: &TestApp, text: &str| ui.drawn_texts().iter().filter(|t| **t == text).count();
    assert_eq!(count(&ui, "Este campo é obrigatório"), 2);
    assert_eq!(count(&ui, "This field is required"), 1);
    assert_eq!(
        ui.input("Nome").resolve().node.description(),
        Some("Este campo é obrigatório")
    );
    locale.set(packs::english());
    ui.pump_frame();
    assert_eq!(count(&ui, "Este campo é obrigatório"), 0);
    assert_eq!(count(&ui, "This field is required"), 3);
    assert_eq!(
        ui.input("Nome").resolve().node.description(),
        Some("This field is required")
    );
}
