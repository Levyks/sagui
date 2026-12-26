//! Tests for touch input: taps, panning with momentum, and widgets that own their drags.

use super::*;
use TouchPhase::{Cancelled, Ended, Moved, Started};
use sagui_core::reactive::{RwSignal, signal};
use sagui_widgets::{
    button, hsplitter, label, list, numeric_up_down, scroll_viewer, slider, vstack,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// y of the drawn text `needle`.
fn y_of(app: &TestHarness, needle: &str) -> f64 {
    app.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. } if text == needle => Some(origin.y),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{needle:?} not drawn: {:?}", app.drawn_texts()))
}

/// A 200x200 viewport over 2000px of content that starts with a 200x100 button.
fn page() -> (TestHarness, Rc<Cell<u32>>) {
    let clicks = Rc::new(Cell::new(0));
    let counter = clicks.clone();
    let view = scroll_viewer(vstack((
        button("top")
            .on_click(move || counter.set(counter.get() + 1))
            .frame_size(180.0, 100.0),
        label("middle").frame_size(180.0, 1900.0),
    )));
    (TestHarness::new(view).with_size(200.0, 200.0), clicks)
}

/// Drags finger 0 in 10px steps every 10ms (1000 px/s) and leaves it down.
fn swipe(app: &mut TestHarness, from: Point, dy: f64) -> Point {
    app.touch(Started, 0, from);
    let steps = (dy.abs() / 10.0) as i32;
    for i in 1..=steps {
        app.advance_time(ms(10));
        app.touch(
            Moved,
            0,
            p(from.x, from.y + f64::from(i) * 10.0 * dy.signum()),
        );
    }
    p(from.x, from.y + dy)
}

#[test]
fn tap_clicks_once_and_leaves_nothing_hovered_or_pressed() {
    let (mut app, clicks) = page();
    let before = app.commands().to_vec();
    app.touch(Started, 0, p(50.0, 50.0));
    assert_eq!(clicks.get(), 0, "not clicked before the finger lifts");
    // A little jitter is still a tap.
    app.touch(Moved, 0, p(53.0, 46.0));
    app.touch(Ended, 0, p(53.0, 46.0));
    assert_eq!(clicks.get(), 1);

    // Same look as a button clicked and left by a mouse (focus may differ from `before`).
    let after = app.commands().to_vec();
    let (mut mouse, _) = page();
    mouse.click_at(p(50.0, 50.0));
    let hovered = mouse.commands().to_vec();
    mouse.move_to(p(50.0, 190.0));
    assert_eq!(after.len(), before.len());
    assert_eq!(format!("{after:?}"), format!("{:?}", mouse.commands()));
    assert_ne!(format!("{after:?}"), format!("{hovered:?}"));
}

#[test]
fn two_quick_taps_count_as_a_double_click() {
    struct Counts(Rc<Cell<u8>>);
    impl View for Counts {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(self, Default::default())
        }
    }
    impl sagui_core::tree::Widget for Counts {
        fn measure(
            &mut self,
            _cx: &mut sagui_core::tree::TreeLayoutCx<'_>,
            _children: &[NodeId],
            constraints: sagui_core::geometry::BoxConstraints,
        ) -> Size {
            constraints.max
        }
        fn paint(
            &self,
            _cx: &mut sagui_core::render::PaintCx<'_>,
            _bounds: Rect,
            _state: sagui_core::tree::NodeFlags,
        ) {
        }
        fn event(
            &mut self,
            _cx: &mut sagui_core::tree::Cx<'_>,
            event: &Event,
            _bounds: Rect,
            _state: sagui_core::tree::NodeFlags,
        ) -> sagui_core::event::Propagation {
            if let Event::PointerDown { click_count, .. } = event {
                self.0.set(*click_count);
            }
            sagui_core::event::Propagation::Stop
        }
    }

    let last = Rc::new(Cell::new(0));
    let mut app = TestHarness::new(Counts(last.clone()));
    app.tap_at(p(50.0, 50.0));
    assert_eq!(last.get(), 1);
    app.advance_time(ms(200));
    app.tap_at(p(60.0, 45.0));
    assert_eq!(last.get(), 2, "fingers are less precise than a mouse");
    app.advance_time(ms(900));
    app.tap_at(p(60.0, 45.0));
    assert_eq!(last.get(), 1, "too late");
}

