//! A press belongs to what was pressed: layout that changes while the button is
//! held does not take the click away from a pointer that stayed where it was.
#![cfg(feature = "headless")]

use sagui::core::touch::TouchPhase;
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::time::Duration;

fn app<V: View>(view: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(600, 500).mount(view)
}

/// What shifts things about under a resting pointer.
#[derive(Clone, Copy)]
struct Push(Signal<u32>);

impl Push {
    fn new() -> Self {
        Push(signal(0))
    }

    /// Rows above the widget under test, as many as `push` was given.
    fn rows(self) -> impl View {
        let count = self.0;
        text(move || "pushed down\n".repeat(count.get() as usize))
    }
}

/// Presses the middle of `text`, moves everything below down, and releases there.
fn press_push_release(ui: &mut TestApp, push: Push, text: &str) {
    let at = ui.by_text(text).bounds().center();
    ui.press_at(at);
    push.0.set(3);
    ui.pump_frame();
    assert!(
        !ui.by_text(text).bounds().contains(at),
        "{text:?} did not move"
    );
    ui.release_at(at);
}

fn counter() -> (Signal<u32>, impl Fn() + Clone + 'static) {
    let count = signal(0);
    (count, move || count.update(|n| *n += 1))
}

#[test]
fn a_submit_button_under_a_field_that_loses_the_focus() {
    let (clicked, click) = counter();
    let mut ui = TestApp::builder().size(400, 300).mount(move || {
        form![
            text_input(signal(String::new())).label("Email").required(),
            button("Next").on_click(click.clone()),
        ]
        .padding(20)
    });
    ui.input("Email").click();
    let before = ui.button("Next").bounds();
    let at = before.center();
    ui.press_at(at);
    assert_ne!(ui.button("Next").bounds(), before, "the error appeared");
    ui.release_at(at);
    assert_eq!(clicked.get(), 1);
}

#[test]
fn buttons_and_toggles() {
    let push = Push::new();
    let (clicked, click) = counter();
    let checked = signal(false);
    let on = signal(false);
    let pick = signal(1);
    let held = signal(false);
    let mut ui = app(move || {
        col![
            push.rows(),
            button("Press").on_click(click.clone()),
            checkbox("Check", checked),
            toggle_switch("Switch", on),
            radio_button("Two", 2, pick),
            toggle_button("Hold", held),
        ]
    });
    for name in ["Press", "Check", "Switch", "Two", "Hold"] {
        push.0.set(0);
        ui.pump_frame();
        press_push_release(&mut ui, push, name);
    }
    assert_eq!(
        (
            clicked.get(),
            checked.get(),
            on.get(),
            pick.get(),
            held.get()
        ),
        (1, true, true, 2, true)
    );
}

#[test]
fn drop_down_split_and_repeat_buttons_and_menu_items() {
    let push = Push::new();
    let (picked, pick) = counter();
    let (repeats, repeat) = counter();
    let mut ui = app(move || {
        let items = vec![MenuItem::action("Item", move |_| pick())];
        col![
            push.rows(),
            drop_down_button("Drop", items),
            repeat_button("Again").on_click(repeat.clone()),
        ]
    });
    press_push_release(&mut ui, push, "Drop");
    assert!(ui.drawn_texts().contains(&"Item"), "the menu opened");
    let at = ui.by_text("Item").bounds().center();
    ui.press_at(at);
    ui.release_at(at);
    assert_eq!(picked.get(), 1);

    push.0.set(0);
    ui.pump_frame();
    let at = ui.by_text("Again").bounds().center();
    ui.press_at(at);
    push.0.set(3);
    ui.pump_frame();
    // A hand is never quite still.
    ui.move_to(Point::new(at.x + 1.0, at.y));
    let before = repeats.get();
    for _ in 0..10 {
        ui.advance_time(Duration::from_millis(100));
    }
    assert!(repeats.get() > before + 2, "it stopped repeating");
    ui.release_at(at);
}

