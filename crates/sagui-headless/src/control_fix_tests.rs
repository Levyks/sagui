//! What the field holds and shows when the model keeps something else than what
//! was typed, and after a form reset.
use super::*;
use sagui_core::accesskit::Role;
use sagui_core::event::{Event, ImeEvent, Key, Modifiers};
use sagui_core::reactive::{Binding, RwSignal, ValidatedSignal, signal};
use sagui_widgets::{
    FormState, NumberValue, NumericUpDown, SimpleDate, SimpleTime, date_picker, form,
    numeric_up_down, reset_button, time_input, vstack,
};

const NONE: Modifiers = Modifiers::empty();
const CTRL: Modifiers = Modifiers::CTRL;

fn field<T: NumberValue>(view: NumericUpDown<T>) -> TestHarness {
    let mut ui = TestHarness::new(vstack((view,)));
    ui.press_key(Key::Tab, NONE);
    ui
}

/// Replaces the text of the focused field, one character at a time.
fn retype(ui: &mut TestHarness, text: &str) {
    ui.press_key(Key::Char('a'), CTRL);
    for c in text.chars() {
        ui.type_text(&c.to_string());
        ui.pump_frame();
    }
}

/// What is painted, which for a lone field is its text.
fn shown(ui: &TestHarness) -> String {
    ui.drawn_texts().join("|")
}

fn enter(ui: &mut TestHarness) {
    ui.press_key(Key::Enter, NONE);
    ui.pump_frame();
}

#[test]
fn an_f32_field_stores_what_is_typed() {
    for typed in ["1.15", "0.25", "0.15", "2.05", "1234.5"] {
        let value = signal(0.0f32);
        let mut ui = field(numeric_up_down(value).decimals(2).grouping(false));
        retype(&mut ui, typed);
        assert_eq!(shown(&ui), typed, "while typing");
        enter(&mut ui);
        assert_eq!(value.get(), typed.parse::<f32>().unwrap());
    }
    let value = signal(None::<f32>);
    let mut ui = field(numeric_up_down(value).decimals(2));
    retype(&mut ui, "1.15");
    assert_eq!(value.get(), Some(1.15));
}

#[test]
fn a_typed_bound_of_an_f32_range_applies_while_typing() {
    let value = signal(0.5f32);
    let mut ui = field(numeric_up_down(value).decimals(1).range(0.1, 0.7));
    retype(&mut ui, "0.7");
    assert_eq!(value.get(), 0.7);
    retype(&mut ui, "0.1");
    assert_eq!(value.get(), 0.1);
}

#[test]
fn integers_are_stored_exactly_or_refused() {
    let value = signal(0i64);
    let mut ui = field(numeric_up_down(value).grouping(false));
    for typed in [
        "9007199254740993",
        "-9223372036854775808",
        "9223372036854775807",
    ] {
        retype(&mut ui, typed);
        enter(&mut ui);
        assert_eq!(value.get().to_string(), typed);
    }
    retype(&mut ui, "9223372036854775808");
    enter(&mut ui);
    assert_eq!(value.get(), i64::MAX, "not a prefix of what was refused");
    assert!(
        shown(&ui).contains("9223372036854775808|"),
        "{}",
        shown(&ui)
    );

    let value = signal(7u8);
    let mut ui = field(numeric_up_down(value));
    retype(&mut ui, "256");
    enter(&mut ui);
    assert_eq!(value.get(), 7);
    assert!(shown(&ui).contains("256|"), "{}", shown(&ui));
}

#[test]
fn buttons_keys_and_wheel_step_an_f32_without_drift() {
    let value = signal(0.0f32);
    let mut ui = field(numeric_up_down(value).decimals(1).step(0.1));
    let at = ui.by_role(Role::SpinButton).center();
    for i in 0..10 {
        match i % 2 {
            0 => ui.press_key(Key::Up, NONE),
            _ => ui.wheel_at(at, 0.0, 40.0),
        }
        ui.pump_frame();
    }
    assert_eq!(value.get(), 1.0);
    assert_eq!(shown(&ui), "1.0");
}

/// A model that keeps multiples of five, at most 100, or refuses odd numbers.
fn lossy(kind: &str, stored: RwSignal<i32>) -> Binding<i32> {
    let write: fn(i32) -> Option<i32> = match kind {
        "rounds" => |v| Some((v + 2) / 5 * 5),
        "clamps" => |v| Some(v.min(100)),
        _ => |v| (v % 2 == 0).then_some(v),
    };
    Binding::new(
        move || stored.get(),
        move |v| {
            if let Some(v) = write(v) {
                stored.set(v);
            }
        },
    )
}

