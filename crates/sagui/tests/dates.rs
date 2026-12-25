//! Calendar, date, range and time fields and the colour picker.
#![cfg(all(feature = "headless", feature = "locale-en"))]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn the_calendar_is_moved_and_chosen_with_the_keyboard() {
    let date = signal(SimpleDate::new(2026, 12, 24));
    let mut ui = TestApp::builder()
        .size(500, 500)
        .mount(move || calendar(date));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::empty());
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(date.get(), SimpleDate::new(2026, 12, 24), "not chosen yet");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(date.get(), SimpleDate::new(2027, 1, 1));
    ui.press_key(Key::PageUp, Modifiers::empty());
    ui.press_key(Key::Space, Modifiers::empty());
    assert_eq!(date.get(), SimpleDate::new(2026, 12, 1));
    ui.press_key(Key::PageDown, Modifiers::SHIFT);
    ui.press_key(Key::End, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    // 1 December 2027 is a Wednesday; the week ends on Saturday.
    assert_eq!(date.get(), SimpleDate::new(2027, 12, 4));
}

#[test]
fn a_date_is_typed_in_the_format_of_the_locale() {
    let date = signal(SimpleDate::new(2026, 3, 1));
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(move || date_picker(date));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.type_text("12/24/2026");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(date.get(), SimpleDate::new(2026, 12, 24));
}

#[test]
fn the_hue_of_a_colour_is_changed_with_the_keyboard() {
    let color = signal(Color::rgb(255, 0, 0));
    let mut ui = TestApp::builder()
        .size(500, 500)
        .mount(move || color_picker(color));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    // The area, then the hue slider.
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::empty());
    assert_ne!(color.get(), Color::rgb(255, 0, 0));
}

use sagui::core::accesskit::Role;
use sagui::core::localization::Localization;

fn key(ui: &mut TestApp, key: Key) {
    ui.press_key(key, Modifiers::empty());
}

/// An app whose today is Thursday, 24 December 2026.
fn mount<V: View>(build: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(800, 600)
        .today(2026, 12, 24)
        .mount(build)
}

fn day(ui: &mut TestApp, name: &str) {
    ui.by_role(Role::GridCell).name(name).click();
}

fn shows(ui: &TestApp, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

/// Replaces the text of the focused field.
fn retype(ui: &mut TestApp, text: &str) {
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.type_text(text);
}

#[test]
fn days_are_named_in_full_and_show_what_is_selected_and_disabled() {
    let date = signal(SimpleDate::new(2026, 12, 10));
    let mut ui = mount(move || {
        calendar(date)
            .min(SimpleDate::new(2026, 12, 3))
            .disabled_if(|d| d.day == 11)
    });
    let selected = ui
        .by_role(Role::GridCell)
        .name("Thursday, 10 December 2026")
        .resolve();
    assert_eq!(selected.node.is_selected(), Some(true));
    for name in ["Friday, 11 December 2026", "Wednesday, 2 December 2026"] {
        let off = ui.by_role(Role::GridCell).name(name).resolve();
        assert!(off.node.is_disabled(), "{name}");
        let cell = off.bounds;
        ui.click_at(cell.center());
        assert_eq!(date.get().day, 10, "{name} cannot be chosen");
    }
    // Days of the next month are there and can be chosen.
    day(&mut ui, "Friday, 1 January 2027");
    assert_eq!(date.get(), SimpleDate::new(2027, 1, 1));
    assert!(shows(&ui, "January 2027"), "{:?}", ui.drawn_texts());
}

#[test]
fn the_keyboard_passes_over_disabled_days_and_stops_at_limits() {
    let date = signal(SimpleDate::new(2026, 12, 10));
    let mut ui = mount(move || {
        calendar(date)
            .max(SimpleDate::new(2026, 12, 14))
            .disabled_if(|d| d.day == 11)
    });
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Right);
    key(&mut ui, Key::Enter);
    assert_eq!(date.get().day, 12);
    key(&mut ui, Key::Down);
    key(&mut ui, Key::PageDown);
    key(&mut ui, Key::Enter);
    assert_eq!(date.get(), SimpleDate::new(2026, 12, 14));
}

