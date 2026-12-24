//! `PaneDisplayMode::Auto` and `LeftMinimal`.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui::widgets::{nav_item, navigation_view};

fn app(width: f64, mode: PaneDisplayMode, page: RwSignal<usize>) -> TestApp {
    let note = signal(String::new());
    TestApp::builder().size(width as u32, 500).mount(move || {
        navigation_view(
            page,
            vec![
                nav_item("Home", col![text_input(note).label("Note")]),
                nav_item("Settings", text("Options")),
            ],
        )
        .display_mode(mode)
    })
}

fn left_of_note(ui: &mut TestApp) -> f64 {
    ui.input("Note").bounds().x0
}

#[test]
fn wide_shows_the_pane_medium_icons_narrow_only_the_button() {
    let mut ui = app(1200.0, PaneDisplayMode::Auto, signal(0));
    let wide = left_of_note(&mut ui);
    assert!(wide > 150.0, "{wide}");

    let mut ui = ui.with_size(800.0, 500.0);
    let medium = left_of_note(&mut ui);
    assert!(medium > 30.0 && medium < 100.0, "{medium}");
    ui.expect_text("Settings");

    let mut ui = ui.with_size(420.0, 500.0);
    let narrow = left_of_note(&mut ui);
    assert!(narrow < 30.0, "{narrow}");
    assert!(!ui.dump().contains("Settings"), "{}", ui.dump());

    let mut ui = ui.with_size(1200.0, 500.0);
    assert_eq!(left_of_note(&mut ui), wide);
}

#[test]
fn the_narrow_pane_opens_over_the_page_and_closes_after_a_choice() {
    let page = signal(0);
    let mut ui = app(420.0, PaneDisplayMode::Auto, page);
    let at = left_of_note(&mut ui);
    ui.button("Toggle navigation").click();
    assert!(!ui.dump().contains("Note"), "the page is out of reach");
    ui.by_text("Settings").click();
    assert_eq!(page.get(), 1);
    assert!(!ui.dump().contains("Home"), "closed: {}", ui.dump());
    ui.expect_text("Options");

    // Escape and a press beside the pane close it, and the press is used up.
    ui.button("Toggle navigation").click();
    ui.press_key(Key::Escape, Default::default());
    ui.expect_text("Options");
    assert!(!ui.dump().contains("Home"));
    page.set(0);
    ui.pump_frame();
    assert_eq!(left_of_note(&mut ui), at);
    ui.button("Toggle navigation").click();
    ui.click_at(Point::new(400.0, 400.0));
    assert!(ui.dump().contains("Note"));
    assert!(!ui.dump().contains("Settings"));
}

#[test]
fn a_medium_pane_opens_over_the_page_without_moving_it() {
    let page = signal(0);
    let mut ui = app(800.0, PaneDisplayMode::Auto, page);
    ui.button("Toggle navigation").click();
    assert!(!ui.dump().contains("Note"));
    ui.press_key(Key::Down, Default::default());
    ui.press_key(Key::Down, Default::default());
    ui.press_key(Key::Enter, Default::default());
    assert_eq!(page.get(), 1);
    ui.expect_text("Options");
}

#[test]
fn left_minimal_is_the_narrow_state_at_any_width() {
    let mut ui = app(1200.0, PaneDisplayMode::LeftMinimal, signal(0));
    assert!(left_of_note(&mut ui) < 30.0);
    assert!(!ui.dump().contains("Settings"));
    ui.button("Toggle navigation").click();
    ui.expect_text("Settings");
}
