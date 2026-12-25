//! Buttons, value controls, badges and progress, as a user meets them.
#![cfg(feature = "headless")]

use sagui::core::render::RenderCommand;
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const DOT: Icon = Icon::from_data(&[0, 40, 120, 1, 200, 120]);

fn key(ui: &mut TestApp, key: Key) {
    ui.press_key(key, Modifiers::default());
}

/// The colours of the filled rounded rectangles, in paint order.
fn fills(ui: &TestApp) -> Vec<sagui::core::color::Color> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect {
                brush: sagui::core::color::Brush::Solid(c),
                ..
            } => Some(*c),
            _ => None,
        })
        .collect()
}

fn paths(ui: &TestApp) -> usize {
    ui.commands()
        .iter()
        .filter(|c| matches!(c, RenderCommand::StrokePath { .. }))
        .count()
}

/// Records what `on_change` reports.
fn recorder<T: Clone + 'static>() -> (Rc<RefCell<Vec<T>>>, impl FnMut(T)) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    (seen, move |value| sink.borrow_mut().push(value))
}

#[test]
fn a_button_shows_icons_and_a_shortcut_without_changing_its_name() {
    let mut ui = TestApp::builder().mount(|| {
        col![
            button("Save")
                .primary()
                .icon(DOT)
                .trailing_icon(DOT)
                .shortcut_hint("Ctrl S")
        ]
    });
    ui.button("Save").expect_visible();
    ui.expect_text("Ctrl S");
    assert_eq!(paths(&ui), 2);
    let node = ui.button("Save").resolve();
    assert_eq!(node.node.keyboard_shortcut(), Some("Ctrl S"));
    ui.expect_no_overflow();
}

#[test]
fn a_primary_action_button_draws_its_text_icon_in_the_button_ink() {
    let ui = TestApp::builder().mount(|| col![button(action("Save").icon("*")).primary()]);
    let ink = |wanted: &str| {
        ui.commands().iter().find_map(|c| match c {
            RenderCommand::DrawText { text, color, .. } if text == wanted => Some(*color),
            _ => None,
        })
    };
    assert_eq!(ink("*"), Some(Theme::sagui().colors.on_primary));
    assert_eq!(ink("Save"), Some(Theme::sagui().colors.on_primary));
}

#[test]
fn an_action_with_a_vector_icon_draws_it() {
    let mut ui = TestApp::builder().mount(|| col![button(action("Save").icon(DOT))]);
    ui.button("Save").expect_visible();
    assert_eq!(paths(&ui), 1);
}

#[test]
fn an_icon_button_is_square_named_and_has_a_tooltip() {
    let clicks = signal(0);
    let mut ui = TestApp::builder()
        .mount(|| col![icon_button(DOT, "Delete").on_click(move || clicks.update(|n| *n += 1))]);
    let bounds = ui.button("Delete").bounds();
    assert_eq!((bounds.width(), bounds.height()), (32.0, 32.0));
    assert!(ui.drawn_texts().is_empty());
    ui.move_to(bounds.center());
    ui.expect_text("Delete");
    ui.button("Delete").click();
    assert_eq!(clicks.get(), 1);
    ui.assert_accessible();
}