#[test]
fn the_title_opens_months_and_then_years() {
    let date = signal(SimpleDate::new(2026, 12, 10));
    let mut ui = mount(move || calendar(date));
    ui.by_role(Role::Button).name("December 2026").click();
    ui.by_role(Role::Button).name("2026").click();
    day(&mut ui, "2028");
    day(&mut ui, "February");
    day(&mut ui, "Tuesday, 29 February 2028");
    assert_eq!(date.get(), SimpleDate::new(2028, 2, 29));
}

#[test]
fn an_optional_date_is_empty_until_chosen_and_can_be_cleared() {
    let date = signal(None::<SimpleDate>);
    let seen = signal(Vec::new());
    let mut ui = mount(move || {
        date_picker(date)
            .placeholder("Pick a day")
            .clearable()
            .on_change(move |v| seen.update(|s| s.push(v)))
    });
    assert!(shows(&ui, "Pick a day"));
    ui.by_role(Role::Button).name("Open calendar").click();
    day(&mut ui, "Thursday, 24 December 2026");
    assert!(!ui.has_open_popups());
    assert!(shows(&ui, "12/24/2026"));
    ui.by_role(Role::Button).name("Clear").click();
    assert_eq!(date.get(), None);
    assert_eq!(seen.get(), [Some(SimpleDate::new(2026, 12, 24)), None]);
}

#[test]
fn alt_down_opens_the_calendar_and_escape_returns_to_the_field() {
    let date = signal(None::<SimpleDate>);
    let mut ui = mount(move || date_picker(date));
    key(&mut ui, Key::Tab);
    let field = ui.focused();
    ui.press_key(Key::Down, Modifiers::ALT);
    assert!(ui.has_open_popups());
    assert_ne!(ui.focused(), field);
    key(&mut ui, Key::Escape);
    assert!(!ui.has_open_popups());
    assert_eq!(ui.focused(), field);
    ui.press_key(Key::Down, Modifiers::ALT);
    key(&mut ui, Key::Right);
    key(&mut ui, Key::Enter);
    assert_eq!(date.get(), Some(SimpleDate::new(2026, 12, 25)));
}

#[test]
fn text_that_is_not_a_date_stays_with_an_error_and_iso_is_accepted() {
    let date = signal(SimpleDate::new(2026, 3, 1));
    let mut ui = mount(move || vstack((date_picker(date), button("next"))));
    key(&mut ui, Key::Tab);
    retype(&mut ui, "02/30/2026");
    key(&mut ui, Key::Tab);
    assert!(shows(&ui, "Enter a valid date"));
    assert!(shows(&ui, "02/30/2026"));
    assert_eq!(date.get(), SimpleDate::new(2026, 3, 1));
    ui.press_key(Key::Tab, Modifiers::SHIFT);
    retype(&mut ui, "2026-12-24");
    key(&mut ui, Key::Tab);
    assert!(!shows(&ui, "Enter a valid date"));
    assert!(shows(&ui, "12/24/2026"));
    assert_eq!(date.get(), SimpleDate::new(2026, 12, 24));
}

#[test]
fn a_date_outside_the_limits_is_reported_in_the_locale() {
    let date = signal(Some(SimpleDate::new(2026, 3, 1)));
    let mut ui = TestApp::builder()
        .size(800, 600)
        .locale(sagui::core::localization::packs::english())
        .mount(move || {
            date_picker(date)
                .min(SimpleDate::new(2026, 3, 1))
                .max(SimpleDate::new(2026, 3, 31))
        });
    key(&mut ui, Key::Tab);
    retype(&mut ui, "4/2/2026");
    key(&mut ui, Key::Enter);
    assert!(
        shows(&ui, "Choose a date on or before 03/31/2026"),
        "{:?}",
        ui.drawn_texts()
    );
    retype(&mut ui, "2/2/2026");
    key(&mut ui, Key::Enter);
    assert!(shows(&ui, "Choose a date on or after 03/01/2026"));
}

