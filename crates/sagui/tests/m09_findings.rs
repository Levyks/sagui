//! What writing the `orders` example ran into.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui::widgets::{nav_item, navigation_view, toast_host};

#[test]
fn one_click_saves_while_suggestions_are_open() {
    let name = signal(String::new());
    let saved = signal(0);
    let mut ui = TestApp::builder().size(600, 500).mount(|| {
        col![
            text_input(name)
                .label("City")
                .suggestions(signal(vec!["Porto", "Recife"])),
            button("Save").on_click(move || saved.update(|n| *n += 1)),
        ]
        .gap(120)
    });
    ui.input("City").fill("Porto");
    ui.button("Save").click();
    assert_eq!(saved.get(), 1);
}

#[test]
fn a_popup_lets_the_outside_press_through_only_when_asked() {
    for through in [false, true] {
        let open = signal(false);
        let pressed = signal(0);
        let mut ui = TestApp::builder().size(600, 500).mount(|| {
            let popup = popup(open, button("Open"), || text("Inside"));
            let popup = if through {
                popup.press_through()
            } else {
                popup
            };
            col![
                popup,
                button("Other").on_click(move || pressed.update(|n| *n += 1)),
            ]
            .gap(120)
        });
        open.set(true);
        ui.pump_frame();
        ui.button("Other").click();
        assert!(!open.get(), "the press closes it either way");
        assert_eq!(pressed.get(), usize::from(through));
    }
}

#[test]
#[ignore = "M09: a toast is painted over an open dialog but screen readers do not get it"]
fn a_toast_shown_while_a_dialog_is_open_is_accessible() {
    let open = signal(true);
    let mut notes = None;
    let mut ui = TestApp::builder().size(600, 500).mount(|| {
        let toasts = toasts();
        notes = Some(toasts);
        toast_host(toasts, dialog(open, || button("Inside")))
    });
    ui.pump_frame();
    notes.expect("mounted").danger("Not saved").persistent();
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"Not saved"), "it is painted");
    assert!(ui.dump().contains("Not saved"), "{}", ui.dump());
}

#[test]
#[ignore = "M09: PaneDisplayMode::Auto behaves like Left"]
fn an_automatic_navigation_pane_collapses_in_a_narrow_window() {
    let mut ui = TestApp::builder().size(420, 500).mount(|| {
        navigation_view(
            signal(0),
            vec![nav_item("Home", button("Content").fill_width())],
        )
        .display_mode(PaneDisplayMode::Auto)
    });
    let content = ui.button("Content").bounds();
    assert!(content.x0 < 100.0, "the pane takes {} DIP", content.x0);
}