#[test]
fn a_busy_button_keeps_its_width_ignores_input_and_spins() {
    let busy = signal(false);
    let clicks = signal(0);
    let mut ui = TestApp::builder().mount(|| {
        col![
            button("Upload")
                .icon(DOT)
                .busy(busy)
                .on_click(move || clicks.update(|n| *n += 1)),
            button("Plain").busy(busy),
        ]
    });
    let before = (ui.button("Upload").bounds(), ui.button("Plain").bounds());
    ui.button("Upload").click();
    assert_eq!(clicks.get(), 1);
    busy.set(true);
    ui.pump_frame();
    assert_eq!(
        (ui.button("Upload").bounds(), ui.button("Plain").bounds()),
        before
    );
    ui.button("Upload").expect_disabled();
    // The focus stays, and the keyboard does nothing.
    key(&mut ui, Key::Enter);
    ui.click_at(before.0.center());
    assert_eq!(clicks.get(), 1);
    // The spinner stands where the icon was, or where the label was.
    assert!(!ui.drawn_texts().contains(&"Plain"));
    assert!(ui.drawn_texts().contains(&"Upload"));
    let spinner = |ui: &TestApp| {
        ui.commands().iter().find_map(|c| match c {
            RenderCommand::StrokePath { path, .. } => Some(path.clone()),
            _ => None,
        })
    };
    let first = spinner(&ui);
    ui.advance_time(Duration::from_millis(250));
    assert_ne!(spinner(&ui), first);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Plan {
    #[default]
    Free,
    Team,
    Business,
    Enterprise,
}

const PLANS: [Plan; 4] = [Plan::Free, Plan::Team, Plan::Business, Plan::Enterprise];

fn plan_name(plan: &Plan) -> &str {
    match plan {
        Plan::Free => "Free",
        Plan::Team => "Team",
        Plan::Business => "Business",
        Plan::Enterprise => "Enterprise",
    }
}

#[test]
fn a_radio_group_is_one_tab_stop_and_arrows_choose() {
    let plan = signal(Plan::Free);
    let mut ui = TestApp::builder().mount(|| {
        col![
            button("Before"),
            radio_group(PLANS, plan)
                .label(plan_name)
                .disabled_if(|p| *p == Plan::Team),
            button("After"),
        ]
    });
    ui.button("Before").click();
    key(&mut ui, Key::Tab);
    ui.by_role(Role::RadioButton).name("Free").expect_focused();
    key(&mut ui, Key::Down);
    assert_eq!(plan.get(), Plan::Business, "the disabled option is skipped");
    key(&mut ui, Key::Right);
    assert_eq!(plan.get(), Plan::Enterprise);
    key(&mut ui, Key::Down);
    assert_eq!(plan.get(), Plan::Free, "it goes round");
    key(&mut ui, Key::End);
    assert_eq!(plan.get(), Plan::Enterprise);
    key(&mut ui, Key::Up);
    assert_eq!(plan.get(), Plan::Business);
    key(&mut ui, Key::Home);
    assert_eq!(plan.get(), Plan::Free);
    ui.by_role(Role::RadioButton).name("Free").expect_focused();
    key(&mut ui, Key::Tab);
    ui.button("After").expect_focused();
    ui.assert_accessible();
}

#[test]
fn a_radio_group_in_a_form_has_a_caption_reports_changes_and_resets() {
    let plan = signal(Plan::Free);
    let state = sagui::widgets::form::FormState::new();
    let (seen, record) = recorder();
    let mut ui = TestApp::builder().mount(|| {
        form((radio_group(PLANS, plan)
            .label(plan_name)
            .field_label("Plan")
            .on_change(record),))
        .state(state.clone())
    });
    ui.expect_text("Plan");
    ui.by_role(Role::RadioGroup)
        .name("Plan")
        .expect_value("Free");
    ui.by_text("Team").click();
    assert_eq!(plan.get(), Plan::Team);
    key(&mut ui, Key::Down);
    assert_eq!(*seen.borrow(), [Plan::Team, Plan::Business]);
    assert!(state.dirty());
    // An application write is shown and is not a change by the user.
    plan.set(Plan::Enterprise);
    ui.pump_frame();
    assert_eq!(seen.borrow().len(), 2);
    state.reset();
    ui.pump_frame();
    assert_eq!(plan.get(), Plan::Free);
}

#[test]
fn a_radio_group_is_clicked_read_and_follows_its_items() {
    let plan = signal(Plan::Free);
    let plans = signal(vec![Plan::Free, Plan::Team]);
    let mut ui = TestApp::builder().mount(|| {
        col![
            radio_group(plans, plan)
                .label(plan_name)
                .disabled_if(|p| *p == Plan::Business)
                .horizontal()
        ]
    });
    ui.by_role(Role::RadioGroup).expect_value("Free");
    ui.by_role(Role::RadioButton).name("Free").expect_checked();
    ui.by_role(Role::RadioButton).name("Team").click();
    assert_eq!(plan.get(), Plan::Team);
    ui.by_role(Role::RadioButton)
        .name("Free")
        .expect_unchecked();
    plan.set(Plan::Free);
    ui.pump_frame();
    ui.by_role(Role::RadioGroup).expect_value("Free");
    plans.set(PLANS.to_vec());
    ui.pump_frame();
    ui.by_role(Role::RadioButton)
        .name("Business")
        .expect_disabled();
    let team = ui.by_role(Role::RadioButton).name("Team").bounds();
    ui.by_role(Role::RadioButton)
        .name("Enterprise")
        .expect_right_of(team);
    ui.by_role(Role::RadioButton)
        .name("Enterprise")
        .perform(sagui::core::accesskit::Action::Click);
    assert_eq!(plan.get(), Plan::Enterprise);
}

#[test]
fn segmented_chooses_typed_values_by_pointer_and_keys() {
    let plan = signal(Plan::Team);
    let mut ui = TestApp::builder().size(500, 200).mount(|| {
        col![
            segmented(PLANS, plan)
                .label(plan_name)
                .icon(|p| (*p == Plan::Free).then_some(DOT))
        ]
    });
    assert_eq!(paths(&ui), 1);
    ui.by_role(Role::RadioButton).name("Business").click();
    assert_eq!(plan.get(), Plan::Business);
    key(&mut ui, Key::Right);
    assert_eq!(plan.get(), Plan::Enterprise);
    key(&mut ui, Key::Home);
    assert_eq!(plan.get(), Plan::Free);
    ui.by_role(Role::RadioButton).name("Free").expect_checked();
    assert_eq!(ui.by_role(Role::RadioGroup).bounds().height(), 32.0);
    ui.expect_no_overflow();
}

#[derive(Clone, Default, PartialEq)]
struct Settings {
    alerts: bool,
    bold: bool,
    agree: bool,
    volume: f64,
    price: (f64, f64),
}

#[test]
fn value_controls_bind_to_model_fields_report_changes_and_reset_with_the_form() {
    let settings = signal(Settings {
        volume: 10.0,
        price: (20.0, 80.0),
        ..Settings::default()
    });
    let state = sagui::widgets::form::FormState::new();
    let (seen, record) = recorder::<&'static str>();
    let record = Rc::new(RefCell::new(record));
    let note = |name: &'static str| {
        let record = record.clone();
        move || (record.borrow_mut())(name)
    };
    let mut ui = TestApp::builder().size(400, 500).mount(|| {
        let (a, b, c, d, e) = (
            note("alerts"),
            note("bold"),
            note("agree"),
            note("volume"),
            note("price"),
        );
        form((
            toggle_switch("Alerts", field!(settings.alerts)).on_change(move |_| a()),
            toggle_button("Bold", field!(settings.bold)).on_change(move |_| b()),
            checkbox("Agree", field!(settings.agree))
                .validate(|agreed| agreed.then_some(()).ok_or_else(|| "Required".to_string()))
                .on_change(move |_| c()),
            slider(field!(settings.volume), 0.0, 100.0)
                .label("Volume")
                .on_change(move |_| d()),
            range_slider(field!(settings.price), 0.0, 100.0)
                .label("Price")
                .on_change(move |_| e()),
        ))
        .state(state.clone())
    });
    assert!(!state.dirty());
    assert!(!state.is_valid());
    ui.by_role(Role::Switch).name("Alerts").click();
    ui.button("Bold").click();
    ui.checkbox("Agree").click();
    ui.by_role(Role::Slider).name("Volume").click();
    key(&mut ui, Key::End);
    ui.by_role(Role::Slider).name("Minimum").click();
    key(&mut ui, Key::Right);
    ui.by_role(Role::Slider)
        .name("Maximum")
        .perform(sagui::core::accesskit::Action::Decrement);
    let now = settings.get_untracked();
    assert!(now.alerts && now.bold && now.agree);
    assert_eq!(now.volume, 100.0);
    assert!(state.dirty() && state.is_valid());
    for name in ["alerts", "bold", "agree", "volume", "price"] {
        assert!(seen.borrow().contains(&name), "{name} was not reported");
    }
    state.reset();
    ui.pump_frame();
    assert!(!state.dirty());
    assert_eq!(settings.get_untracked().price, (20.0, 80.0));
}