#[test]
fn a_required_date_blocks_submission_and_reset_drops_typed_text() {
    let date = signal(None::<SimpleDate>);
    let sent = signal(0);
    let state = FormState::new();
    let inner = state.clone();
    let mut ui = mount(move || {
        form((
            date_picker(date).label("Start").required(),
            submit_button("Send"),
            reset_button("Reset"),
        ))
        .state(inner)
        .on_submit(move || sent.update(|n| *n += 1))
    });
    ui.by_role(Role::Button).name("Send").click();
    assert_eq!(sent.get(), 0);
    assert!(shows(&ui, "This field is required"));
    assert!(!state.is_valid());
    retype(&mut ui, "nonsense 99");
    ui.by_role(Role::Button).name("Reset").click();
    assert!(!shows(&ui, "99"), "{:?}", ui.drawn_texts());
    assert!(!shows(&ui, "Enter a valid date"));
    ui.by_role(Role::DateInput).click();
    ui.type_text("12/31/2026");
    assert!(state.dirty());
    ui.by_role(Role::Button).name("Send").click();
    assert_eq!(sent.get(), 1);
}

#[test]
fn a_range_is_two_clicks_in_either_order() {
    let range = signal(None::<(SimpleDate, SimpleDate)>);
    let changes = signal(0);
    let mut ui =
        mount(move || date_range_picker(range).on_change(move |_| changes.update(|n| *n += 1)));
    ui.by_role(Role::ComboBox).click();
    // Wide enough for two months.
    assert!(shows(&ui, "December 2026") && shows(&ui, "January 2027"));
    day(&mut ui, "Tuesday, 5 January 2027");
    assert!(ui.has_open_popups());
    assert_eq!(range.get(), None);
    let preview = ui
        .by_role(Role::GridCell)
        .name("Wednesday, 30 December 2026")
        .bounds();
    ui.move_to(preview.center());
    let between = ui
        .by_role(Role::GridCell)
        .name("Thursday, 31 December 2026")
        .resolve();
    assert_eq!(between.node.is_selected(), Some(true), "hover previews");
    day(&mut ui, "Monday, 28 December 2026");
    assert!(!ui.has_open_popups());
    assert_eq!(
        range.get(),
        Some((SimpleDate::new(2026, 12, 28), SimpleDate::new(2027, 1, 5)))
    );
    assert_eq!(changes.get(), 1);
    assert!(shows(&ui, "12/28/2026 – 01/05/2027"));
}

#[test]
fn a_narrow_window_shows_one_month_that_fits() {
    let range = signal(None::<(SimpleDate, SimpleDate)>);
    let mut ui = TestApp::builder()
        .size(320, 640)
        .today(2026, 12, 24)
        .theme(Theme::sagui().density(Density::Touch))
        .mount(move || date_range_picker(range));
    ui.by_role(Role::ComboBox).click();
    assert!(shows(&ui, "December 2026") && !shows(&ui, "January 2027"));
    for name in ["Sunday, 29 November 2026", "Saturday, 5 December 2026"] {
        let cell = ui.by_role(Role::GridCell).name(name).bounds();
        assert!(cell.x0 >= 0.0 && cell.x1 <= 320.0, "{cell:?}");
        assert!(cell.height() >= 44.0);
    }
}

#[test]
fn a_preset_chooses_a_range_at_once() {
    let range = signal(None::<(SimpleDate, SimpleDate)>);
    let mut ui = mount(move || {
        let today = SimpleDate::today();
        date_range_picker(range).presets([("Last 7 days", (today.add_days(-6), today))])
    });
    ui.by_role(Role::ComboBox).click();
    ui.by_role(Role::Button).name("Last 7 days").click();
    assert!(!ui.has_open_popups());
    assert_eq!(
        range.get(),
        Some((SimpleDate::new(2026, 12, 18), SimpleDate::new(2026, 12, 24)))
    );
}

