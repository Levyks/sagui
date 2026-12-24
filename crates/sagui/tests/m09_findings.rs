//! What writing the `orders` example ran into.
#![cfg(feature = "headless")]

use sagui::core::render::RenderCommand;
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
fn a_toast_shown_while_a_dialog_is_open_is_accessible() {
    let open = signal(true);
    let (behind, undone) = (signal(0), signal(0));
    let mut notes = None;
    let mut ui = TestApp::builder().size(600, 500).mount(|| {
        let toasts = toasts();
        notes = Some(toasts);
        let page = col![
            button("Behind").on_click(move || behind.update(|n| *n += 1)),
            dialog(open, || button("Inside")),
        ];
        toast_host(toasts, page)
    });
    ui.pump_frame();
    notes
        .expect("mounted")
        .danger("Not saved")
        .action("Retry", move || undone.update(|n| *n += 1))
        .persistent();
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"Not saved"), "it is painted");
    assert!(ui.dump().contains("Not saved"), "{}", ui.dump());
    assert!(
        !ui.dump().contains("Behind"),
        "nothing else of the page: {}",
        ui.dump()
    );

    // Tab goes from the dialog to the toast and back, never to the page.
    let mut reached = false;
    for _ in 0..6 {
        ui.press_key(Key::Tab, Default::default());
        ui.press_key(Key::Enter, Default::default());
        reached |= undone.get() > 0;
        if reached {
            break;
        }
    }
    assert!(reached, "the toast action by keyboard");
    assert_eq!(behind.get(), 0);
    assert!(open.get());

    notes
        .expect("mounted")
        .danger("Again")
        .action("Retry", move || undone.update(|n| *n += 1))
        .persistent();
    ui.pump_frame();
    ui.button("Retry").click();
    assert_eq!(undone.get(), 2);
    assert!(
        open.get(),
        "a press on a toast is not a press beside the dialog"
    );
}

#[test]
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

#[test]
fn a_select_showing_its_missing_label_is_not_greyed() {
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        col![
            select_of(signal(vec!["Chile"]))
                .missing_label(|key| format!("Unknown {key}"))
                .selected(signal(Some("Peru"))),
            select_of(signal(vec!["Chile"])).selected(signal(Some("Nowhere"))),
        ]
    });
    ui.pump_frame();
    let colors = ui.theme().colors;
    let ink = |wanted: &str| {
        ui.commands()
            .iter()
            .find_map(|command| match command {
                RenderCommand::DrawText { text, color, .. } if text == wanted => Some(*color),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{wanted} was not drawn"))
    };
    assert_eq!(ink("Unknown Peru"), colors.text);
    // Still on its way: nothing says what to show.
    assert_eq!(ink("\u{2026}"), colors.muted);
}