#[test]
fn range_handles_take_their_own_focus_and_cannot_cross() {
    let price = signal((20.0, 30.0));
    let (seen, record) = recorder();
    let mut ui = TestApp::builder().mount(|| {
        col![
            button("Before"),
            range_slider(price, 0.0, 100.0)
                .step(5.0)
                .show_value(|v| format!("${v:.0}"))
                .on_change(record),
            button("After"),
        ]
    });
    ui.expect_text("$20 – $30");
    ui.button("Before").click();
    key(&mut ui, Key::Tab);
    ui.by_role(Role::Slider).name("Minimum").expect_focused();
    for _ in 0..4 {
        key(&mut ui, Key::Right);
    }
    assert_eq!(
        price.get(),
        (30.0, 30.0),
        "the low handle stops at the high one"
    );
    key(&mut ui, Key::Home);
    assert_eq!(price.get(), (0.0, 30.0));
    key(&mut ui, Key::Tab);
    ui.by_role(Role::Slider).name("Maximum").expect_focused();
    key(&mut ui, Key::End);
    assert_eq!(price.get(), (0.0, 100.0));
    key(&mut ui, Key::Left);
    assert_eq!(price.get(), (0.0, 95.0));
    assert_eq!(seen.borrow().last(), Some(&(0.0, 95.0)));
    key(&mut ui, Key::Tab);
    ui.button("After").expect_focused();

    let low = ui.by_role(Role::Slider).name("Minimum").resolve();
    assert_eq!(low.node.numeric_value(), Some(0.0));
    assert_eq!(low.node.max_numeric_value(), Some(95.0));
    assert_eq!(low.node.value(), Some("$0"));
    ui.expect_no_overflow();
    ui.assert_accessible();
}

