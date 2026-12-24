//! Notifications coming and making room.
#![cfg(feature = "headless")]

use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::time::Duration;

fn app(placement: ToastPlacement, reduced: bool) -> (TestApp, Toasts) {
    let notes = toasts();
    let ui = TestApp::builder()
        .size(600, 400)
        .reduced_motion(reduced)
        .mount(move || toast_host(notes, col![text("page")]).placement(placement));
    (ui, notes)
}

/// Where the message is drawn, and how strongly.
fn drawn(ui: &TestApp, message: &str) -> (f64, u8) {
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::DrawText {
                text,
                origin,
                color,
                ..
            } if text == message => Some((origin.y, color.a)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{message} is not drawn"))
}

fn settle(ui: &mut TestApp) {
    for _ in 0..20 {
        ui.advance_time(Duration::from_millis(20));
    }
}

#[test]
fn a_toast_fades_and_slides_in_from_its_edge() {
    for (placement, from_below) in [
        (ToastPlacement::BottomRight, true),
        (ToastPlacement::TopCenter, false),
    ] {
        let (mut ui, notes) = app(placement, false);
        notes.success("first").persistent();
        ui.pump_frame();
        let (start, faint) = drawn(&ui, "first");
        ui.advance_time(Duration::from_millis(60));
        let (middle, half) = drawn(&ui, "first");
        settle(&mut ui);
        let (rest, full) = drawn(&ui, "first");
        assert!(faint < half && half < full, "{faint} {half} {full}");
        assert_eq!(full, 255);
        if from_below {
            assert!(start > middle && middle > rest, "{start} {middle} {rest}");
        } else {
            assert!(start < middle && middle < rest, "{start} {middle} {rest}");
        }
        assert!(!ui.is_animating(), "{placement:?} rests");
    }
}

#[test]
fn the_others_move_smoothly_when_one_leaves() {
    let (mut ui, notes) = app(ToastPlacement::BottomRight, false);
    notes.success("first").persistent();
    let second = notes.success("second").persistent().id();
    ui.pump_frame();
    settle(&mut ui);
    let before = drawn(&ui, "first").0;
    notes.dismiss(second);
    ui.pump_frame();
    let start = drawn(&ui, "first");
    assert!(
        (start.0 - before).abs() < 1.0,
        "no jump: {before} {start:?}"
    );
    assert_eq!(start.1, 255, "it does not fade again");
    ui.advance_time(Duration::from_millis(60));
    let middle = drawn(&ui, "first").0;
    settle(&mut ui);
    let rest = drawn(&ui, "first").0;
    assert!(before < middle && middle < rest, "{before} {middle} {rest}");
    assert!(!ui.is_animating());
}

#[test]
fn nothing_moves_with_reduced_motion() {
    let (mut ui, notes) = app(ToastPlacement::BottomRight, true);
    notes.success("first").persistent();
    ui.pump_frame();
    let start = drawn(&ui, "first");
    assert_eq!(start.1, 255);
    assert!(!ui.is_animating());
}
