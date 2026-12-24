//! Where notifications stack.
#![cfg(feature = "headless")]

use sagui::core::geometry::{Insets, Rect};
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;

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