#[test]
fn a_range_slider_drags_the_nearer_handle_with_mouse_and_touch() {
    let price = signal((20.0, 80.0));
    let mut ui = TestApp::builder()
        .theme(Theme::sagui().density(Density::Touch))
        .mount(|| col![range_slider(price, 0.0, 100.0).width(200.0)]);
    let low = ui.by_role(Role::Slider).name("Minimum").bounds().center();
    let high = ui.by_role(Role::Slider).name("Maximum").bounds().center();
    let per_unit = (high.x - low.x) / 60.0;
    let at = |v: f64| Point::new(low.x + (v - 20.0) * per_unit, low.y);
    // A press on the track takes the nearer handle there.
    ui.click_at(at(70.0));
    assert_eq!(price.get(), (20.0, 70.0));
    ui.by_role(Role::Slider).name("Maximum").expect_focused();
    // Dragging past the other handle stops at it.
    ui.drag(at(20.0), at(95.0));
    assert_eq!(price.get(), (70.0, 70.0));
    ui.touch(sagui::core::touch::TouchPhase::Started, 1, at(70.0));
    ui.touch(sagui::core::touch::TouchPhase::Moved, 1, at(90.0));
    ui.touch(sagui::core::touch::TouchPhase::Ended, 1, at(90.0));
    assert_eq!(price.get(), (70.0, 90.0));
}

#[test]
fn a_slider_shows_its_value_at_the_end_without_moving_the_track() {
    let volume = signal(5.0);
    let mut ui = TestApp::builder().mount(|| {
        col![
            slider(volume, 0.0, 100.0)
                .label("Volume")
                .show_value(|v| format!("{v:.0}%"))
        ]
    });
    ui.expect_text("5%");
    let value = |ui: &TestApp| {
        ui.commands().iter().find_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. } if text.ends_with('%') => Some(*origin),
            _ => None,
        })
    };
    let before = value(&ui).unwrap();
    volume.set(100.0);
    ui.pump_frame();
    ui.expect_text("100%");
    assert_eq!(value(&ui), Some(before));
    ui.by_role(Role::Slider).name("Volume").expect_value("100%");
}

#[test]
fn disabled_controls_ignore_the_pointer_and_the_keyboard() {
    let plan = signal(Plan::Free);
    let price = signal((20.0, 80.0));
    let on = signal(false);
    let mut ui = TestApp::builder().mount(|| {
        col![
            radio_group(PLANS, plan).label(plan_name),
            range_slider(price, 0.0, 100.0),
            toggle_switch("On", on),
        ]
        .enabled(false)
    });
    let team = ui.by_role(Role::RadioButton).name("Team").bounds();
    ui.click_at(team.center());
    let low = ui.by_role(Role::Slider).name("Minimum").bounds().center();
    ui.drag(low, Point::new(low.x + 60.0, low.y));
    let switch = ui.by_role(Role::Switch).name("On").bounds();
    ui.click_at(switch.center());
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Right);
    assert_eq!(
        (plan.get(), price.get(), on.get()),
        (Plan::Free, (20.0, 80.0), false)
    );
    ui.by_role(Role::RadioButton).name("Team").expect_disabled();
}

#[test]
fn badges_and_count_pills_read_their_text_and_zero_has_no_pill() {
    let count = signal(3usize);
    let mut ui = TestApp::builder().mount(|| col![badge("Active").success(), count_pill(count)]);
    ui.expect_text("Active");
    ui.expect_text("3");
    let colors = Theme::sagui().colors;
    assert_eq!(fills(&ui), [colors.success_soft, colors.pill]);
    count.set(0);
    ui.pump_frame();
    ui.expect_text("0");
    assert_eq!(fills(&ui), [colors.success_soft]);
    ui.assert_accessible();
}

