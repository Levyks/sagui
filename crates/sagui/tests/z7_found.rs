//! What an application of several screens lacked.
#![cfg(all(feature = "headless", feature = "locale-pt-br"))]

use sagui::headless::{Role, TestApp};
use sagui::localization::packs;
use sagui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const NONE: Modifiers = Modifiers::empty();

fn cell_of(build: fn() -> AnyView, wrap: bool) -> TestApp {
    TestApp::builder().size(420, 400).mount(move || {
        let view = Column::view("Type", move |_: Row<u32>| build()).flex(1.0);
        table([1_u32], |n| *n)
            .columns([
                Column::computed("Time", |_: &u32| "+0 ms".into()).width(300.0),
                if wrap { view.wrap() } else { view },
            ])
            .row_height(44.0)
            .accessible_label("Frames")
    })
}

#[test]
fn a_row_in_a_cell_cuts_its_texts_and_leaves_the_badge_whole() {
    let build = || {
        row![
            badge("data x3"),
            text("A very long type name that has no room")
        ]
        .gap(8)
        .boxed()
    };
    let ui = cell_of(build, false);
    ui.expect_no_overflow();
    let nested = cell_of(
        || {
            col![
                row![
                    badge("data x3"),
                    text("A very long type name that has no room")
                ],
                text("short"),
            ]
            .boxed()
        },
        false,
    );
    nested.expect_no_overflow();
}

#[test]
fn a_wrapping_view_column_grows_its_rows() {
    let ui = cell_of(
        || {
            col![
                badge("data"),
                text("One two three four five six seven eight nine ten").wrap()
            ]
            .boxed()
        },
        true,
    );
    ui.expect_no_overflow();
}

#[test]
fn an_interval_runs_once_for_each_period_and_stops_with_its_scope() {
    let ran = Rc::new(Cell::new(0));
    let on = signal(true);
    let count = ran.clone();
    let mut ui = TestApp::new(col![dyn_view(
        move || on.get(),
        move |&on| {
            if on {
                let count = count.clone();
                interval(Duration::from_secs(1), move || count.set(count.get() + 1));
            }
            col![].boxed()
        }
    )]);
    ui.pump_frame();
    ui.advance_time(Duration::from_millis(900));
    assert_eq!(ran.get(), 0);
    ui.advance_time(Duration::from_millis(200));
    assert_eq!(ran.get(), 1);
    // A late tick runs it once, not once for every period missed.
    ui.advance_time(Duration::from_secs(10));
    assert_eq!(ran.get(), 2);
    ui.set_window_hidden(true);
    ui.advance_time(Duration::from_secs(10));
    assert_eq!(ran.get(), 2);
    ui.set_window_hidden(false);
    ui.pump_frame();
    ui.advance_time(Duration::from_millis(1));
    assert_eq!(ran.get(), 3);
    on.set(false);
    ui.pump_frame();
    ui.advance_time(Duration::from_secs(5));
    assert_eq!(ran.get(), 3);
}

#[test]
fn numbers_have_their_thousands_apart() {
    let english = packs::english();
    let f = english.formats();
    assert_eq!(f.integer(0), "0");
    assert_eq!(f.integer(1000), "1,000");
    assert_eq!(f.integer(-1_234_567), "-1,234,567");
    assert_eq!(f.number(-0.001, 2), "0.00");
    assert_eq!(f.number(1234.5, 1), "1,234.5");
    #[cfg(feature = "locale-pt-br")]
    assert_eq!(
        packs::brazilian_portuguese().formats().number(1234.5, 2),
        "1.234,50"
    );
}

#[derive(Clone)]
struct Item {
    name: &'static str,
    size: u32,
}

fn items() -> Vec<Item> {
    vec![Item { name: "a", size: 2 }, Item { name: "b", size: 1 }]
}