#[test]
fn a_time_is_typed_segment_by_segment_on_a_twelve_hour_clock() {
    let time = signal(None::<SimpleTime>);
    let mut ui = mount(move || time_input(time));
    key(&mut ui, Key::Tab);
    ui.type_text("2");
    assert_eq!(time.get(), None, "no minute yet");
    ui.type_text("30");
    assert_eq!(time.get(), Some(SimpleTime::new(2, 30)));
    ui.type_text("p");
    assert_eq!(time.get(), Some(SimpleTime::new(14, 30)));
    assert!(shows(&ui, "02") && shows(&ui, "30") && shows(&ui, "PM"));
}

#[test]
fn time_arrows_step_minutes_to_multiples() {
    let time = signal(Some(SimpleTime::new(9, 7)));
    let mut ui = TestApp::builder()
        .size(400, 300)
        .locale(brazil_like())
        .mount(move || time_input(time).step_minutes(15));
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Right);
    key(&mut ui, Key::Up);
    assert_eq!(time.get(), Some(SimpleTime::new(9, 15)));
    key(&mut ui, Key::Down);
    key(&mut ui, Key::Down);
    assert_eq!(time.get(), Some(SimpleTime::new(9, 45)));
    key(&mut ui, Key::Left);
    ui.type_text("23");
    assert_eq!(time.get(), Some(SimpleTime::new(23, 45)));
    key(&mut ui, Key::Backspace);
    assert_eq!(time.get(), None);
}

/// English texts on a 24 hour clock.
fn brazil_like() -> Localization {
    let locale = sagui::core::localization::packs::english();
    let mut formats = locale.formats().clone();
    formats.hour12 = false;
    locale.with_formats(formats)
}

#[test]
fn a_half_filled_time_is_an_error() {
    let time = signal(None::<SimpleTime>);
    let mut ui = mount(move || vstack((time_input(time).seconds(), button("next"))));
    key(&mut ui, Key::Tab);
    ui.type_text("11");
    key(&mut ui, Key::Tab);
    assert!(shows(&ui, "Enter a complete time"));
    ui.press_key(Key::Tab, Modifiers::SHIFT);
    key(&mut ui, Key::Right);
    ui.type_text("05");
    assert!(!shows(&ui, "Enter a complete time"));
    assert_eq!(time.get(), Some(SimpleTime::new(11, 5)));
    let hour = ui.by_role(Role::SpinButton).name("Hour").resolve();
    assert_eq!(hour.node.numeric_value(), Some(11.0));
}

#[test]
fn a_colour_is_typed_as_hex_and_counts_as_an_edit() {
    let color = signal(Color::rgb(37, 99, 235));
    let seen = signal(Vec::new());
    let mut ui = mount(move || {
        color_picker(color)
            .label("Accent")
            .alpha()
            .on_change(move |c| seen.update(|s| s.push(c)))
    });
    assert!(shows(&ui, "#2563EBFF"));
    ui.by_role(Role::ColorWell).click();
    ui.by_role(Role::TextInput).name("Hex color").click();
    retype(&mut ui, "#00FF0080");
    assert_eq!(color.get(), Color::rgba(0, 255, 0, 128));
    assert_eq!(seen.get().last(), Some(&Color::rgba(0, 255, 0, 128)));
    retype(&mut ui, "green");
    key(&mut ui, Key::Tab);
    assert!(
        shows(&ui, "Enter a color such as"),
        "{:?}",
        ui.drawn_texts()
    );
    assert_eq!(color.get(), Color::rgba(0, 255, 0, 128));
}

#[test]
fn colour_controls_are_used_from_the_keyboard() {
    let color = signal(Color::rgb(255, 0, 0));
    let mut ui = mount(move || color_picker(color).alpha());
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Enter);
    // The area: less saturation, then less brightness.
    ui.press_key(Key::Left, Modifiers::SHIFT);
    assert_eq!(color.get(), Color::rgb(255, 25, 25));
    ui.press_key(Key::Down, Modifiers::SHIFT);
    assert_eq!(color.get(), Color::rgb(230, 23, 23));
    // Hue keeps what was picked in the area.
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::End);
    assert_eq!(color.get(), Color::rgb(230, 23, 26));
    // Opacity.
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Home);
    assert_eq!(color.get().a, 0);
    // The hex input, then the swatches: the second is red.
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Right);
    key(&mut ui, Key::Enter);
    assert_eq!(color.get(), Color::rgb(220, 38, 38));
}