#[test]
fn sizes_come_from_the_theme() {
    let flag = signal(false);
    let plan = signal(Plan::Free);
    let volume = signal(0.0);
    let theme = Theme::sagui().configure(|t| {
        t.button.height = 70.0;
        t.check.size = 40.0;
        t.toggle.height = 42.0;
        t.slider.thumb = 40.0;
        t.progress.height = 15.0;
        t.metrics.icon_size = 50.0;
        t.typography.caption.line_height = 36.0;
    });
    let mut ui = TestApp::builder().size(900, 900).theme(theme).mount(|| {
        col![
            button("Button"),
            repeat_button("Repeat"),
            toggle_button("Toggle", flag),
            drop_down_button("Drop", Vec::new()),
            split_button("Split", |_| {}, Vec::new()),
            segmented(PLANS, plan).label(plan_name),
            checkbox("Check", flag),
            radio_button("Radio", Plan::Team, plan),
            toggle_switch("Switch", flag),
            slider(volume, 0.0, 1.0).test_id("slider"),
            badge("Badge").test_id("badge"),
            icon_button(DOT, "Icon"),
            progress_ring().test_id("ring"),
            progress_bar(1.0).test_id("bar"),
        ]
    });
    let mut height = |name: &str| ui.by_role(Role::Button).name(name).bounds().height();
    for name in ["Button", "Repeat", "Toggle", "Drop", "Split", "Icon"] {
        assert_eq!(height(name), 70.0, "{name}");
    }
    assert_eq!(ui.by_role(Role::RadioGroup).bounds().height(), 70.0);
    assert_eq!(ui.checkbox("Check").bounds().height(), 40.0);
    assert_eq!(
        ui.by_role(Role::RadioButton)
            .name("Radio")
            .bounds()
            .height(),
        40.0
    );
    assert_eq!(
        ui.by_role(Role::Switch).name("Switch").bounds().height(),
        42.0
    );
    assert_eq!(ui.by_test_id("slider").bounds().height(), 48.0);
    assert_eq!(ui.by_test_id("badge").bounds().height(), 40.0);
    assert_eq!(ui.by_test_id("ring").bounds().height(), 75.0);
    assert_eq!(ui.by_test_id("bar").bounds().height(), 15.0);
}

#[test]
fn stacked_radios_have_a_row_of_pitch_at_each_density() {
    for (density, pitch) in [
        (Density::Compact, 26.0),
        (Density::Comfortable, 32.0),
        (Density::Touch, 44.0),
    ] {
        let choice = signal("a");
        let mut ui = TestApp::builder()
            .theme(Theme::sagui().density(density))
            .mount(move || radio_group(["a", "b"], choice).label(|item| item));
        let mut top = |name| ui.by_role(Role::RadioButton).name(name).bounds().y0;
        assert_eq!(top("b") - top("a"), pitch, "{density:?}");
    }
}

#[test]
fn a_latched_toggle_button_is_tinted_not_solid() {
    let on = signal(true);
    let ui = TestApp::new(toggle_button("Bold", on));
    let colors = Theme::default().colors;
    assert!(fills(&ui).contains(&colors.selection));
    assert!(!fills(&ui).contains(&colors.accent));
}

#[test]
fn a_repeat_button_is_neutral_unless_primary() {
    let colors = Theme::default().colors;
    let neutral = TestApp::new(repeat_button("Up"));
    assert!(!fills(&neutral).contains(&colors.primary));
    let main = TestApp::new(repeat_button("Up").primary());
    assert!(fills(&main).contains(&colors.primary));
}

#[test]
fn the_chosen_segment_has_no_accent_fill() {
    let choice = signal("a");
    let ui = TestApp::new(segmented(["a", "b"], choice).label(|item| item));
    let colors = Theme::default().colors;
    assert!(fills(&ui).contains(&colors.disabled_fill));
    assert!(!fills(&ui).contains(&colors.accent));
}

/// Outlines drawn in the danger colour.
fn danger_outlines(ui: &TestApp) -> usize {
    let danger = Theme::default().colors.danger;
    ui.commands()
        .iter()
        .filter(|c| match c {
            RenderCommand::StrokeRoundedRect { brush, .. } => {
                *brush == sagui::core::color::Brush::Solid(danger)
            }
            RenderCommand::StrokeCircle { color, .. } => *color == danger,
            _ => false,
        })
        .count()
}

