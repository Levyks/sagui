//! `App::theme_mode` at run time and the system's appearance.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

/// Shows which theme is in effect and what an app is told about the system.
fn probe() -> impl View {
    let system = system_dark();
    let seen = signal("light");
    col![
        custom_paint(10, 10, move |cx, _| {
            seen.set(if cx.theme().dark { "dark" } else { "light" });
        }),
        text(move || format!("system {}", if system.get() { "dark" } else { "light" })),
    ]
}

fn dark(ui: &TestApp) -> bool {
    ui.theme().dark
}

#[test]
fn the_mode_can_change_while_running_and_system_follows_live() {
    let mode = signal(ThemeMode::System);
    let mut ui = TestApp::builder().mount(probe).theme_mode(mode);
    assert!(!dark(&ui));

    ui.set_system_dark(true);
    assert!(dark(&ui), "follows the system");
    ui.expect_text("system dark");

    mode.set(ThemeMode::Light);
    ui.pump_frame();
    assert!(!dark(&ui), "a chosen mode wins");
    ui.expect_text("system dark");

    ui.set_system_dark(false);
    mode.set(ThemeMode::Dark);
    ui.pump_frame();
    assert!(dark(&ui));
    ui.expect_text("system light");

    mode.set(ThemeMode::System);
    ui.pump_frame();
    assert!(!dark(&ui));
}

#[test]
fn a_live_theme_follows_the_mode_once_theme_mode_is_given() {
    let density = signal(Density::Comfortable);
    let mode = signal(ThemeMode::System);
    let theme = move || Theme::indigo().density(density.get());
    let mut ui = TestApp::builder()
        .mount(probe)
        .bind_theme(theme)
        .theme_mode(mode);
    ui.set_system_dark(true);
    assert!(dark(&ui));
    density.set(Density::Touch);
    ui.pump_frame();
    assert!(dark(&ui), "the mode survives a change of the theme");
    assert_eq!(
        ui.theme().metrics,
        Theme::indigo().density(Density::Touch).metrics
    );
    mode.set(ThemeMode::Light);
    ui.pump_frame();
    assert!(!dark(&ui));
}

#[test]
fn a_live_theme_without_theme_mode_keeps_what_it_says() {
    let mut ui = TestApp::builder()
        .mount(probe)
        .bind_theme(move || Theme::indigo());
    ui.set_system_dark(true);
    assert!(!dark(&ui));
    ui.expect_text("system dark");
}