#[test]
fn a_disabled_date_field_opens_nothing() {
    let date = signal(None::<SimpleDate>);
    let mut ui = mount(move || date_picker(date).disabled(true).test_id("d"));
    let bounds = ui.by_test_id("d").bounds();
    ui.click_at(Point::new(bounds.x1 - 16.0, bounds.center().y));
    assert!(!ui.has_open_popups());
}

#[test]
fn a_value_that_cannot_be_empty_comes_back_after_erasing() {
    let date = signal(SimpleDate::new(2026, 3, 1));
    let mut ui = mount(move || date_picker(date).clearable());
    assert!(!ui.dump().contains("Button \"Clear\""));
    key(&mut ui, Key::Tab);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    key(&mut ui, Key::Backspace);
    key(&mut ui, Key::Enter);
    assert!(shows(&ui, "03/01/2026"), "{:?}", ui.drawn_texts());
    assert_eq!(date.get(), SimpleDate::new(2026, 3, 1));
}

#[test]
fn home_and_end_go_to_the_ends_of_the_week_of_the_locale() {
    let date = signal(SimpleDate::new(2026, 12, 23));
    let mut ui = mount(move || calendar(date));
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Home);
    key(&mut ui, Key::Enter);
    assert_eq!(date.get().day, 20, "Sunday");
    key(&mut ui, Key::End);
    key(&mut ui, Key::Enter);
    assert_eq!(date.get().day, 26);
    ui.press_key(Key::PageDown, Modifiers::CTRL);
    key(&mut ui, Key::Enter);
    assert_eq!(date.get(), SimpleDate::new(2027, 12, 26));
}

#[test]
fn a_day_is_chosen_on_release_and_not_after_sliding_off() {
    let date = signal(SimpleDate::new(2026, 12, 10));
    let mut ui = mount(move || calendar(date));
    let at = |ui: &mut TestApp, name: &str| ui.by_role(Role::GridCell).name(name).bounds().center();
    let fifteenth = at(&mut ui, "Tuesday, 15 December 2026");
    let sixteenth = at(&mut ui, "Wednesday, 16 December 2026");
    ui.press_at(fifteenth);
    assert_eq!(date.get().day, 10);
    ui.release_at(sixteenth);
    assert_eq!(date.get().day, 10);
    ui.press_at(fifteenth);
    ui.release_at(fifteenth);
    assert_eq!(date.get().day, 15);
}

/// Presses on `target`, drags off and lets go, then clicks it in two halves.
fn half_click(ui: &mut TestApp, target: Point, done: impl Fn(&mut TestApp) -> bool) {
    ui.press_at(target);
    assert!(!done(ui), "acted on the press");
    let away = Point::new(5.0, 250.0);
    ui.move_to(away);
    ui.release_at(away);
    assert!(!done(ui), "acted although released elsewhere");
    ui.press_at(target);
    ui.release_at(target);
    assert!(done(ui), "did not act on the release");
}

#[test]
fn the_buttons_of_a_date_field_act_on_release() {
    let date = signal(Some(SimpleDate::new(2026, 12, 24)));
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(move || date_picker(date).clearable());
    let clear = ui.by_role(Role::Button).name("Clear").bounds().center();
    half_click(&mut ui, clear, |_| date.get_untracked().is_none());

    let open = ui
        .by_role(Role::Button)
        .name("Open calendar")
        .bounds()
        .center();
    half_click(&mut ui, open, |ui| ui.dump().contains("GridCell"));
}

#[test]
fn a_range_field_and_a_colour_field_open_on_release() {
    let span = signal(None);
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(move || vstack((date_range_picker(span),)));
    half_click(&mut ui, Point::new(60.0, 16.0), |ui| {
        ui.dump().contains("GridCell")
    });

    let color = signal(Color::rgb(255, 0, 0));
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(move || vstack((color_picker(color),)));
    let field = ui.by_role(Role::ColorWell).bounds().center();
    half_click(&mut ui, field, |ui| ui.dump().contains("Slider"));
}