#[test]
fn an_invalid_choice_outlines_its_mark_only() {
    use sagui::core::reactive::ValidationError;
    let error = || Some(ValidationError::new("Required"));
    let on = signal(false);
    let checked = TestApp::new(checkbox("Terms", on).validation_error(error()));
    assert_eq!(danger_outlines(&checked), 1);
    let switched = TestApp::new(toggle_switch("Terms", on).validation_error(error()));
    assert_eq!(danger_outlines(&switched), 1);
    let choice = signal("a");
    let radios = TestApp::new(
        radio_group(["a", "b"], choice)
            .label(|item| item)
            .validation_error(error()),
    );
    // One per circle and none around the group.
    assert_eq!(danger_outlines(&radios), 2);
}

#[test]
fn a_range_slider_is_touched_when_focus_leaves_a_handle() {
    let price = signal((0.0, 10.0));
    let mut ui = TestApp::builder().mount(move || {
        form((
            range_slider(price, 0.0, 100.0)
                .validate(|_| Err::<(), _>("Pick a wider range".to_string())),
            button("Next"),
        ))
    });
    key(&mut ui, Key::Tab);
    assert!(!ui.drawn_texts().iter().any(|t| t.contains("wider")));
    key(&mut ui, Key::Tab);
    assert!(ui.drawn_texts().iter().any(|t| t.contains("wider")));
}

#[test]
fn a_stretched_slider_and_range_slider_use_the_whole_width() {
    let value = signal(0.0);
    let span = signal((0.0, 100.0));
    let mut ui = TestApp::builder().size(640, 200).mount(|| {
        col![
            slider(value, 0.0, 100.0)
                .accessible_label("Volume")
                .fill_width(),
            range_slider(span, 0.0, 100.0).fill_width(),
        ]
        .width(600.0)
    });
    let one = ui.by_role(Role::Slider).name("Volume").bounds();
    assert_eq!(one.width(), 600.0);
    ui.click_at(sagui::core::geometry::Point::new(
        one.x0 + 300.0,
        one.center().y,
    ));
    assert!((value.get() - 50.0).abs() <= 1.0, "{}", value.get());
    let high = ui.by_role(Role::Slider).name("Maximum").bounds();
    assert!(high.x1 > 599.0, "{high:?}");
}

/// Gives monospace text a baseline 3 DIPs higher in its box than other text.
struct TwoBaselines;

impl sagui::core::render::TextMeasurer for TwoBaselines {
    fn measure_text(&self, text: &str, size: f64) -> sagui::core::geometry::Size {
        sagui::core::geometry::Size::new(text.len() as f64 * size * 0.5, size * 1.25)
    }

    fn baseline(&self, size: f64, font: &sagui::core::style::FontSpec) -> Option<f64> {
        let mono = font.family == sagui::core::style::FontFamily::Monospace;
        Some(size - if mono { 3.0 } else { 0.0 })
    }
}

#[test]
fn markup_runs_share_one_baseline() {
    let ui = TestApp::builder()
        .text_measurer(TwoBaselines)
        .mount(|| markup_text_block(vec![Run::new("text "), Run::new("code").monospace()]));
    let top = |wanted: &str| {
        ui.commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::DrawText { text, origin, .. } if text == wanted => Some(origin.y),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(top("code") - top("text "), 3.0);
}

#[test]
fn layers_place_each_child_by_its_alignment() {
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        col![stack![
            button("Below").size(200.0, 100.0),
            button("Middle")
                .h_align(Alignment::Center)
                .v_align(Alignment::Center),
            button("Corner")
                .h_align(Alignment::End)
                .v_align(Alignment::End),
            button("Full"),
        ]]
        .align(Alignment::Start)
    });
    let below = ui.button("Below").bounds();
    let middle = ui.button("Middle").bounds();
    let corner = ui.button("Corner").bounds();
    assert!(
        middle.width() < 100.0 && middle.height() < 50.0,
        "{middle:?}"
    );
    assert!(
        (middle.center().x - below.center().x).abs() < 1.0,
        "{middle:?}"
    );
    assert!(
        (middle.center().y - below.center().y).abs() < 1.0,
        "{middle:?}"
    );
    assert_eq!((corner.x1, corner.y1), (below.x1, below.y1));
    assert_eq!(ui.button("Full").bounds(), below);
}