#[test]
fn a_lossy_model_leaves_typing_alone_and_shows_what_it_kept_after_enter_or_blur() {
    for (kind, typed, kept) in [
        ("rounds", "123", 125),
        ("clamps", "999", 100),
        ("refuses", "25", 2),
    ] {
        for blur in [false, true] {
            let stored = signal(0);
            let mut ui = TestHarness::new(vstack((
                numeric_up_down(lossy(kind, stored)),
                sagui_widgets::button("other"),
            )));
            ui.press_key(Key::Tab, NONE);
            retype(&mut ui, typed);
            assert!(
                shown(&ui).starts_with(typed),
                "{kind} typing: {}",
                shown(&ui)
            );
            if blur {
                ui.press_key(Key::Tab, NONE);
                ui.pump_frame();
            } else {
                enter(&mut ui);
            }
            assert_eq!(stored.get(), kept, "{kind}");
            assert!(
                shown(&ui).starts_with(&format!("{kept}|")),
                "{kind}: {}",
                shown(&ui)
            );
        }
    }
}

#[derive(Default)]
struct Order {
    quantity: i32,
}

#[test]
fn a_projected_field_is_read_back_at_once() {
    let order = signal(Order::default());
    let mut ui = field(numeric_up_down(
        order.slice(|o| &o.quantity, |o| &mut o.quantity),
    ));
    retype(&mut ui, "123");
    assert_eq!(shown(&ui), "123");
    enter(&mut ui);
    assert_eq!(order.with(|o| o.quantity), 123);
    assert_eq!(shown(&ui), "123");
}

#[test]
fn a_lossy_date_or_time_model_leaves_typing_alone() {
    let stored = signal(None::<SimpleDate>);
    let first_of_month = Binding::new(
        move || stored.get(),
        move |v: Option<SimpleDate>| stored.set(v.map(|d| SimpleDate::new(d.year, d.month, 1))),
    );
    let mut ui = TestHarness::new(vstack((date_picker(first_of_month),)));
    ui.press_key(Key::Tab, NONE);
    retype(&mut ui, "12/24/2026");
    assert_eq!(shown(&ui), "12/24/2026");
    enter(&mut ui);
    assert_eq!(shown(&ui), "12/01/2026");

    let stored = signal(None::<SimpleTime>);
    let whole_hours = Binding::new(
        move || stored.get(),
        move |v: Option<SimpleTime>| stored.set(v.map(|t| SimpleTime::new(t.hour, 0))),
    );
    let mut ui = TestHarness::new(vstack((time_input(whole_hours),)));
    ui.press_key(Key::Tab, NONE);
    for digit in ["0", "9", "4", "5"] {
        ui.type_text(digit);
        ui.pump_frame();
    }
    assert!(shown(&ui).starts_with("09|45"), "{}", shown(&ui));
    enter(&mut ui);
    assert!(shown(&ui).starts_with("09|00"), "{}", shown(&ui));
}

/// Types `text` into the only field, leaves it and presses Reset.
fn reject_then_reset<V: sagui_core::tree::View>(text: &str, view: V) -> (TestHarness, FormState) {
    let state = FormState::new();
    let mut ui = TestHarness::new(vstack((
        form((view, reset_button("Reset"))).state(state.clone()),
    )));
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Char('a'), CTRL);
    ui.type_text(text);
    ui.press_key(Key::Tab, NONE);
    ui.pump_frame();
    assert!(!state.is_valid(), "{text} was not rejected: {}", shown(&ui));
    ui.button("Reset").click();
    ui.pump_frame();
    (ui, state)
}

#[test]
fn reset_drops_rejected_text() {
    let (ui, state) = reject_then_reset("-1", numeric_up_down(signal(5u32)));
    assert!(state.is_valid());
    assert_eq!(shown(&ui), "5|Reset");
    let validated = ValidatedSignal::new(5u8, |_| Ok::<(), String>(()));
    let (ui, state) = reject_then_reset("999", numeric_up_down(&validated));
    assert!(state.is_valid());
    assert_eq!(shown(&ui), "5|Reset");
    let day = ValidatedSignal::new(None::<SimpleDate>, |_| Ok::<(), String>(()));
    let (ui, state) = reject_then_reset("99/99", date_picker(&day));
    assert!(state.is_valid());
    assert!(!shown(&ui).contains("99/99"), "{}", shown(&ui));
}

