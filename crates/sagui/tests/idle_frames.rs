//! A window that only pulses, or does nothing, asks for few frames or none.

#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use std::time::Duration;

/// What the desktop host waits at least.
const SCREEN: Duration = Duration::from_millis(8);

/// Frames a window would draw in ten seconds by itself, timers aside.
fn frames(ui: &mut TestApp) -> u32 {
    let (mut frames, mut left) = (0, Duration::from_secs(10));
    while let Some(wait) = ui.next_frame_in() {
        let step = wait.max(SCREEN);
        if step > left {
            break;
        }
        ui.advance_time(step);
        left -= step;
        frames += 1;
    }
    frames
}

fn open<V: View>(build: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(400, 300)
        .reduced_motion(false)
        .mount(build)
}

#[test]
fn a_pulsing_dot_asks_for_twenty_frames_a_second() {
    let mut ui = open(|| status_dot("Busy").pulse(true));
    assert_eq!(frames(&mut ui), 200);
}

#[test]
fn a_spinner_beside_it_keeps_every_frame() {
    let mut ui = open(|| col![status_dot("Busy").pulse(true), progress_ring()]);
    ui.advance_time(SCREEN);
    assert_eq!(ui.next_frame_in(), Some(Duration::ZERO));
    assert_eq!(frames(&mut ui), 1250);
}

#[test]
fn reduced_motion_holds_the_pulse() {
    let mut ui = TestApp::builder().mount(|| status_dot("Busy").pulse(true));
    assert_eq!(frames(&mut ui), 0);
}

#[test]
fn a_static_page_and_its_timers_ask_for_none() {
    let ticks = signal(0);
    let mut ui = open(move || {
        interval(Duration::from_secs(1), move || ticks.update(|n| *n += 1));
        col![
            text(move || ticks.get().to_string()),
            status_dot("Online").success()
        ]
    });
    assert_eq!(frames(&mut ui), 0);
    ui.advance_time(Duration::from_secs(1));
    assert_eq!(ticks.get_untracked(), 1);
    assert_eq!(ui.next_frame_in(), None);
}

#[test]
fn a_hidden_dot_and_spinner_ask_for_none() {
    let shown = signal(true);
    let mut ui = open(move || {
        show(
            move || shown.get(),
            col![status_dot("Busy").pulse(true), progress_ring()],
        )
    });
    assert!(frames(&mut ui) > 0);
    shown.set(false);
    ui.advance_time(SCREEN);
    assert_eq!(frames(&mut ui), 0);
    shown.set(true);
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 0);
}

#[test]
fn scrolled_away_they_ask_for_none_and_start_again_when_back() {
    let scroll = scroll_handle();
    let mut ui = open(move || {
        scroll_viewer(col![
            status_dot("Busy").pulse(true),
            progress_ring(),
            spacer().height(2000.0),
        ])
        .scroll_handle(scroll)
    });
    assert!(frames(&mut ui) > 0);
    scroll.scroll_to_bottom();
    ui.advance_time(Duration::from_secs(1));
    ui.advance_time(SCREEN);
    assert_eq!(frames(&mut ui), 0);
    scroll.scroll_to_top();
    ui.advance_time(Duration::from_secs(1));
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 0);
}

#[test]
fn a_minimised_window_and_a_page_left_behind_ask_for_none() {
    let cell = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = cell.clone();
    let mut ui = open(move || {
        let router = router(0);
        out.set(Some(router));
        router.view(|page| match page {
            0 => col![status_dot("Busy").pulse(true), progress_ring()].boxed(),
            _ => label("Still").boxed(),
        })
    });
    assert!(frames(&mut ui) > 0);
    ui.set_window_hidden(true);
    assert_eq!(frames(&mut ui), 0);
    ui.set_window_hidden(false);
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 0);
    cell.get().unwrap().go(1);
    ui.advance_time(Duration::from_secs(1));
    ui.advance_time(SCREEN);
    assert_eq!(frames(&mut ui), 0);
}

/// With nothing else that moves to wake the window.
#[test]
fn a_spinner_alone_turns_from_its_first_frame() {
    // `mount` lays out before the first tick, and a window after it.
    let mut ui = open(|| progress_ring());
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 1000, "just opened");

    let busy = signal(false);
    let mut ui = open(move || button("Save").busy(move || busy.get()));
    ui.advance_time(SCREEN);
    assert_eq!(frames(&mut ui), 0);
    busy.set(true);
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 1000, "a button that starts to load");

    let shown = signal(false);
    let mut ui = open(move || show(move || shown.get(), progress_ring()));
    ui.advance_time(SCREEN);
    assert_eq!(frames(&mut ui), 0);
    shown.set(true);
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 1000, "shown later");

    let rows = signal(vec![]);
    let mut ui = open(move || for_each_keyed(rows, |n: &u32| *n, |_, _| progress_ring()));
    ui.advance_time(SCREEN);
    rows.set(vec![1]);
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 1000, "made later");

    let scroll = scroll_handle();
    let mut ui = open(move || {
        scroll_viewer(col![spacer().height(2000.0), progress_ring()]).scroll_handle(scroll)
    });
    ui.advance_time(SCREEN);
    assert_eq!(frames(&mut ui), 0);
    scroll.scroll_to_bottom();
    ui.advance_time(SCREEN);
    assert!(frames(&mut ui) > 1000, "scrolled to");
}