#[test]
fn a_file_dialog_fits_360_dips_on_its_own_and_in_a_dialog() {
    let view = || {
        file_dialog_view(
            "Open a file",
            signal("C:/projects".to_owned()),
            signal(vec!["licence.txt".to_owned()]),
            signal(None),
            |_, _| {},
            |_| {},
        )
    };
    let mut alone = TestApp::builder()
        .size(360, 480)
        .mount(move || col![view()]);
    alone.expect_no_overflow();
    assert!(alone.button("Open").bounds().x1 <= 360.0);
    let open = signal(true);
    let mut inside = TestApp::builder()
        .size(360, 480)
        .mount(move || col![dialog(open, view)]);
    inside.expect_no_overflow();
    assert!(inside.button("Open").bounds().x1 <= 360.0);

    // Wider than it needs, the list ends where the path field does.
    let edges = |mut ui: TestApp| {
        let path = ui.by_role(Role::TextInput).bounds().x1;
        let lists = ui.semantics();
        let files = lists
            .iter()
            .rfind(|n| n.node.role() == Role::ListBox)
            .unwrap()
            .bounds
            .x1;
        assert_eq!(files, path);
    };
    edges(
        TestApp::builder()
            .size(800, 480)
            .mount(move || col![view()]),
    );
    let open = signal(true);
    edges(
        TestApp::builder()
            .size(800, 480)
            .mount(move || col![dialog(open, view).width(560.0)]),
    );
}

#[test]
fn every_view_takes_one_sided_limits_and_forms_and_tabs_take_padding() {
    let page = signal(0);
    let mut ui = TestApp::builder().size(600, 500).mount(move || {
        col![
            button("Wide").min_width(200.0),
            button("A rather long label that would be wider").max_width(120.0),
            button("Tall").min_height(60.0),
            col![button("Short")].max_height(20.0).test_id("short"),
            form![button("In a form").test_id("in-form")]
                .padding(Insets::new(24.0, 8.0, 24.0, 8.0))
                .test_id("form"),
            tab_control(page, vec![tab_item("Tab", button("On the page"))])
                .padding(Insets::uniform(16.0))
                .test_id("tabs"),
        ]
        .align(Alignment::Start)
    });
    assert_eq!(ui.button("Wide").bounds().width(), 200.0);
    let long = ui
        .button("A rather long label that would be wider")
        .bounds();
    assert_eq!(long.width(), 120.0);
    assert_eq!(ui.button("Tall").bounds().height(), 60.0);
    assert_eq!(ui.by_test_id("short").bounds().height(), 20.0);
    let (outer, inner) = (
        ui.by_test_id("form").bounds(),
        ui.by_test_id("in-form").bounds(),
    );
    assert_eq!((inner.x0 - outer.x0, inner.y0 - outer.y0), (24.0, 8.0));
    assert_eq!(outer.y1 - inner.y1, 8.0);
    let tabs = ui.by_test_id("tabs").bounds();
    let tab = ui.by_role(Role::Tab).name("Tab").bounds();
    assert!(
        tab.x0 >= tabs.x0 + 16.0 && tab.y0 >= tabs.y0 + 16.0,
        "{tab:?}"
    );
    let on = ui.button("On the page").bounds();
    assert!(on.x0 >= tabs.x0 + 16.0 && on.y1 <= tabs.y1 - 16.0, "{on:?}");
}

#[test]
fn a_labelled_box_takes_the_control_height_and_a_bare_one_does_not() {
    for (density, control) in [
        (Density::Compact, 26.0),
        (Density::Comfortable, 32.0),
        (Density::Touch, 44.0),
    ] {
        let on = signal(false);
        let picked = signal(0);
        let lit = signal(false);
        let bare = signal(false);
        let mut ui = TestApp::builder()
            .size(300.0, 300.0)
            .theme(Theme::sagui().density(density))
            .mount(move || {
                vstack((
                    checkbox("Check", on),
                    radio_button("Radio", 1, picked),
                    toggle_switch("Switch", lit),
                    checkbox("", bare).test_id("bare"),
                ))
                .spacing(0.0)
            });
        for (role, name) in [
            (Role::CheckBox, "Check"),
            (Role::RadioButton, "Radio"),
            (Role::Switch, "Switch"),
        ] {
            let row = ui.by_role(role).name(name).bounds();
            assert_eq!(row.height(), control, "{role:?} at {density:?}");
        }
        // The whole row is the target, not only the box.
        let row = ui.by_role(Role::Switch).name("Switch").bounds();
        ui.click_at(Point::new(row.x0 + 2.0, row.y1 - 1.0));
        assert!(lit.get());
        if density != Density::Touch {
            assert!(ui.by_test_id("bare").bounds().height() < control);
        }
    }
}

