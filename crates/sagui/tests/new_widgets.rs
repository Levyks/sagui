//! `info_bar`, `details`, `status_dot`, `metric_card` and `master_detail`.
#![cfg(feature = "headless")]

use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn an_info_bar_is_announced_and_only_an_error_is_urgent() {
    let tone = signal(BadgeTone::Warning);
    let mut ui = TestApp::new(col![
        info_bar("Nothing was read today.")
            .title("Out of date")
            .tone(tone),
    ]);
    ui.by_role(Role::Status)
        .name("Out of date. Nothing was read today.")
        .expect_visible();
    ui.by_role(Role::Alert).expect_count(0);
    tone.set(BadgeTone::Danger);
    ui.pump_frame();
    ui.by_role(Role::Alert).expect_count(1);
    ui.expect_no_overflow();
    ui.assert_accessible();
}

#[test]
fn closing_by_keyboard_moves_the_focus_on() {
    let closed = signal(false);
    let mut ui = TestApp::new(col![
        show(
            move || !closed.get(),
            info_bar("Saved").on_close(move || closed.set(true)),
        ),
        button("Next"),
    ]);
    ui.press_key(Key::Tab, Default::default());
    ui.button("Close").expect_focused();
    ui.press_key(Key::Enter, Default::default());
    ui.pump_frame();
    assert!(closed.get());
    ui.button("Next").expect_focused();
}

#[test]
fn actions_go_under_the_message_in_a_narrow_place() {
    for (width, under) in [(900.0, false), (260.0, true)] {
        let mut ui = TestApp::builder().size(width as u32, 400).mount(|| {
            col![
                info_bar("The meter has not answered since yesterday evening.")
                    .action(button("Read now"))
                    .on_close(|| {}),
            ]
        });
        let message = ui.by_role(Role::Status).bounds();
        let action = ui.button("Read now").bounds();
        assert_eq!(action.y0 >= message.y1, under, "at {width}");
        assert!(action.x1 <= width);
        ui.expect_no_overflow();
    }
}

#[test]
fn a_status_dot_pulses_only_while_asked_and_holds_still_with_reduced_motion() {
    for reduced in [false, true] {
        let busy = signal(false);
        let mut ui = TestApp::builder()
            .reduced_motion(reduced)
            .mount(move || col![status_dot("Reading").success().pulse(busy)]);
        ui.by_role(Role::Image).name("Reading").expect_visible();
        assert!(!ui.is_animating(), "no frames without a pulse");
        busy.set(true);
        ui.pump_frame();
        assert_eq!(ui.is_animating(), !reduced);
        busy.set(false);
        ui.advance_time(Duration::from_millis(20));
        assert!(!ui.is_animating());
    }
}

#[test]
fn a_hidden_status_dot_costs_no_frames() {
    let shown = signal(true);
    let mut ui = TestApp::builder()
        .reduced_motion(false)
        .mount(move || col![show(shown, status_dot("Reading").pulse(true))]);
    assert!(ui.is_animating());
    shown.set(false);
    ui.advance_time(Duration::from_millis(20));
    ui.advance_time(Duration::from_millis(20));
    assert!(!ui.is_animating());
}

#[test]
fn a_metric_card_with_a_click_is_a_button() {
    let online = signal(1111);
    let clicks = Rc::new(Cell::new(0));
    let counted = clicks.clone();
    let mut ui = TestApp::new(row![
        metric_card("Online", move || online.get().to_string())
            .line("of 9000")
            .on_click(move || counted.set(counted.get() + 1)),
    ]);
    let mut card = ui.button("Online: 1111, of 9000");
    let before = card.bounds();
    card.click();
    ui.press_key(Key::Enter, Default::default());
    ui.press_key(Key::Space, Default::default());
    assert_eq!(clicks.get(), 3);
    online.set(8888);
    ui.pump_frame();
    let after = ui.button("Online: 8888, of 9000").bounds();
    assert_eq!(before, after, "other digits, same size");
    ui.assert_accessible();
}

#[test]
fn a_metric_card_without_a_click_is_not_and_shows_its_chart() {
    let mut ui = TestApp::new(col![
        metric_card("Load", "12 kW").chart(text("chart").height(40.0)),
    ]);
    ui.by_role(Role::Group).name("Load: 12 kW").expect_visible();
    ui.by_role(Role::Button).expect_count(0);
    ui.by_text("chart").expect_visible();
    ui.expect_no_overflow();
}

#[test]
fn details_name_their_values_and_copy_them() {
    let address = signal("10.0.0.1".to_owned());
    let mut ui = TestApp::new(col![
        details()
            .item(detail("Serial number", "HX-10421").copyable())
            .item(detail_view("State", badge("Online").success()))
            .section("Network")
            .item(detail("Address", move || address.get()).monospace())
            .lines(),
    ]);
    ui.input("Serial number").expect_value("HX-10421");
    ui.input("Address").expect_value("10.0.0.1");
    ui.by_role(Role::Group).name("State").expect_visible();
    ui.by_role(Role::Heading).name("Network").expect_visible();
    address.set("10.0.0.2".to_owned());
    ui.pump_frame();
    ui.input("Address").expect_value("10.0.0.2");

    // The names share a column, and the values start where it ends.
    let serial = ui.input("Serial number").bounds();
    let address_box = ui.input("Address").bounds();
    assert_eq!(serial.x0, address_box.x0);

    // Tab reaches the value, then its button.
    ui.press_key(Key::Tab, Default::default());
    ui.input("Serial number").expect_focused();
    ui.press_key(Key::Tab, Default::default());
    ui.button("Copy: Serial number").expect_focused();
    ui.press_key(Key::Enter, Default::default());
    assert_eq!(ui.clipboard_text().as_deref(), Some("HX-10421"));
    ui.expect_no_overflow();
    ui.assert_accessible();
}