#[test]
fn content_follows_the_finger_exactly_and_nothing_is_clicked() {
    let (mut app, clicks) = page();
    let top = y_of(&app, "top");
    let end = swipe(&mut app, p(50.0, 90.0), -60.0);
    assert!((y_of(&app, "top") - (top - 60.0)).abs() < 0.01);
    app.touch(Moved, 0, p(50.0, 70.0));
    assert!((y_of(&app, "top") - (top - 20.0)).abs() < 0.01, "and back");
    app.advance_time(ms(200));
    app.touch(Ended, 0, end);
    assert_eq!(clicks.get(), 0);
}

#[test]
fn list_rows_follow_the_finger_and_are_not_selected_by_panning() {
    let selected = RwSignal::new(None::<String>);
    let items = RwSignal::new((0..100).map(|i| format!("row {i}")).collect::<Vec<_>>());
    let mut app = TestHarness::new(list(items, |s| s.clone()).label(|s| s).selected(selected))
        .with_size(200.0, 200.0);
    let y = y_of(&app, "row 4");
    swipe(&mut app, p(50.0, 150.0), -50.0);
    assert!((y_of(&app, "row 4") - (y - 50.0)).abs() < 0.01);
    app.touch(Cancelled, 0, p(50.0, 100.0));
    assert_eq!(selected.get(), None);

    let pos = p(50.0, y_of(&app, "row 4") + 5.0);
    app.tap_at(pos);
    assert_eq!(selected.get().as_deref(), Some("row 4"));
}

#[test]
fn panning_stays_on_the_axis_it_started_on() {
    // A sideways-only scroller inside a page must not swallow a wobbly vertical pan.
    let inner = scroll_viewer(label("wide").frame_size(900.0, 100.0)).frame_size(180.0, 100.0);
    let view = scroll_viewer(vstack((inner, label("below").frame_size(180.0, 1900.0))));
    let mut app = TestHarness::new(view).with_size(200.0, 200.0);
    let y = y_of(&app, "below");
    app.touch(Started, 0, p(50.0, 80.0));
    app.touch(Moved, 0, p(46.0, 60.0));
    app.touch(Moved, 0, p(40.0, 40.0));
    assert!((y_of(&app, "below") - (y - 40.0)).abs() < 0.01);
}

#[test]
fn wheel_driven_inputs_do_not_change_while_panning_over_them() {
    let value = RwSignal::new(50.0);
    let view = scroll_viewer(vstack((
        numeric_up_down(value).frame_size(180.0, 40.0),
        label("rest").frame_size(180.0, 1900.0),
    )));
    let mut app = TestHarness::new(view).with_size(200.0, 200.0);
    let y = y_of(&app, "rest");
    swipe(&mut app, p(50.0, 20.0), -10.0);
    assert!(y_of(&app, "rest") < y);
    assert_eq!(value.get(), 50.0);
}

#[test]
fn cancelled_touch_neither_clicks_nor_flings() {
    let (mut app, clicks) = page();
    app.touch(Started, 0, p(50.0, 50.0));
    app.touch(Cancelled, 0, p(50.0, 50.0));
    app.touch(Ended, 0, p(50.0, 50.0));
    assert_eq!(clicks.get(), 0);

    let end = swipe(&mut app, p(50.0, 190.0), -100.0);
    app.touch(Cancelled, 0, end);
    assert!(!app.is_flinging());

    let (mut fresh, clicks) = page();
    fresh.touch(Started, 0, p(50.0, 50.0));
    fresh.touch(Cancelled, 0, p(50.0, 50.0));
    fresh.tap_at(p(50.0, 50.0));
    assert_eq!(clicks.get(), 1, "the next touch works normally");
}