#[test]
fn a_radio_button_reports_the_users_choice() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let picked = signal(1u32);
    let said = Rc::new(RefCell::new(Vec::new()));
    let log = said.clone();
    let mut ui = sagui::headless::TestApp::builder()
        .size(300, 200)
        .mount(move || {
            let (a, b) = (log.clone(), log.clone());
            col![
                radio_button("One", 1u32, picked).on_change(move |v| a.borrow_mut().push(v)),
                radio_button("Two", 2u32, picked)
                    .on_change_with(move |v, _| b.borrow_mut().push(v)),
            ]
        });
    ui.radio("Two").click();
    assert_eq!(*said.borrow(), [2]);
    ui.radio("Two").click();
    assert_eq!(*said.borrow(), [2], "it was chosen already");
    ui.radio("One")
        .perform(sagui::core::accesskit::Action::Click);
    assert_eq!(*said.borrow(), [2, 1]);
    picked.set(2);
    ui.pump_frame();
    assert_eq!(*said.borrow(), [2, 1], "not the application's own writes");
}

#[test]
fn a_calendar_reports_the_users_choice() {
    use sagui::core::accesskit::Action;
    use std::cell::RefCell;
    use std::rc::Rc;
    let picked = signal(SimpleDate::new(2026, 3, 10));
    let said = Rc::new(RefCell::new(Vec::new()));
    let log = said.clone();
    let mut ui = sagui::headless::TestApp::builder()
        .size(400, 400)
        .mount(move || {
            let log = log.clone();
            calendar(picked).on_change(move |d| log.borrow_mut().push(d.day))
        });
    let day = |ui: &mut sagui::headless::TestApp, name: &str| {
        ui.by_role(Role::GridCell).name(name).perform(Action::Click);
    };
    day(&mut ui, "Thursday, 12 March 2026");
    assert_eq!(*said.borrow(), [12]);
    day(&mut ui, "Thursday, 12 March 2026");
    assert_eq!(*said.borrow(), [12], "it was chosen already");
    ui.by_role(Role::GridCell)
        .name("Thursday, 12 March 2026")
        .perform(Action::Focus);
    ui.press_key(Key::Right, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*said.borrow(), [12, 13]);
    picked.set(SimpleDate::new(2026, 3, 20));
    ui.pump_frame();
    assert_eq!(*said.borrow(), [12, 13], "not the application's own writes");

    let got = Rc::new(RefCell::new(None));
    let log = got.clone();
    let mut ui = sagui::headless::TestApp::builder()
        .size(400, 400)
        .mount(move || {
            let log = log.clone();
            calendar(picked).on_change_with(move |d, _| *log.borrow_mut() = Some(d))
        });
    day(&mut ui, "Monday, 2 March 2026");
    assert_eq!(*got.borrow(), Some(SimpleDate::new(2026, 3, 2)));
}

#[test]
fn a_splitter_reports_a_drag_when_it_ends_and_each_key() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let ratio = signal(0.5);
    let said = Rc::new(RefCell::new(Vec::new()));
    let log = said.clone();
    let mut ui = sagui::headless::TestApp::builder()
        .size(601, 200)
        .mount(move || {
            let log = log.clone();
            hsplitter(ratio, label("a"), label("b"))
                .on_change(move |first| log.borrow_mut().push(f64::round(first)))
        });
    ui.press_at(Point::new(300., 100.));
    ui.move_to(Point::new(350., 100.));
    ui.move_to(Point::new(400., 100.));
    assert!(said.borrow().is_empty(), "not while it is dragged");
    ui.release_at(Point::new(400., 100.));
    assert_eq!(*said.borrow(), [400.]);
    // A press which moves nothing changes nothing.
    ui.click_at(Point::new(400., 100.));
    assert_eq!(*said.borrow(), [400.]);
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::empty());
    assert_eq!(*said.borrow(), [400., 416.]);
    ratio.set(0.3);
    ui.pump_frame();
    assert_eq!(
        *said.borrow(),
        [400., 416.],
        "not the application's own writes"
    );
}