#[cfg(feature = "pixels")]
#[test]
fn the_pressed_look_stays_while_held() {
    let push = Push::new();
    let mut ui = TestApp::builder()
        .size(300, 200)
        .pixels()
        .mount(move || col![push.rows(), button("Press")]);
    let at = ui.button("Press").bounds().center();
    let fill = |ui: &mut TestApp| {
        let b = ui.button("Press").bounds();
        ui.pixmap().pixel(b.x0 as u32 + 8, b.center().y as u32)
    };
    ui.press_at(at);
    let pressed = fill(&mut ui);
    push.0.set(3);
    ui.pump_frame();
    ui.move_to(Point::new(at.x + 1.0, at.y));
    assert_eq!(fill(&mut ui), pressed);
}

#[test]
fn a_tab_closed_with_the_middle_button() {
    use sagui::core::event::{Event, MouseButton};
    let push = Push::new();
    let closed = signal(None);
    let mut ui = app(move || {
        let tabs = vec![tab_item("One", label("1")), tab_item("Two", label("2"))];
        col![
            push.rows(),
            tab_control(signal(0), tabs)
                .closable(true)
                .on_close(move |i| closed.set(Some(i)))
                .frame_height(120.0)
        ]
    });
    let at = ui.by_text("Two").bounds().center();
    ui.move_to(at);
    ui.dispatch(Event::PointerDown {
        pos: at,
        button: MouseButton::Middle,
        click_count: 1,
        modifiers: Modifiers::empty(),
    });
    push.0.set(3);
    ui.pump_frame();
    ui.dispatch(Event::PointerUp {
        pos: at,
        button: MouseButton::Middle,
        modifiers: Modifiers::empty(),
    });
    assert_eq!(closed.get(), Some(1));
}

#[test]
fn a_tap_and_a_long_press_go_to_what_the_finger_came_down_on() {
    let push = Push::new();
    let (clicked, click) = counter();
    let mut ui = app(move || col![push.rows(), button("Press").on_click(click.clone())]);
    let at = ui.button("Press").bounds().center();
    ui.touch(TouchPhase::Started, 0, at);
    push.0.set(3);
    ui.pump_frame();
    ui.touch(TouchPhase::Ended, 0, at);
    assert_eq!(clicked.get(), 1);
}

#[test]
fn a_pointer_that_moved_is_taken_where_it_is() {
    let push = Push::new();
    let (clicked, click) = counter();
    let mut ui = app(move || col![push.rows(), button("Press").on_click(click.clone())]);
    let at = ui.button("Press").bounds().center();
    ui.press_at(at);
    push.0.set(3);
    ui.pump_frame();
    // Away and back: it has moved, and no button is under it now.
    ui.move_to(Point::new(at.x + 20.0, at.y));
    ui.move_to(at);
    ui.release_at(at);
    assert_eq!(clicked.get(), 0);
}

#[test]
fn a_button_that_went_or_was_disabled_is_not_clicked() {
    let (clicked, click) = counter();
    let gone = signal(false);
    let off = signal(false);
    let mut ui = app(move || {
        let click_2 = click.clone();
        col![
            show(move || !gone.get(), button("Gone").on_click(click.clone())),
            button("Off")
                .enabled(move || !off.get())
                .on_click(click_2.clone()),
        ]
    });
    for (name, change) in [("Off", off), ("Gone", gone)] {
        let at = ui.button(name).bounds().center();
        ui.press_at(at);
        change.set(true);
        ui.pump_frame();
        ui.release_at(at);
    }
    assert_eq!(clicked.get(), 0);
}

#[test]
fn a_wheel_while_held_does_not_click_what_scrolled_away() {
    let (clicked, click) = counter();
    let mut ui = app(move || {
        let click = click.clone();
        let many: Vec<_> = (0..40)
            .map(|n| {
                let click = click.clone();
                button(format!("Row {n}")).on_click(click.clone()).boxed()
            })
            .collect();
        scroll_viewer(vstack(many))
    });
    let at = ui.button("Row 3").bounds().center();
    ui.press_at(at);
    ui.wheel_at(at, 0.0, -120.0);
    ui.release_at(at);
    assert_eq!(clicked.get(), 0);
}