#[test]
fn other_fingers_are_ignored() {
    let (mut app, clicks) = page();
    app.touch(Started, 7, p(50.0, 50.0));
    app.touch(Started, 8, p(50.0, 150.0));
    app.touch(Moved, 8, p(50.0, 20.0));
    app.touch(Ended, 8, p(50.0, 20.0));
    assert_eq!(clicks.get(), 0);
    app.touch(Ended, 7, p(50.0, 50.0));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn momentum_continues_decays_and_goes_idle() {
    let (mut app, _) = page();
    let end = swipe(&mut app, p(50.0, 190.0), -100.0);
    let released = y_of(&app, "middle");
    app.touch(Ended, 0, end);
    assert!(app.is_flinging());

    let mut last = released;
    let mut step = f64::INFINITY;
    let mut frames = 0;
    while app.is_flinging() {
        app.advance_time(ms(16));
        let y = y_of(&app, "middle");
        assert!(last - y < step + 0.01, "slows down");
        (step, last, frames) = (last - y, y, frames + 1);
        assert!(frames < 200, "must go idle");
    }
    // 1000 px/s with a 0.325s time constant travels a little over 300px.
    let travel = released - last;
    assert!((250.0..340.0).contains(&travel), "travelled {travel}");
    app.advance_time(ms(500));
    assert_eq!(y_of(&app, "middle"), last);
}

#[test]
fn momentum_survives_redraws_in_quick_succession() {
    let (mut app, _) = page();
    let end = swipe(&mut app, p(50.0, 190.0), -100.0);
    let released = y_of(&app, "middle");
    app.touch(Ended, 0, end);
    while app.is_flinging() {
        app.advance_time(ms(16));
        // Too short to move anything, which must not be mistaken for the edge.
        app.advance_time(Duration::from_nanos(500));
    }
    let travel = released - y_of(&app, "middle");
    assert!((250.0..340.0).contains(&travel), "travelled {travel}");
}

#[test]
fn momentum_ends_at_the_edge_and_needs_a_moving_finger() {
    // Flinging down at the very top: nothing to scroll, so no frames are wasted.
    let (mut app, _) = page();
    let end = swipe(&mut app, p(50.0, 50.0), 100.0);
    app.touch(Ended, 0, end);
    app.advance_time(ms(16));
    assert!(!app.is_flinging());

    // A finger that rests before lifting leaves the content where it is.
    let end = swipe(&mut app, p(50.0, 190.0), -100.0);
    app.advance_time(ms(120));
    app.touch(Ended, 0, end);
    assert!(!app.is_flinging());
}

#[test]
fn a_new_touch_stops_momentum_without_clicking() {
    let clicks = Rc::new(Cell::new(0));
    let counter = clicks.clone();
    let view = scroll_viewer(
        button("huge")
            .on_click(move || counter.set(counter.get() + 1))
            .frame_size(180.0, 3000.0),
    );
    let mut app = TestHarness::new(view).with_size(200.0, 200.0);
    let end = swipe(&mut app, p(50.0, 190.0), -100.0);
    app.touch(Ended, 0, end);
    app.advance_time(ms(16));
    app.tap_at(p(50.0, 100.0));
    assert!(!app.is_flinging());
    assert_eq!(clicks.get(), 0);
    app.advance_time(ms(16));
    app.tap_at(p(50.0, 100.0));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn slider_takes_sideways_drags_and_lets_vertical_ones_scroll() {
    let value = RwSignal::new(0.0);
    let view = scroll_viewer(vstack((
        slider(value, 0.0, 100.0).frame_size(180.0, 40.0),
        label("rest").frame_size(180.0, 1900.0),
    )));
    let mut app = TestHarness::new(view).with_size(200.0, 200.0);
    let y = y_of(&app, "rest");

    app.touch(Started, 0, p(90.0, 20.0));
    app.touch(Moved, 0, p(92.0, 5.0));
    app.touch(Moved, 0, p(92.0, 10.0));
    assert!(y_of(&app, "rest") < y);
    assert_eq!(value.get(), 0.0);
    app.touch(Moved, 0, p(92.0, 20.0));
    app.touch(Cancelled, 0, p(92.0, 20.0));
    assert_eq!(y_of(&app, "rest"), y);

    app.touch(Started, 0, p(20.0, 20.0));
    app.touch(Moved, 0, p(90.0, 22.0));
    assert!((value.get() - 50.0).abs() < 5.0, "{}", value.get());
    app.touch(Moved, 0, p(179.0, 60.0));
    assert_eq!(value.get(), 100.0, "stays captured outside its bounds");
    app.touch(Ended, 0, p(179.0, 60.0));
    assert_eq!(y_of(&app, "rest"), y, "dragging the slider does not scroll");
    assert!(!app.is_flinging());
}

#[test]
fn splitter_bar_and_scrollbar_thumb_can_be_dragged() {
    let ratio = RwSignal::new(0.5);
    let mut app =
        TestHarness::new(hsplitter(ratio, label("L"), label("R"))).with_size(300.0, 100.0);
    app.touch(Started, 0, p(147.0, 50.0));
    app.touch(Moved, 0, p(200.0, 50.0));
    assert!(ratio.get() > 0.6);
    let moved = ratio.get();
    app.touch(Cancelled, 0, p(200.0, 50.0));
    app.move_to(p(100.0, 50.0));
    assert_eq!(ratio.get(), moved, "cancel ends the drag");

    // The thumb moves with the finger, so the content moves the other way, and faster.
    let (mut app, _) = page();
    let y = y_of(&app, "middle");
    app.touch(Started, 0, p(195.0, 10.0));
    app.touch(Moved, 0, p(195.0, 30.0));
    assert!(y_of(&app, "middle") < y - 100.0);
    let dragged = y_of(&app, "middle");
    app.touch(Cancelled, 0, p(195.0, 30.0));
    app.move_to(p(195.0, 90.0));
    assert_eq!(y_of(&app, "middle"), dragged, "cancel releases the thumb");

    // Elsewhere on the track the content pans as usual.
    app.touch(Started, 0, p(195.0, 150.0));
    app.touch(Moved, 0, p(195.0, 160.0));
    assert!((y_of(&app, "middle") - (dragged + 10.0)).abs() < 0.01);
}

/// What a browser is told when a finger comes down, before it has moved.
#[cfg(debug_assertions)]
#[test]
fn a_host_learns_which_ways_a_finger_would_be_used() {
    let [right, down, left, up] = [0u8, 2, 4, 6].map(|bit| 1 << bit);
    let (mut app, _) = page();
    let at = p(50.0, 150.0);
    let ways = |app: &TestHarness| app.tree.finger_directions(at) & (right | down | left | up);
    // At its start the content only moves up, with the finger.
    assert_eq!(ways(&app), up);
    app.wheel_at(at, 0.0, -1.0);
    app.pump_frame();
    assert_eq!(ways(&app), up | down);
    app.wheel_at(at, 0.0, -5000.0);
    app.pump_frame();
    assert_eq!(ways(&app), down);

    let value = signal(50.0);
    let app = TestHarness::new(slider(value, 0.0, 100.0).width(200.0)).with_size(200.0, 40.0);
    let y = 20.0;
    let beside = app.tree.finger_directions(p(20.0, y));
    assert_eq!(beside & (right | down | left | up), right | left);
    assert_eq!(beside, !(down | up), "slanted ones slide too");
    assert_eq!(
        app.tree.finger_directions(p(100.0, y)),
        0xff,
        "on the thumb"
    );
}

#[test]
fn a_slider_keeps_a_slanted_finger_and_any_on_its_thumb() {
    let drag = |from: Point, by: (f64, f64)| {
        let value = signal(50.0);
        let page = scroll_viewer(vstack((
            slider(value, 0.0, 100.0).width(200.0),
            label("more").frame_size(180.0, 1900.0),
        )));
        let mut app = TestHarness::new(page).with_size(200.0, 200.0);
        app.touch(Started, 0, from);
        for step in 1..=5 {
            let part = f64::from(step) / 5.0;
            app.touch(Moved, 0, p(from.x + by.0 * part, from.y + by.1 * part));
        }
        app.touch(Ended, 0, p(from.x + by.0, from.y + by.1));
        value.get()
    };
    let y = 16.0;
    assert_ne!(drag(p(40.0, y), (30.0, 40.0)), 50.0, "slanted");
    assert_eq!(
        drag(p(40.0, y), (5.0, 60.0)),
        50.0,
        "down, beside the thumb"
    );
    assert_ne!(drag(p(100.0, y), (25.0, 60.0)), 50.0, "on the thumb");
}

/// A browser may not draw between the touch and the first movement.
#[test]
fn a_hold_counts_from_the_touch_and_not_from_the_next_frame() {
    let dropped = Rc::new(Cell::new(0));
    let seen = dropped.clone();
    let view = vstack((
        label("card").frame_size(200.0, 40.0).draggable(|| 1u32),
        label("place")
            .frame_size(200.0, 100.0)
            .on_drop(move |n: u32, _| seen.set(seen.get() + n)),
    ));
    let mut app = TestHarness::new(view)
        .with_size(200.0, 200.0)
        .with_touch_screen();
    let mut drag = |hold: u64| {
        app.touch(Started, 0, p(50.0, 20.0));
        app.clock.advance(ms(hold));
        app.touch(Moved, 0, p(50.0, 60.0));
        app.touch(Moved, 0, p(50.0, 90.0));
        app.touch(Ended, 0, p(50.0, 90.0));
        app.advance_time(ms(1000));
        dropped.get()
    };
    assert_eq!(drag(490), 0, "too short");
    assert_eq!(drag(510), 1);
}