#[test]
fn reset_drops_a_half_typed_time() {
    for validated in [false, true] {
        let plain = signal(None::<SimpleTime>);
        let checked = ValidatedSignal::new(None::<SimpleTime>, |_| Ok::<(), String>(()));
        let input = if validated {
            time_input(&checked)
        } else {
            time_input(plain)
        };
        let (ui, state) = reject_then_reset("12", input);
        assert!(state.is_valid());
        assert!(shown(&ui).starts_with("--|--"), "{}", shown(&ui));
    }
}

#[test]
fn a_lossy_colour_model_leaves_the_hex_being_typed() {
    use sagui_core::color::Color;
    let stored = signal(Color::rgb(0, 0, 0));
    let coarse = Binding::new(
        move || stored.get(),
        move |c: Color| stored.set(Color::rgb(c.r & 0xF0, c.g & 0xF0, c.b & 0xF0)),
    );
    let mut ui =
        TestHarness::new(vstack((sagui_widgets::color_picker(coarse),))).with_size(600.0, 600.0);
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Enter, NONE);
    ui.pump_frame();
    let hex = |ui: &mut TestHarness| {
        ui.input("Hex color")
            .resolve()
            .node
            .value()
            .unwrap_or_default()
            .to_owned()
    };
    ui.input("Hex color").click();
    ui.press_key(Key::Char('a'), CTRL);
    for c in "#2563EB".chars() {
        ui.type_text(&c.to_string());
        ui.pump_frame();
    }
    assert_eq!(hex(&mut ui), "#2563EB");
    enter(&mut ui);
    assert_eq!(hex(&mut ui), "#2060E0");
}

#[test]
fn closing_a_dialog_closes_what_was_opened_from_it() {
    use sagui_core::command::action;
    use sagui_core::reactive::RwSignal;
    use sagui_widgets::{bottom_sheet, button, command_palette, dialog, popup};
    let outer = signal(false);
    let inner: [RwSignal<bool>; 4] = std::array::from_fn(|_| signal(false));
    let [child, sheet, pop, palette] = inner;
    let mut ui = TestHarness::new(vstack((
        button("open").on_click(move || outer.set(true)),
        dialog(outer, move || {
            vstack((
                popup(pop, button("anchor"), || button("in popup")),
                dialog(child, move || {
                    button("close all").on_click(move || outer.set(false))
                }),
                bottom_sheet(sheet, move || {
                    button("close all").on_click(move || outer.set(false))
                }),
                command_palette().open(palette).actions([action("Run")]),
            ))
        }),
    )))
    .with_size(500.0, 500.0);
    for (which, open) in inner.into_iter().enumerate() {
        outer.set(true);
        ui.pump_frame();
        open.set(true);
        ui.pump_frame();
        outer.set(false);
        ui.pump_frame();
        assert!(!open.get(), "number {which} stayed open");
        assert!(!ui.has_open_popups(), "number {which}");
    }
}

/// A text field with `text` in it, focused, the caret at the end.
fn text_field(multiline: bool, text: &str, max: usize) -> (TestHarness, RwSignal<String>) {
    use sagui_widgets::{multi_line_text_box, text_box};
    let value = signal(text.to_owned());
    let mut ui = if multiline {
        TestHarness::new(vstack((multi_line_text_box(value).max_length(max),)))
    } else {
        TestHarness::new(vstack((text_box(value).max_length(max),)))
    };
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::End, CTRL);
    ui.press_key(Key::End, NONE);
    (ui, value)
}

fn compose(ui: &mut TestHarness, text: &str) {
    ui.dispatch(Event::Ime(ImeEvent::Preedit {
        text: text.into(),
        cursor: None,
    }));
}

#[test]
fn a_commit_the_limit_refuses_takes_the_composed_text_out_of_the_value() {
    for multiline in [false, true] {
        let (mut ui, value) = text_field(multiline, "ab", 2);
        compose(&mut ui, "ni");
        ui.dispatch(Event::Ime(ImeEvent::Commit("x".into())));
        ui.pump_frame();
        assert_eq!(value.get(), "ab");
    }
}

#[test]
fn replace_text_during_a_composition_makes_one_step_of_both() {
    for multiline in [false, true] {
        let (mut ui, value) = text_field(multiline, "abc", 100);
        compose(&mut ui, "é");
        // The host's range is over the text with the composition in it.
        ui.dispatch(Event::ReplaceText {
            range: 1..5,
            text: "Z".into(),
            selection: (2, 2),
            composing: None,
        });
        assert_eq!(value.get(), "aZ");
        compose(&mut ui, "");
        assert_eq!(value.get(), "aZ", "the composition is over");
        ui.press_key(Key::Char('z'), CTRL);
        assert_eq!(value.get(), "abc");
        ui.press_key(Key::Char('y'), CTRL);
        assert_eq!(value.get(), "aZ");
    }
}

