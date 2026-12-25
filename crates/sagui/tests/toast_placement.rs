//! Where notifications stack.
#![cfg(feature = "headless")]

use sagui::core::event::{Key, Modifiers};
use sagui::core::geometry::{Insets, Rect};
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::time::Duration;

type Signal = sagui::core::reactive::RwSignal<bool>;

const VIEW: (f64, f64) = (800.0, 600.0);

fn app(placement: Option<ToastPlacement>, inset: Insets) -> TestApp {
    let notes = toasts();
    let mut ui = TestApp::builder().size(VIEW.0, VIEW.1).mount(move || {
        let host = toast_host(
            notes,
            col![button("Save").on_click(move || {
                notes.success("first").action("Undo", || {});
                notes.success("second");
            })],
        )
        .inset(inset);
        match placement {
            Some(placement) => host.placement(placement),
            None => host,
        }
    });
    ui.button("Save").click();
    ui
}

fn message(ui: &mut TestApp, text: &str) -> Rect {
    ui.by_role(Role::Status).name(text).bounds()
}

/// The messages and buttons of the toasts, in the order a screen reader meets them.
fn order(ui: &TestApp) -> Vec<String> {
    ui.semantics()
        .iter()
        .filter_map(|n| n.node.label().map(str::to_owned))
        .filter(|l| ["first", "second", "Undo"].contains(&l.as_str()))
        .collect()
}

#[test]
fn the_default_is_the_bottom_right_corner() {
    let mut ui = app(None, Insets::uniform(0.0));
    let (old, new) = (message(&mut ui, "first"), message(&mut ui, "second"));
    assert!(new.y0 > old.y1 && new.x0 > 400.0, "{old:?} {new:?}");
    assert!(new.y1 > 540.0);
    assert_eq!(order(&ui), ["first", "Undo", "second"]);
}

#[test]
fn each_placement_grows_from_its_edge() {
    use ToastPlacement::*;
    for placement in [
        TopLeft,
        TopCenter,
        TopRight,
        BottomLeft,
        BottomCenter,
        BottomRight,
    ] {
        let mut ui = app(Some(placement), Insets::uniform(0.0));
        let (old, new) = (message(&mut ui, "first"), message(&mut ui, "second"));
        let top = matches!(placement, TopLeft | TopCenter | TopRight);
        if top {
            assert!(new.y1 < old.y0 && new.y0 < 60.0, "{placement:?} {new:?}");
            // Read from top to bottom, so the newest first.
            assert_eq!(order(&ui), ["second", "first", "Undo"], "{placement:?}");
        } else {
            assert!(new.y0 > old.y1 && new.y1 > 540.0, "{placement:?} {new:?}");
            assert_eq!(order(&ui), ["first", "Undo", "second"], "{placement:?}");
        }
        // The message starts near the left of its card.
        match placement {
            TopLeft | BottomLeft => assert!(new.x0 < 100.0, "{new:?}"),
            TopCenter | BottomCenter => assert!(new.x0 > 200.0 && new.x0 < 300.0, "{new:?}"),
            TopRight | BottomRight => assert!(new.x0 > 400.0, "{new:?}"),
            _ => panic!("untested placement {placement:?}"),
        }
    }
}

#[test]
fn the_inset_keeps_them_clear_of_the_edges() {
    use ToastPlacement::*;
    for placement in [TopLeft, BottomRight] {
        let mut plain = app(Some(placement), Insets::uniform(0.0));
        let mut ui = app(Some(placement), Insets::new(10.0, 20.0, 30.0, 40.0));
        let (a, b) = (message(&mut plain, "second"), message(&mut ui, "second"));
        let (dx, dy) = if placement == TopLeft {
            (10.0, 20.0)
        } else {
            (-30.0, -40.0)
        };
        assert!((b.x0 - a.x0 - dx).abs() < 0.01, "{placement:?} {a:?} {b:?}");
        assert!((b.y0 - a.y0 - dy).abs() < 0.01, "{placement:?} {a:?} {b:?}");
    }
}

/// The cards on screen, by their messages, each with the room it takes.
fn cards(ui: &TestApp) -> Vec<(String, Rect)> {
    let nodes = ui.semantics();
    let buttons: Vec<Rect> = nodes
        .iter()
        .filter(|n| matches!(n.node.label(), Some("Close" | "Undo")))
        .map(|n| n.bounds)
        .collect();
    nodes
        .iter()
        .filter_map(|n| Some((n.node.label()?.to_owned(), n.bounds)))
        .filter(|(label, _)| label.starts_with("toast "))
        .map(|(label, text)| {
            let row = buttons
                .iter()
                .filter(|b| (b.center().y - text.center().y).abs() < 8.0)
                .fold(text, |all, b| all.union(*b));
            (label, row.inflate(8.0, 8.0))
        })
        .collect()
}