#[test]
fn narrow_tables_leave_columns_out_and_keep_the_sort() {
    let state = table_state();
    let mut ui = TestApp::builder().size(800, 300).mount(move || {
        table(items(), |i: &Item| i.name)
            .columns([
                Column::text("Name", |i: &Item| i.name).hide_below(100),
                Column::number("Size", |i: &Item| i.size).hide_below(500),
            ])
            .state(state)
            .configurable_columns()
            .accessible_label("Files")
    });
    state.set_sort(vec![Sort::new("Size")]);
    ui.pump_frame();
    ui.by_role(Role::ColumnHeader).name("Size").expect_count(1);
    ui.resize(400, 300);
    ui.pump_frame();
    ui.by_role(Role::ColumnHeader).name("Size").expect_count(0);
    // Still sorted by what is not there.
    let a = ui.by_role(Role::Row).name("a").bounds();
    let b = ui.by_role(Role::Row).name("b").bounds();
    assert!(b.y0 < a.y0);
    // Neither copied nor reached.
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Home, NONE);
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    assert!(!ui.clipboard_text().unwrap_or_default().contains('1'));
    ui.resize(800, 300);
    ui.pump_frame();
    ui.by_role(Role::ColumnHeader).name("Size").expect_count(1);
    // One column of data always shows.
    ui.resize(90, 300);
    ui.pump_frame();
    ui.by_role(Role::ColumnHeader).name("Name").expect_count(1);
    ui.by_role(Role::ColumnHeader).name("Size").expect_count(0);
}

#[test]
fn a_list_can_activate_with_one_click() {
    let opened: Rc<RefCell<Vec<u32>>> = Rc::default();
    let log = opened.clone();
    let chosen = signal(None::<u32>);
    let mut ui = TestApp::new(
        list([1_u32, 2], |n| *n)
            .format_label(u32::to_string)
            .selected(chosen)
            .on_activate(move |n| log.borrow_mut().push(*n))
            .activate_on_click()
            .accessible_label("Numbers"),
    );
    let second = ui.by_role(Role::ListBoxOption).name("2").bounds().center();
    ui.click_at(second);
    assert_eq!((opened.borrow().clone(), chosen.get()), (vec![2], Some(2)));
    ui.click_at_with_modifiers(second, Modifiers::CTRL);
    assert_eq!(*opened.borrow(), [2]);
    // A double click is one activation, and a drag none.
    ui.double_click_at(second);
    assert_eq!(*opened.borrow(), [2, 2]);
    ui.drag(second, Point::new(second.x, second.y + 60.0));
    assert_eq!(*opened.borrow(), [2, 2]);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(opened.borrow().len(), 3);
}

#[test]
fn a_metric_card_puts_the_chart_beside_the_value_when_there_is_room() {
    for (width, beside) in [(400, true), (170, false)] {
        let ui = TestApp::builder().size(width, 300).mount(|| {
            col![
                metric_card("Connections", "184")
                    .line("12 new")
                    .line_tone(BadgeTone::Warning)
                    .chart_beside(button("Chart"))
            ]
            .stretch()
        });
        let mut ui = ui;
        let card = ui
            .by_role(Role::Group)
            .name("Connections: 184, 12 new")
            .bounds();
        let chart = ui.button("Chart").bounds();
        assert_eq!(chart.y0 < card.center().y, beside, "at {width}");
        assert_eq!(chart.x0 > card.center().x, beside, "at {width}");
        ui.expect_no_overflow();
    }
}

#[test]
fn a_toggle_button_takes_an_icon_and_keeps_its_name() {
    let size = |icon: bool| {
        let mut ui = TestApp::new(col![{
            let plain = toggle_button("Live", signal(false));
            if icon {
                plain.icon(sagui::core::render::Icon::from_data(&[]))
            } else {
                plain
            }
        }]);
        ui.button("Live").bounds().width()
    };
    assert!(size(true) > size(false));
}

#[test]
fn a_plain_vec_or_array_is_a_source() {
    let mut ui = TestApp::new(col![
        list(vec!["Ada"], |n| *n)
            .label(|n| n)
            .accessible_label("People")
            .height(80),
        select(["Grace"], |n| *n).accessible_label("Chosen"),
        tree(Vec::<Item>::new(), |i| i.name)
            .label(|i| i.name)
            .accessible_label("Files")
            .height(80),
    ]);
    ui.by_role(Role::ListBoxOption).name("Ada").expect_visible();
    ui.assert_accessible();
}

#[test]
#[should_panic(expected = "unnamed table, list or tree")]
fn a_table_without_a_name_is_reported() {
    let ui = TestApp::new(table([1_u32], |n| *n).columns([Column::number("N", |n: &u32| *n)]));
    ui.assert_accessible();
}

#[test]
#[should_panic(expected = "unnamed table, list or tree")]
fn a_list_without_a_name_is_reported() {
    let ui = TestApp::new(list([1_u32], |n| *n).format_label(u32::to_string));
    ui.assert_accessible();
}

#[test]
fn a_spacer_takes_a_row_to_the_end_side() {
    let mut ui = TestApp::builder()
        .size(500, 200)
        .mount(|| col![row![text("Title"), spacer(), button("Refresh")]].stretch());
    assert!(ui.button("Refresh").bounds().x1 > 490.0);
}