#[test]
fn a_value_is_selected_with_the_pointer_and_the_keyboard() {
    let mut ui = TestApp::new(col![details().item(detail("Serial", "HX-10421"))]);
    ui.input("Serial").click();
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    assert_eq!(ui.clipboard_text().as_deref(), Some("HX-10421"));
    ui.type_text("x");
    ui.input("Serial").expect_value("HX-10421");
}

#[test]
fn details_stack_names_over_values_in_a_narrow_place() {
    let stacked = |width: u32| {
        let mut ui = TestApp::builder()
            .size(width, 500)
            .mount(|| col![details().item(detail("Serial number", "HX-10421").copyable())]);
        ui.expect_no_overflow();
        ui.input("Serial number").bounds().x0
    };
    assert!(stacked(800) > 60.0);
    assert!(stacked(240) <= 0.0);
}

fn devices(
    width: u32,
    chosen: RwSignal<bool>,
    stored: RwSignal<f64>,
    outer: Rc<Cell<Option<Pages>>>,
) -> TestApp {
    TestApp::builder().size(width, 500).mount(move || {
        let pages = Pages::new();
        pages.push("Outer", move || {
            master_detail(
                chosen,
                col![button("Meter 1").on_click(move || chosen.set(true))],
                col![button("Read")],
            )
            .empty(text("Choose a meter"))
            .list_width(stored)
        });
        outer.set(Some(pages));
        page_stack(pages, text("home"))
    })
}

#[test]
fn wide_shows_both_sides_and_the_divider_stores_the_width() {
    let (chosen, stored) = (signal(false), signal(300.0));
    let mut ui = devices(900, chosen, stored, Rc::default());
    ui.button("Meter 1").expect_visible();
    ui.by_text("Choose a meter").expect_visible();
    ui.button("Read").expect_count(0);
    ui.button("Meter 1").click();
    ui.button("Meter 1").expect_visible();
    ui.button("Read").expect_visible();

    let divider = ui.by_role(Role::Splitter).center();
    ui.drag(divider, Point::new(divider.x + 40.0, divider.y));
    assert_eq!(stored.get(), 340.0);
    // A drag leaves the focus where it was; Tab reaches the divider.
    ui.press_key(Key::Tab, Default::default());
    ui.press_key(Key::Tab, Default::default());
    ui.by_role(Role::Splitter).expect_focused();
    ui.press_key(Key::Left, Default::default());
    assert_eq!(stored.get(), 324.0);
    let divider = ui.by_role(Role::Splitter).center();
    ui.drag(divider, Point::new(0.0, divider.y));
    assert_eq!(stored.get(), 220.0, "no narrower than the list may be");
    ui.expect_no_overflow();
}

#[test]
fn narrow_shows_one_side_and_back_returns_once() {
    let (chosen, stored) = (signal(false), signal(300.0));
    let outer = Rc::new(Cell::new(None::<Pages>));
    let depth = |outer: &Rc<Cell<Option<Pages>>>| outer.get().map_or(0, Pages::depth);
    let mut ui = devices(400, chosen, stored, outer.clone());
    ui.by_text("Choose a meter").expect_count(0);
    ui.by_role(Role::Splitter).expect_count(0);

    for way in 0..4 {
        ui.button("Meter 1").click();
        ui.button("Meter 1").expect_count(0);
        ui.button("Read").expect_visible();
        match way {
            0 => {
                // The page's own arrow comes first, the list's way back after it.
                let arrows: Vec<_> = ui
                    .semantics()
                    .into_iter()
                    .filter(|node| node.name() == "Back")
                    .collect();
                ui.click_at(arrows.last().unwrap().bounds.center());
            }
            1 => ui.press_key(Key::Left, Modifiers::ALT),
            2 => assert!(ui.go_back()),
            _ => {
                let pos = ui.button("Read").center();
                let back = sagui::core::event::MouseButton::Back;
                ui.move_to(pos);
                ui.dispatch(sagui::core::event::Event::PointerDown {
                    pos,
                    button: back,
                    click_count: 1,
                    modifiers: Modifiers::empty(),
                });
                ui.dispatch(sagui::core::event::Event::PointerUp {
                    pos,
                    button: back,
                    modifiers: Modifiers::empty(),
                });
            }
        }
        ui.pump_frame();
        assert!(!chosen.get(), "way {way}");
        assert_eq!(depth(&outer), 1, "the page outside stayed, way {way}");
        ui.button("Meter 1").expect_visible();
    }
    // With nothing chosen, Back is for what is outside.
    assert!(ui.go_back());
    assert_eq!(depth(&outer), 0);
}

#[test]
fn narrow_focus_goes_into_the_details_and_back() {
    let (chosen, stored) = (signal(false), signal(300.0));
    let mut ui = devices(400, chosen, stored, Rc::default());
    // The arrow of the page outside, then the list.
    ui.press_key(Key::Tab, Default::default());
    ui.press_key(Key::Tab, Default::default());
    ui.button("Meter 1").expect_focused();
    ui.press_key(Key::Enter, Default::default());
    ui.pump_frame();
    ui.button("Read").expect_focused();
    ui.press_key(Key::Left, Modifiers::ALT);
    ui.pump_frame();
    ui.button("Meter 1").expect_focused();
}