#[test]
fn replace_text_takes_any_range_a_host_sends() {
    let back = std::ops::Range { start: 5, end: 2 };
    let ranges = [0..0, 0..999, 999..1000, back, 2..4, 3..3];
    for range in ranges {
        for composing in [false, true] {
            let (mut ui, value) = text_field(false, "aé👨‍👩‍👧z", 100);
            if composing {
                compose(&mut ui, "漢字");
            }
            ui.dispatch(Event::ReplaceText {
                range: range.clone(),
                text: "🇧🇷".into(),
                selection: (999, 3),
                composing: Some(std::ops::Range { start: 998, end: 2 }),
            });
            compose(&mut ui, "x");
            compose(&mut ui, "");
            for _ in 0..4 {
                ui.press_key(Key::Char('z'), CTRL);
            }
            assert_eq!(value.get(), "aé👨‍👩‍👧z", "{range:?} composing {composing}");
        }
    }
}

#[test]
fn a_write_from_outside_leaves_the_caret_between_characters() {
    for (next, typed) in [("👨‍👩‍👧b", "👨‍👩‍👧Xb"), ("e\u{301}b", "e\u{301}Xb")]
    {
        for multiline in [false, true] {
            let (mut ui, value) = text_field(multiline, "ab", 100);
            ui.press_key(Key::Left, NONE);
            value.set(next.into());
            ui.pump_frame();
            ui.type_text("X");
            assert_eq!(value.get(), typed, "multiline {multiline}");
        }
    }
}

#[test]
fn a_splitter_in_a_column_is_as_tall_as_its_panes() {
    use sagui_widgets::{hsplitter, label};
    let ratio = signal(0.5);
    let mut ui = TestHarness::new(vstack((
        hsplitter(ratio, label("a"), label("b")),
        label("below"),
    )))
    .with_size(300.0, 300.0);
    for node in ui.semantics() {
        assert!(node.bounds.y1 < 100.0, "{:?}", node.bounds);
    }
    ratio.set(f64::NAN);
    ui.pump_frame();
    ui.expect_text("below");
}

#[test]
fn stepping_from_a_maximum_off_the_grid_returns_to_the_grid() {
    use sagui_core::accesskit::{Action, ActionRequest, Role, TreeId};
    use sagui_widgets::{range_slider, slider};
    let one = signal(9.0);
    let two = signal((3.0, 9.0));
    let count = signal(9);
    type Read = Box<dyn Fn() -> f64>;
    let views: [(TestHarness, Role, Read); 3] = [
        (
            TestHarness::new(vstack((slider(one, 0.0, 10.0).step(3.0),))),
            Role::Slider,
            Box::new(move || one.get()),
        ),
        (
            TestHarness::new(vstack((range_slider(two, 0.0, 10.0).step(3.0),))),
            Role::Slider,
            Box::new(move || two.get().1),
        ),
        (
            TestHarness::new(vstack((numeric_up_down(count).range(0, 10).step(3),))),
            Role::SpinButton,
            Box::new(move || f64::from(count.get())),
        ),
    ];
    for (mut ui, role, value) in views {
        // The range slider's second handle.
        ui.press_key(Key::Tab, NONE);
        if ui
            .semantics()
            .iter()
            .filter(|n| n.node.role() == role)
            .count()
            == 2
        {
            ui.press_key(Key::Tab, NONE);
        }
        for (key, expected) in [
            (Key::Up, 10.0),
            (Key::Down, 9.0),
            (Key::Up, 10.0),
            (Key::Down, 9.0),
            (Key::Down, 6.0),
        ] {
            ui.press_key(key, NONE);
            assert_eq!(value(), expected, "{role:?} {key:?}");
        }
        let target = ui
            .semantics()
            .iter()
            .rfind(|n| n.node.role() == role)
            .map(|n| n.id)
            .expect("a control");
        for (action, expected) in [
            (Action::Increment, 9.0),
            (Action::Increment, 10.0),
            (Action::Decrement, 9.0),
        ] {
            ui.perform_accessibility_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: target,
                data: None,
            });
            ui.pump_frame();
            assert_eq!(value(), expected, "{role:?} {action:?}");
        }
    }
}

#[test]
fn the_wheel_steps_a_number_back_to_the_grid() {
    let count = signal(10);
    let mut ui = TestHarness::new(vstack((numeric_up_down(count).range(0, 10).step(3),)));
    ui.press_key(Key::Tab, NONE);
    let id = ui.focused().expect("focus");
    let at = ui.center_of(id);
    ui.wheel_at(at, 0.0, -40.0);
    assert_eq!(count.get(), 9);
}
