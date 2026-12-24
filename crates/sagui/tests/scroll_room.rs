//! A scroll view lays its content out beside its bar, not under it.
#![cfg(feature = "headless")]
use sagui::headless::TestApp;
use sagui::prelude::*;

fn app<V: View + 'static>(f: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(300, 100).mount(f)
}

/// Rows 20 DIP tall with text at the right end.
fn rows(count: RwSignal<u32>) -> impl View {
    for_each_keyed(
        move || (0..count.get()).collect::<Vec<_>>(),
        |n| *n,
        |_, n| {
            row![spacer(), text(move || format!("end {}", n.get()))]
                .fill_width()
                .frame_height(20)
        },
    )
    .spacing(0)
}

fn right(ui: &mut TestApp) -> f64 {
    ui.by_text("end 0").bounds().x1
}

/// The room a bar takes in the default theme.
fn gutter() -> f64 {
    let mut ui = app(move || scroll(rows(signal(20))));
    let room = 300. - right(&mut ui);
    assert!(room > 5. && room < 20., "room for the bar: {room}");
    room
}

#[test]
fn content_ends_before_the_bar_and_takes_the_full_width_without_one() {
    let count = signal(2);
    let mut ui = app(move || scroll(rows(count)));
    assert_eq!(right(&mut ui), 300.);
    let gutter = gutter();
    for (rows, expected) in [(20, 300. - gutter), (5, 300.), (6, 300. - gutter)] {
        count.set(rows);
        ui.run_until_idle();
        assert_eq!(right(&mut ui), expected, "{rows} rows");
    }
}

#[test]
fn a_height_that_only_overflows_beside_the_bar_keeps_the_bar_and_settles() {
    // Tiles that fill 300 exactly: one line fits, but beside the bar one wraps.
    let mut ui = app(move || {
        scroll(wrap_panel(
            (0..10)
                .map(|i| text(format!("t{i}")).frame_size(30, 60))
                .collect::<Vec<_>>(),
        ))
    });
    ui.run_until_idle();
    let first = ui.by_text("t9").bounds();
    assert_eq!(first.y0, 60., "the last tile wrapped beside the bar");
    for _ in 0..3 {
        ui.resize(300, 101);
        ui.run_until_idle();
        ui.resize(300, 100);
        ui.run_until_idle();
        assert_eq!(ui.by_text("t9").bounds(), first);
    }
}

#[test]
fn overlay_scrollbars_lays_the_content_out_under_the_bar() {
    let mut ui = app(move || scroll(rows(signal(20))).overlay_scrollbars(true));
    assert_eq!(right(&mut ui), 300.);
}

#[test]
fn a_horizontal_bar_takes_height_and_a_hugging_view_grows_for_it() {
    let gutter = gutter();
    let mut ui = app(move || {
        col![
            scroll(row![text("wide").frame_size(600, 20)]).horizontal(),
            text("below"),
        ]
    });
    ui.run_until_idle();
    assert_eq!(ui.by_text("below").bounds().y0, 20. + gutter);
}

#[test]
fn both_bars_take_room_and_the_end_of_the_content_comes_into_the_view() {
    let gutter = gutter();
    let handle = scroll_handle();
    let mut ui = app(move || {
        scroll(text("big").frame_size(600, 400))
            .both_axes()
            .scroll_handle(handle)
    });
    ui.run_until_idle();
    assert_eq!(
        handle.max_offset(),
        Point::new(300. + gutter, 300. + gutter)
    );
    // Content that fits needs no room.
    let handle = scroll_handle();
    let mut ui = app(move || {
        scroll(text("fits").frame_size(300, 100))
            .both_axes()
            .scroll_handle(handle)
    });
    ui.run_until_idle();
    assert_eq!(handle.max_offset(), Point::ZERO);
}

#[test]
fn virtual_lists_and_grids_give_items_the_width_without_the_bar() {
    let gutter = gutter();
    let end = |n: usize| {
        row![spacer(), text(format!("end {n}"))]
            .fill_width()
            .frame_height(20)
    };
    for (count, expected) in [(2, 300.), (200, 300. - gutter)] {
        let mut ui = app(move || virtual_list(count, end));
        assert_eq!(right(&mut ui), expected, "list of {count}");
        let mut ui = app(move || virtual_list(count, end).item_size(20.));
        assert_eq!(right(&mut ui), expected, "fixed list of {count}");
        let mut ui = app(move || virtual_grid(count, 200., 20., end));
        assert_eq!(right(&mut ui), expected, "grid of {count}");
    }
    let mut ui = app(move || virtual_list(200, end).overlay_scrollbars(true));
    assert_eq!(right(&mut ui), 300.);
}

#[test]
fn a_calendar_popup_in_a_short_window_keeps_both_months() {
    let mut ui = TestApp::builder().size(640, 260).mount(|| {
        col![date_range_picker(signal(Some((
            SimpleDate::new(2026, 12, 3),
            SimpleDate::new(2026, 12, 9),
        ))))]
    });
    ui.click_at(Point::new(624., 15.));
    ui.run_until_idle();
    ui.expect_text("January 2027");
}