fn names(ui: &TestApp) -> Vec<String> {
    cards(ui).into_iter().map(|c| c.0).collect()
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// A page whose button raises three toasts, then opens a dialog `tall` higher
/// than its buttons.
fn under_dialog(size: (f64, f64), placement: ToastPlacement, tall: f64) -> (TestApp, Signal) {
    let notes = toasts();
    let open = signal(false);
    let ui = TestApp::builder().size(size.0, size.1).mount(move || {
        toast_host(
            notes,
            col![
                button("Raise").on_click(move || {
                    for n in 1..=3 {
                        notes.success(format!("toast {n}")).action("Undo", || {});
                    }
                }),
                dialog(open, move || {
                    col![
                        spacer().height(tall),
                        dialog_buttons((
                            button("Cancel").on_click(move || open.set(false)),
                            button("Remove"),
                        )),
                    ]
                })
                .title("Remove device?"),
            ],
        )
        .placement(placement)
    });
    (ui, open)
}

fn dialog_bounds(ui: &mut TestApp) -> Rect {
    ui.by_role(Role::Dialog).bounds()
}

#[test]
fn a_dialog_opening_over_toasts_keeps_its_room() {
    use ToastPlacement::*;
    for placement in [BottomRight, BottomLeft, TopCenter] {
        let (mut ui, open) = under_dialog((400.0, 420.0), placement, 0.0);
        ui.button("Raise").click();
        assert_eq!(cards(&ui).len(), 3);
        open.set(true);
        ui.pump_frame();
        let dialog = dialog_bounds(&mut ui);
        let shown = cards(&ui);
        assert!(
            !shown.is_empty() && shown.len() < 3,
            "{placement:?} {shown:?}"
        );
        for (name, card) in &shown {
            assert!(
                !overlap(*card, dialog),
                "{placement:?} {name} {card:?} {dialog:?}"
            );
        }
        // The oldest are up; the others wait.
        assert!(shown.iter().any(|c| c.0 == "toast 1"), "{shown:?}");
        assert!(!names(&ui).contains(&"toast 3".to_owned()));
        open.set(false);
        ui.pump_frame();
        assert_eq!(cards(&ui).len(), 3, "{placement:?}");
    }
}

#[test]
fn waiting_toasts_keep_their_time() {
    let (mut ui, open) = under_dialog((400.0, 420.0), ToastPlacement::BottomRight, 0.0);
    ui.button("Raise").click();
    open.set(true);
    ui.pump_frame();
    let up = cards(&ui).len();
    ui.advance_time(Duration::from_secs(6));
    ui.pump_frame();
    let next = names(&ui);
    assert!(
        !next.is_empty() && !next.contains(&"toast 1".to_owned()),
        "{next:?}"
    );
    assert!(next.contains(&"toast 3".to_owned()), "{next:?} after {up}");
    ui.advance_time(Duration::from_secs(4));
    ui.pump_frame();
    assert!(
        names(&ui).contains(&"toast 3".to_owned()),
        "a full time on screen"
    );
    ui.advance_time(Duration::from_secs(2));
    ui.pump_frame();
    assert!(names(&ui).is_empty(), "{:?}", names(&ui));
}

#[test]
fn with_no_room_the_newest_shows_on_the_edge_that_covers_less() {
    use ToastPlacement::*;
    for (placement, size) in [
        (BottomRight, (400.0, 420.0)),
        (TopRight, (400.0, 420.0)),
        (BottomRight, (400.0, 200.0)),
    ] {
        let (mut ui, open) = under_dialog(size, placement, 320.0);
        ui.button("Raise").click();
        open.set(true);
        ui.pump_frame();
        let shown = cards(&ui);
        assert_eq!(names(&ui), ["toast 3"], "{placement:?} {size:?}");
        let card = shown[0].1;
        assert!(card.y0 < 24.0 || card.y1 > size.1 - 24.0, "{card:?}");
        for name in ["Cancel", "Remove"] {
            let button = ui.button(name).bounds();
            assert!(
                button.intersect(card).area() < button.area() - 0.5,
                "{name} {button:?} under {card:?}"
            );
        }
        let close = ui
            .semantics()
            .iter()
            .find(|n| n.node.label() == Some("Close"))
            .map(|n| n.bounds.center())
            .unwrap();
        ui.click_at(close);
        ui.pump_frame();
        assert_eq!(names(&ui), ["toast 2"], "{placement:?} {size:?}");
    }
}

/// A tall dialog scrolls to show what has the focus; the card must not be on it.
#[test]
fn a_focused_control_scrolled_into_view_stays_uncovered() {
    for placement in [ToastPlacement::BottomRight, ToastPlacement::TopRight] {
        let (mut ui, open) = under_dialog((400.0, 420.0), placement, 320.0);
        ui.button("Raise").click();
        open.set(true);
        ui.pump_frame();
        for _ in 0..4 {
            ui.press_key(Key::Tab, Modifiers::empty());
            ui.pump_frame();
            let id = ui.focused();
            let focused = ui
                .semantics()
                .iter()
                .find(|n| Some(n.owner) == id)
                .filter(|n| matches!(n.node.label(), Some("Cancel" | "Remove")))
                .map(|n| n.bounds);
            let card = cards(&ui)[0].1;
            if let Some(focused) = focused {
                eprintln!("{placement:?} focused {focused:?} card {card:?}");
                assert!(
                    focused.intersect(card).area() < focused.area() - 0.5,
                    "{placement:?} {focused:?} under {card:?}"
                );
            }
        }
    }
}