/// Any change of layout while held: rows above, width, padding.
#[test]
fn random_layout_changes_between_press_and_release() {
    let above = Push::new();
    let width = signal(120.0);
    let (clicked, click) = counter();
    let checked = signal(false);
    let mut ui = app(move || {
        col![
            above.rows(),
            button("Press")
                .width(move || width.get())
                .on_click(click.clone()),
            checkbox("Check", checked),
        ]
    });
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for round in 0..300 {
        above.0.set(random(4) as u32);
        width.set(60.0 + random(300) as f64);
        ui.pump_frame();
        let name = ["Press", "Check"][random(2) as usize];
        let bounds = ui.by_text(name).bounds();
        let at = Point::new(
            bounds.x0 + 1.0 + random(bounds.width() as u64 - 2) as f64,
            bounds.y0 + 1.0 + random(bounds.height() as u64 - 2) as f64,
        );
        let before = (clicked.get(), checked.get());
        ui.press_at(at);
        above.0.set(random(6) as u32);
        width.set(20.0 + random(400) as f64);
        ui.pump_frame();
        let to = Point::new(at.x + random(3) as f64 - 1.0, at.y + random(3) as f64 - 1.0);
        ui.move_to(to);
        ui.release_at(to);
        let after = (clicked.get(), checked.get());
        let expected = if name == "Press" {
            (before.0 + 1, before.1)
        } else {
            (before.0, !before.1)
        };
        assert_eq!(after, expected, "round {round}: {name} at {at:?}");
    }
}

/// A list that can be reordered chooses on release, and drags.
fn names(
    push: Push,
    order: Signal<Vec<&'static str>>,
    chosen: Signal<Vec<&'static str>>,
) -> TestApp {
    app(move || {
        col![
            push.rows(),
            list(order, |s: &&'static str| *s)
                .label(|s: &&'static str| *s)
                .selected_many(chosen)
                .on_reorder(move |moved: Reorder<&'static str>| {
                    order.update(|rows| {
                        moved.apply(rows, |s| *s);
                    });
                })
                .height(200.0),
        ]
    })
}

#[test]
fn a_row_of_a_list_is_the_one_pressed() {
    let (push, order, chosen) = (
        Push::new(),
        signal(vec!["Ada", "Bob", "Cyd"]),
        signal(vec![]),
    );
    let mut ui = names(push, order, chosen);
    press_push_release(&mut ui, push, "Bob");
    assert_eq!(chosen.get(), ["Bob"]);
}

#[test]
fn a_drag_that_starts_after_the_layout_moved_carries_the_pressed_row() {
    let (push, order, chosen) = (
        Push::new(),
        signal(vec!["Ada", "Bob", "Cyd"]),
        signal(vec![]),
    );
    let mut ui = names(push, order, chosen);
    let at = ui.by_text("Ada").bounds().center();
    ui.press_at(at);
    push.0.set(1);
    ui.pump_frame();
    let below = ui.by_text("Cyd").bounds().center();
    ui.move_to(Point::new(below.x, below.y + 6.0));
    ui.release_at(Point::new(below.x, below.y + 6.0));
    assert_eq!(order.get(), ["Bob", "Cyd", "Ada"]);
}

#[test]
fn a_long_press_picks_up_what_the_finger_came_down_on() {
    let (push, order, chosen) = (
        Push::new(),
        signal(vec!["Ada", "Bob", "Cyd"]),
        signal(vec![]),
    );
    let mut ui = names(push, order, chosen);
    let at = ui.by_text("Bob").bounds().center();
    ui.touch(TouchPhase::Started, 0, at);
    push.0.set(2);
    ui.pump_frame();
    ui.advance_time(Duration::from_millis(600));
    assert!(ui.is_dragging(), "nothing was picked up");
    let below = ui.by_text("Cyd").bounds().center();
    ui.touch(TouchPhase::Moved, 0, Point::new(below.x, below.y + 6.0));
    ui.touch(TouchPhase::Ended, 0, Point::new(below.x, below.y + 6.0));
    assert_eq!(order.get(), ["Ada", "Cyd", "Bob"]);
}
