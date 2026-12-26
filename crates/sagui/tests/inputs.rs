#![cfg(feature = "headless")]
//! Text, number and multiline inputs, and the form contract.

#[cfg(feature = "locale-pt-br")]
use sagui::core::localization::{Localization, Message, packs};
use sagui::widgets::form::{FormState, submit_button};
use sagui::{
    core::{
        accesskit::{Action, Invalid, Role},
        render::RenderCommand,
        style::Density,
    },
    headless::TestApp,
    prelude::*,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

const CTRL: Modifiers = Modifiers::CTRL;

fn select_all(ui: &mut TestApp) {
    ui.press_key(Key::Char('a'), CTRL);
}

/// Typed characters go to whatever has the focus, one event each.
fn type_into(ui: &mut TestApp, label: &str, text: &str) {
    ui.input(label).click();
    select_all(ui);
    ui.press_key(Key::Backspace, Modifiers::empty());
    for c in text.chars() {
        ui.type_text(&c.to_string());
    }
}

fn leave(ui: &mut TestApp) {
    ui.press_key(Key::Tab, Modifiers::empty());
}

fn description(ui: &mut TestApp, label: &str) -> Option<String> {
    ui.input(label)
        .resolve()
        .node
        .description()
        .map(str::to_owned)
}

/// Goes into the field and out again: "required" waits for that outside a form.
#[cfg(feature = "locale-pt-br")]
fn visit(ui: &mut TestApp, label: &str) {
    ui.input(label).click();
    // A press on the empty space under the fields.
    ui.click_at(Point::new(5.0, 250.0));
}

fn is_invalid(ui: &mut TestApp, label: &str) -> bool {
    ui.input(label).resolve().node.invalid() == Some(Invalid::True)
}

fn run_x(ui: &TestApp, text: &str) -> (f64, f64) {
    let runs = ui.text_runs();
    let run = runs
        .iter()
        .find(|r| r.text == text)
        .unwrap_or_else(|| panic!("{text:?} is not drawn"));
    (run.bounds.x0, run.bounds.x1)
}

// --- I01 ---

#[test]
fn decorations_sit_beside_the_text_and_pass_clicks_to_the_editor() {
    let price = signal(String::from("123"));
    let mut ui = TestApp::builder()
        .size(400, 100)
        .mount(|| col![text_input(price).label("Price").prefix("R$").suffix("kg")]);
    let (_, prefix_end) = run_x(&ui, "R$");
    let (value_start, value_end) = run_x(&ui, "123");
    let (suffix_start, _) = run_x(&ui, "kg");
    assert!(prefix_end < value_start && value_end < suffix_start);

    // A press on the prefix focuses the editor with the caret before the text.
    ui.input("Price").click();
    let (start, end) = run_x(&ui, "R$");
    let y = ui.input("Price").bounds().center().y;
    ui.click_at(Point::new((start + end) * 0.5, y));
    ui.input("Price").expect_focused();
    ui.type_text("0");
    assert_eq!(price.get(), "0123");
}

#[test]
fn a_button_inside_a_field_takes_its_own_clicks() {
    let text = signal(String::from("abc"));
    let presses = signal(0);
    let mut ui = TestApp::builder().size(400, 100).mount(|| {
        col![
            text_input(text)
                .label("Code")
                .end(button("Scan").on_click(move || presses.update(|n| *n += 1)))
        ]
    });
    ui.button("Scan").click();
    assert_eq!((presses.get(), text.get()), (1, "abc".to_owned()));
    ui.button("Scan").expect_focused();
}

#[test]
fn clear_and_show_are_named_buttons_and_clearing_is_a_user_edit() {
    let text = signal(String::from("abc"));
    let secret = signal(String::from("hunter2"));
    let changes = signal(Vec::new());
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        col![
            text_input(text)
                .label("Search")
                .clearable(true)
                .on_change(move |v| changes.update(|c| c.push(v))),
            password_input(secret).label("Password"),
        ]
    });
    ui.button("Clear").click();
    assert_eq!(text.get(), "");
    assert_eq!(changes.get(), [""]);
    ui.input("Search").expect_focused();
    assert!(!ui.drawn_texts().contains(&"hunter2"));
    ui.button("Show").click();
    // Secrets are redacted in recorded frames, so the button name tells the state.
    ui.button("Hide").expect_visible();
    ui.input("Password").expect_focused();
    ui.button("Hide").click();
    ui.button("Show").expect_visible();
}

// --- I02 ---

#[test]
fn read_only_text_can_be_copied_but_not_changed() {
    let text = signal(String::from("fixed"));
    let mut ui = TestApp::builder()
        .mount(|| col![text_input(text).label("Id").read_only(true).clearable(true)]);
    assert!(ui.input("Id").resolve().node.is_read_only());
    ui.input("Id").click();
    ui.input("Id").expect_focused();
    select_all(&mut ui);
    ui.type_text("x");
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.press_key(Key::Char('x'), CTRL);
    assert_eq!(text.get(), "fixed");
}

#[test]
fn length_is_counted_in_graphemes_and_shown() {
    let text = signal(String::new());
    let mut ui =
        TestApp::builder().mount(|| col![text_input(text).label("Tag").max_length(3).show_count()]);
    ui.input("Tag").click();
    // A family emoji is one character to the user.
    ui.type_text("a👨‍👩‍👧b");
    ui.type_text("c");
    assert_eq!(text.get(), "a👨‍👩‍👧b");
    assert!(ui.drawn_texts().contains(&"3/3"));
    // A long paste is cut, and a full field keeps its selection usable.
    select_all(&mut ui);
    ui.type_text("123456");
    assert_eq!(text.get(), "123");
}

#[test]
fn rejected_characters_are_dropped() {
    let text = signal(String::new());
    let mut ui = TestApp::builder().mount(|| {
        col![
            text_input(text)
                .label("Hex")
                .accept(|c| c.is_ascii_hexdigit())
        ]
    });
    ui.input("Hex").click();
    ui.type_text("a-1-zz-F");
    assert_eq!(text.get(), "a1F");
    select_all(&mut ui);
    // Nothing acceptable: the selection is not deleted.
    ui.type_text("z");
    assert_eq!(text.get(), "a1F");
}

// --- I03 ---

#[test]
fn a_mask_shows_literals_and_binds_only_what_was_typed() {
    let cpf = signal(String::new());
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        col![
            text_input(cpf)
                .label("CPF")
                .mask("000.000.000-00")
                .validate(|v| if v.len() == 11 {
                    Ok(())
                } else {
                    Err("Incomplete")
                }),
            text_input(signal(String::new())).label("Other"),
        ]
    });
    type_into(&mut ui, "CPF", "1114");
    assert_eq!(cpf.get(), "1114");
    assert!(ui.drawn_texts().contains(&"111.4"));
    assert!(is_invalid(&mut ui, "CPF"), "incomplete input is visible");
    // Deleting next to a literal removes the digit before it.
    ui.press_key(Key::Left, Modifiers::empty());
    ui.press_key(Key::Backspace, Modifiers::empty());
    assert_eq!(cpf.get(), "114");
    ui.press_key(Key::Char('z'), CTRL);
    assert_eq!(cpf.get(), "1114");

    // Formatted and raw pastes give the same value.
    for pasted in ["111.444.777-35", "11144477735"] {
        select_all(&mut ui);
        ui.type_text(pasted);
        assert_eq!(cpf.get(), "11144477735", "{pasted}");
    }
    assert!(ui.drawn_texts().contains(&"111.444.777-35"));
    assert!(!is_invalid(&mut ui, "CPF"));
    ui.type_text("9");
    assert_eq!(cpf.get(), "11144477735", "the mask is full");

    cpf.set("123".into());
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"123"));
}

// --- I05 ---

#[test]
fn integers_have_no_range_unless_one_is_set() {
    let port = signal(8080_u16);
    let level = signal(3_u8);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        col![
            number_input(port).label("Port").grouping(false),
            number_input(level).label("Level"),
        ]
    });
    assert!(ui.drawn_texts().contains(&"8080"));
    type_into(&mut ui, "Port", "65000");
    assert_eq!(port.get(), 65000);
    type_into(&mut ui, "Level", "300");
    leave(&mut ui);
    assert_eq!(level.get(), 3, "refused: the value from before typing");
    assert!(is_invalid(&mut ui, "Level"));
    assert_eq!(
        description(&mut ui, "Level").as_deref(),
        Some("Must be at most 255")
    );
    assert!(ui.drawn_texts().contains(&"300"), "nothing is clamped");
}

#[test]
fn only_an_optional_number_can_be_left_empty() {
    let age = signal(Some(30_i32));
    let count = signal(7_i64);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        col![
            number_input(age).label("Age"),
            number_input(count).label("Count"),
        ]
    });
    type_into(&mut ui, "Age", "");
    leave(&mut ui);
    assert_eq!(age.get(), None);
    ui.input("Age").expect_value("");
    type_into(&mut ui, "Count", "");
    leave(&mut ui);
    assert_eq!(count.get(), 7);
    ui.input("Count").expect_value("7");
}

#[test]
fn a_typed_number_out_of_range_is_an_error_and_the_buttons_clamp() {
    let size = signal(5_i32);
    let saved = signal(0);
    let state = FormState::new();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        form![
            number_input(size).label("Size").range(1, 50),
            submit_button("Save"),
        ]
        .state(state.clone())
        .on_submit(move || saved.update(|n| *n += 1))
    });
    type_into(&mut ui, "Size", "90");
    ui.button("Save").click();
    assert_eq!((size.get(), saved.get()), (90, 0));
    assert!(!state.is_valid());
    assert_eq!(
        description(&mut ui, "Size").as_deref(),
        Some("Must be at most 50")
    );
    ui.input("Size").perform(Action::Increment);
    assert_eq!(size.get(), 50);
    ui.button("Save").click();
    assert_eq!(saved.get(), 1);
}

#[cfg(feature = "locale-pt-br")]
#[test]
fn numbers_follow_the_separators_of_the_locale() {
    let price = signal(1_234_567.5_f64);
    let mut ui = TestApp::builder()
        .size(400, 200)
        .locale(packs::brazilian_portuguese())
        .mount(|| {
            col![
                number_input(price).label("Price").decimals(2).prefix("R$"),
                button("next"),
            ]
        });
    assert!(ui.drawn_texts().contains(&"1.234.567,50"));
    ui.input("Price").click();
    assert!(
        ui.drawn_texts().contains(&"1234567,50"),
        "plain while editing"
    );
    type_into(&mut ui, "Price", "2.000,25");
    leave(&mut ui);
    assert_eq!(price.get(), 2000.25);
    assert!(ui.drawn_texts().contains(&"2.000,25"));
}

#[test]
fn a_misplaced_thousands_separator_is_not_read_as_a_number() {
    let value = signal(3.0_f64);
    let mut ui = TestApp::builder().mount(|| col![number_input(value).label("N").decimals(1)]);
    type_into(&mut ui, "N", "1,5");
    leave(&mut ui);
    assert_ne!(value.get(), 15.0);
}

// --- I06 ---

#[test]
fn a_multiline_box_grows_between_its_row_limits() {
    let notes = signal(String::new());
    let mut ui = TestApp::builder().size(400, 600).mount(|| {
        col![
            multi_line_text_box(notes)
                .rows(2, 4)
                .max_length(20)
                .show_count()
                .accessible_label("Notes")
        ]
    });
    let height = |ui: &mut TestApp| {
        ui.by_role(Role::MultilineTextInput)
            .name("Notes")
            .bounds()
            .height()
    };
    let two = height(&mut ui);
    notes.set("1\n2\n3".into());
    ui.pump_frame();
    let three = height(&mut ui);
    notes.set("1\n2\n3\n4\n5\n6".into());
    ui.pump_frame();
    let six = height(&mut ui);
    assert!(two < three && three < six);
    assert!(
        ((six - two) - 2.0 * (three - two)).abs() < 0.01,
        "capped at 4"
    );
    assert!(ui.drawn_texts().contains(&"11/20"));
}

// --- I13 ---

/// A custom control made of public views only.
fn stars(value: RwSignal<u8>) -> impl View {
    button("Add a star").on_click(move || value.update(|n| *n += 1))
}

#[test]
fn a_custom_control_joins_a_form() {
    let rating = signal(0_u8);
    let saved = signal(0);
    let state = FormState::new();
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        form![
            form_field(rating, stars(rating))
                .label("Rating")
                .required_when(|n| *n == 0),
            submit_button("Save"),
        ]
        .state(state.clone())
        .on_submit(move || saved.update(|n| *n += 1))
    });
    assert!(!state.is_valid());
    ui.button("Save").click();
    ui.button("Add a star").expect_focused();
    ui.expect_text("This field is required");
    ui.button("Add a star").click();
    assert!(state.dirty());
    ui.button("Save").click();
    assert_eq!(saved.get(), 1);
    state.reset();
    ui.pump_frame();
    assert_eq!(rating.get(), 0);
    assert!(!state.dirty());
}

#[test]
fn a_form_finds_controls_mounted_later_and_forgets_removed_ones() {
    let extra = signal(false);
    let company = signal(String::new());
    let name = signal(String::new());
    let saved = signal(0);
    let state = FormState::new();
    let mut ui = TestApp::builder().size(400, 500).mount(|| {
        form![
            when(extra, move || text_input(company)
                .label("Company")
                .required()),
            text_input(name).label("Name").required(),
            submit_button("Save"),
        ]
        .state(state.clone())
        .on_submit(move || saved.update(|n| *n += 1))
    });
    name.set("Ada".into());
    ui.pump_frame();
    assert!(state.is_valid());

    extra.set(true);
    ui.pump_frame();
    assert!(!state.is_valid());
    assert!(!is_invalid(&mut ui, "Company"), "not touched yet");
    name.set(String::new());
    ui.pump_frame();
    ui.button("Save").click();
    // Declared order follows what is on screen, not when it joined.
    ui.input("Company").expect_focused();
    assert_eq!(saved.get(), 0);
    ui.input("Company").fill("Sagui");
    assert!(state.dirty());

    extra.set(false);
    name.set("Ada".into());
    ui.pump_frame();
    assert!(state.is_valid());
    ui.button("Save").click();
    assert_eq!(saved.get(), 1);
}

#[test]
fn a_checkbox_without_decorations_joins_late_too() {
    let extra = signal(false);
    let agreed = signal(false);
    let state = FormState::new();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| form![when(extra, move || checkbox("Agree", agreed))].state(state.clone()));
    extra.set(true);
    ui.pump_frame();
    ui.checkbox("Agree").check();
    assert!(state.dirty());
}

// --- I14 ---

#[cfg(feature = "locale-pt-br")]
#[test]
fn built_in_and_message_errors_follow_the_locale() {
    let mut ui = TestApp::builder()
        .size(400, 300)
        .locale(packs::brazilian_portuguese())
        .mount(|| {
            col![
                text_input(signal(String::new()))
                    .label("Nome")
                    .validate(|_| Err(Message::Required)),
                text_input(signal(String::new()))
                    .label("Código")
                    .validate(|_| Err(ValidationError::localized(|l: &Localization| {
                        format!("locale {}", l.formats().language_tag)
                    }))),
            ]
        });
    visit(&mut ui, "Nome");
    ui.expect_text("Este campo é obrigatório");
    ui.expect_text("locale pt-BR");
}

#[test]
fn required_is_marked_in_words() {
    let mut ui = TestApp::builder()
        .mount(|| col![text_input(signal(String::new())).label("Name").required()]);
    ui.expect_text("Name");
    ui.expect_text("(required)");
    assert!(ui.input("Name").resolve().node.is_required());
}

type Replies = Rc<RefCell<Vec<(String, ValidationReply)>>>;

#[test]
fn an_async_check_is_debounced_blocks_submit_and_ignores_stale_answers() {
    let name = signal(String::new());
    let saved = signal(0);
    let replies: Replies = Rc::default();
    let state = FormState::new();
    let asked = replies.clone();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        form![
            text_input(name)
                .label("Name")
                .required()
                .validate_async(move |value, reply| {
                    asked.borrow_mut().push((value.clone(), reply));
                }),
            submit_button("Save"),
        ]
        .state(state.clone())
        .on_submit(move || saved.update(|n| *n += 1))
    });
    let settle = Duration::from_millis(400);
    ui.input("Name").click();
    ui.type_text("a");
    ui.type_text("d");
    assert!(replies.borrow().is_empty(), "debounced");
    assert!(state.pending());
    ui.expect_text("Checking…");
    ui.advance_time(settle);
    assert_eq!(replies.borrow().len(), 1);
    let (value, first) = replies.borrow_mut().remove(0);
    assert_eq!(value, "ad");

    ui.type_text("a");
    ui.advance_time(settle);
    first.fail("Name taken");
    ui.advance_time(Duration::ZERO);
    assert!(state.pending(), "the answer is about an old value");
    ui.button("Save").click();
    assert_eq!(saved.get(), 0);

    let (_, second) = replies.borrow_mut().remove(0);
    second.fail("Name taken");
    ui.advance_time(Duration::ZERO);
    assert!(!state.pending());
    assert_eq!(description(&mut ui, "Name").as_deref(), Some("Name taken"));
    ui.button("Save").click();
    assert_eq!(saved.get(), 0);

    type_into(&mut ui, "Name", "grace");
    // Submission does not wait for the delay.
    ui.button("Save").click();
    let (value, third) = replies.borrow_mut().pop().expect("checked at once");
    assert_eq!(value, "grace");
    third.ok();
    ui.advance_time(Duration::ZERO);
    ui.button("Save").click();
    assert_eq!(saved.get(), 1);
}

// --- V03 / N05 ---

#[test]
fn inputs_take_their_sizes_from_the_theme() {
    let theme = Theme::sagui().configure(|t| {
        t.input.height = 60.0;
        t.input.padding_x = 30.0;
        t.typography.body.size = 20.0;
        t.typography.label.line_height = 40.0;
        t.metrics.gap_label = 12.0;
    });
    let mut ui = TestApp::builder().size(600, 600).theme(theme).mount(|| {
        col![
            text_input(signal(String::from("one"))).label("A"),
            password_input(signal(String::new())),
            number_input(signal(1)),
        ]
    });
    let field = ui.input("A").bounds();
    assert_eq!(field.height(), 40.0 + 12.0 + 60.0);
    let runs = ui.text_runs();
    let text = runs.iter().find(|r| r.text == "one").unwrap();
    assert_eq!(text.bounds.x0, field.x0 + 30.0);
}

#[cfg(all(feature = "derive", feature = "locale-pt-br"))]
#[test]
fn the_derived_required_rule_follows_the_locale() {
    #[derive(Form)]
    struct Account {
        #[form(required)]
        name: String,
    }
    let account = signal(Account {
        name: String::new(),
    });
    let mut ui = TestApp::builder()
        .locale(packs::brazilian_portuguese())
        .mount(|| {
            col![
                text_input(signal(String::new()))
                    .label("Nome")
                    .validation_error(move || account.with(|a| a.field_error("name")))
            ]
        });
    visit(&mut ui, "Nome");
    ui.expect_text("Este campo é obrigatório");
}

/// Outlines in the danger colour of the theme.
fn danger_outlines(ui: &TestApp) -> Vec<Rect> {
    let danger = Theme::default().colors.danger;
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::StrokeRoundedRect { rect, brush, .. } if *brush == danger.into() => {
                Some(rect.rect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn an_invalid_checkbox_marks_its_box_and_a_custom_control_only_says_why() {
    let agreed = ValidatedSignal::new(false, |on| if *on { Ok(()) } else { Err("Please agree") });
    let state = FormState::new();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .theme(Theme::default())
        .mount(|| {
            form![
                checkbox("Agree to the terms", &agreed),
                form_field(signal(0_u8), button("Rate"))
                    .label("Rating")
                    .validate(|_| Err("Rate it")),
                submit_button("Save"),
            ]
            .state(state.clone())
        });
    ui.button("Save").click();
    ui.expect_text("Please agree");
    ui.expect_text("Rate it");
    let outlines = danger_outlines(&ui);
    assert_eq!(outlines.len(), 1, "{outlines:?}");
    assert!(outlines[0].width() <= 20.0, "only the box: {outlines:?}");
}

// --- review decisions ---

#[test]
fn show_is_a_tab_stop_and_clear_is_not() {
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        col![
            text_input(signal(String::from("abc")))
                .label("Search")
                .clearable(true),
            password_input(signal(String::from("hunter2"))).label("Password"),
            button("next"),
        ]
    });
    ui.input("Search").click();
    leave(&mut ui);
    ui.input("Password").expect_focused();
    leave(&mut ui);
    ui.button("Show").expect_focused();
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.button("Hide").expect_focused();
    ui.press_key(Key::Space, Modifiers::empty());
    ui.button("Show").expect_focused();
    leave(&mut ui);
    ui.button("next").expect_focused();
}

#[test]
fn pressing_show_keeps_the_caret_or_puts_it_at_the_end() {
    let secret = signal(String::from("hunter2"));
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| col![password_input(secret).label("Password"), button("next")]);
    // Never focused: typing afterwards adds to the password.
    ui.button("Show").click();
    ui.input("Password").expect_focused();
    ui.type_text("!");
    assert_eq!(secret.get(), "hunter2!");
    // While typing: the caret stays where it is.
    ui.press_key(Key::Home, Modifiers::empty());
    ui.button("Hide").click();
    ui.type_text("x");
    assert_eq!(secret.get(), "xhunter2!");
    // After leaving: at the end again.
    ui.button("next").click();
    ui.button("Show").click();
    ui.type_text("?");
    assert_eq!(secret.get(), "xhunter2!?");
}

#[test]
fn a_custom_control_can_be_styled_by_its_invalid_state() {
    let stars = signal(0_u8);
    let invalid = Rc::new(RefCell::new(None));
    let seen = invalid.clone();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        let field = form_field(stars, button("Rate"))
            .label("Rating")
            .validate(move |n| if *n > 0 { Ok(()) } else { Err("Rate it") });
        *seen.borrow_mut() = Some(field.invalid());
        form![field, submit_button("Save")]
    });
    let invalid = invalid.borrow().unwrap();
    assert!(!invalid.get_untracked(), "not before it was touched");
    ui.button("Save").click();
    assert!(invalid.get_untracked());
    stars.set(3);
    ui.pump_frame();
    assert!(!invalid.get_untracked());
}

#[cfg(feature = "locale-pt-br")]
#[test]
fn a_validated_signal_can_name_a_message() {
    let name = ValidatedSignal::new(String::new(), |_: &String| Err(Message::Required));
    let mut ui = TestApp::builder()
        .locale(packs::brazilian_portuguese())
        .mount(|| col![text_input(&name).label("Nome")]);
    visit(&mut ui, "Nome");
    ui.expect_text("Este campo é obrigatório");
}

#[test]
fn a_touch_stepper_is_pressed_across_the_height_of_the_field() {
    let value = signal(5);
    let mut ui = TestApp::builder()
        .size(400, 200)
        .theme(Theme::default().density(Density::Touch))
        .mount(|| col![number_input(value).label("N")]);
    let field = ui.input("N").bounds();
    let right = field.x1;
    // The top corner, outside the drawn button.
    ui.click_at(Point::new(right - 2.0, field.y1 - 43.0));
    assert_eq!(value.get(), 6);
    ui.click_at(Point::new(right - 87.0, field.y1 - 1.0));
    assert_eq!(value.get(), 5);
}

#[test]
fn a_read_only_number_has_no_buttons() {
    let value = signal(5);
    let mut ui = TestApp::builder()
        .size(400, 200)
        .mount(|| col![number_input(value).label("N").read_only(true)]);
    let field = ui.input("N").bounds();
    ui.click_at(Point::new(field.x1 - 10.0, field.y1 - 16.0));
    assert_eq!(value.get(), 5);
}

#[test]
fn prose_wraps_and_code_does_not() {
    let long = "word ".repeat(40);
    let mut ui = TestApp::builder().size(500, 600).mount(|| {
        col![
            multi_line_text_box(signal(long.clone()))
                .rows(1, 20)
                .accessible_label("Prose"),
            code_box(signal(long.clone()))
                .rows(1, 20)
                .accessible_label("Code"),
            code_box(signal(long.clone()))
                .rows(1, 20)
                .word_wrap(true)
                .accessible_label("Wrapped code"),
        ]
    });
    let mut height = |name: &str| {
        ui.by_role(Role::MultilineTextInput)
            .name(name)
            .bounds()
            .height()
    };
    assert!(height("Prose") > height("Code") * 2.0);
    assert!(height("Wrapped code") > height("Code") * 2.0);
}

mod suggestions {
    use sagui::{
        core::{
            accesskit::{Action, ActionData, ActionRequest, Role, TreeId},
            event::{Key, Modifiers},
        },
        headless::TestApp,
        prelude::*,
        widgets::{Query, Reply, remote},
    };
    use std::{cell::RefCell, rc::Rc};

    const NONE: Modifiers = Modifiers::empty();

    fn options(ui: &mut TestApp) -> Vec<String> {
        ui.semantics()
            .into_iter()
            .filter(|node| node.node.role() == Role::ListBoxOption)
            .map(|node| node.name().to_owned())
            .collect()
    }

    fn app(text: RwSignal<String>, sent: Rc<RefCell<Vec<String>>>) -> TestApp {
        let log = sent.clone();
        let changes = sent;
        TestApp::builder().size(320, 480).mount(move || {
            col![
                text_input(text)
                    .label("City")
                    .suggestions(signal(vec!["Porto", "Recife", "São Paulo", "Santos"]))
                    .on_change(move |value| changes.borrow_mut().push(value))
                    .on_submit(move || log.borrow_mut().push("submit".into())),
                text_input(signal(String::new())).label("Next"),
            ]
        })
    }

    #[test]
    fn typing_offers_matches_and_the_text_stays_free() {
        let text = signal(String::new());
        let sent: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut ui = app(text, sent.clone());
        ui.press_key(Key::Tab, NONE);
        assert!(!ui.has_open_popups());
        ui.type_text("sa");
        assert_eq!(options(&mut ui), ["São Paulo", "Santos"]);
        // Nothing is highlighted: Enter belongs to the input.
        ui.press_key(Key::Enter, NONE);
        assert_eq!(text.get(), "sa");
        assert!(!ui.has_open_popups());
        assert_eq!(sent.borrow().last().unwrap(), "submit");
        ui.type_text("x");
        assert!(!ui.has_open_popups(), "nothing matches");
        assert_eq!(text.get(), "sax");
    }

    #[test]
    fn arrows_enter_the_list_and_enter_takes_a_suggestion() {
        let text = signal(String::new());
        let sent: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut ui = app(text, sent.clone());
        ui.press_key(Key::Tab, NONE);
        ui.type_text("s");
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Enter, NONE);
        assert_eq!(text.get(), "Santos");
        assert!(!ui.has_open_popups());
        assert_eq!(sent.borrow().last().unwrap(), "Santos", "the user's change");
        // The same one can be taken again.
        ui.press_key(Key::Backspace, NONE);
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Enter, NONE);
        assert_eq!(text.get(), "Santos");
        assert!(!sent.borrow().contains(&"submit".to_owned()));
    }

    #[test]
    fn escape_and_tab_leave_the_text_alone() {
        let text = signal(String::new());
        let mut ui = app(text, Rc::default());
        ui.press_key(Key::Tab, NONE);
        ui.type_text("p");
        ui.press_key(Key::Escape, NONE);
        assert!(!ui.has_open_popups());
        assert_eq!(text.get(), "p");
        ui.press_key(Key::Down, NONE);
        assert!(ui.has_open_popups(), "Down brings it back");
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Tab, NONE);
        assert!(!ui.has_open_popups());
        assert_eq!(text.get(), "p", "Tab takes nothing");
        let next = ui.by_role(Role::TextInput).name("Next").resolve().owner;
        assert_eq!(ui.focused(), Some(next));
    }

    #[test]
    fn a_click_takes_a_suggestion_and_the_focus_stays() {
        let text = signal(String::new());
        let mut ui = app(text, Rc::default());
        ui.press_key(Key::Tab, NONE);
        ui.type_text("rec");
        ui.by_role(Role::ListBoxOption).name("Recife").click();
        assert_eq!(text.get(), "Recife");
        assert!(!ui.has_open_popups());
        ui.type_text("!");
        assert_eq!(text.get(), "Recife!");
    }

    #[test]
    fn a_remote_source_suggests() {
        type Requests = Rc<RefCell<Vec<(Query, Reply<String>)>>>;
        let requests: Requests = Rc::default();
        let log = requests.clone();
        let text = signal(String::new());
        let mut ui = TestApp::builder().size(320, 480).mount(|| {
            let source =
                remote(move |query, reply| log.borrow_mut().push((query, reply))).min_chars(2);
            col![text_input(text).label("City").suggestions(source)]
        });
        ui.press_key(Key::Tab, NONE);
        ui.type_text("a");
        ui.advance_time(std::time::Duration::from_secs(1));
        assert!(requests.borrow().is_empty());
        ui.type_text("b");
        ui.advance_time(std::time::Duration::from_secs(1));
        let (query, reply) = requests.borrow_mut().pop().expect("a request");
        assert_eq!(query.text, "ab");
        reply.page(vec!["Abadia".into()], false);
        ui.run_tasks();
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Enter, NONE);
        assert_eq!(text.get(), "Abadia");
    }

    type Asked = Rc<RefCell<Vec<(Query, Reply<String>)>>>;

    fn wait(ui: &mut TestApp) {
        ui.advance_time(std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_remote_source_is_not_asked_until_the_user_wants_it() {
        let asked: Asked = Rc::default();
        let log = asked.clone();
        let text = signal(String::new());
        let mut ui = TestApp::builder().size(320, 480).mount(|| {
            let source = remote(move |query, reply| log.borrow_mut().push((query, reply)));
            col![text_input(text).label("City").suggestions(source)]
        });
        let texts = || -> Vec<String> { asked.borrow().iter().map(|a| a.0.text.clone()).collect() };
        wait(&mut ui);
        ui.press_key(Key::Tab, NONE);
        wait(&mut ui);
        assert!(texts().is_empty(), "mount and focus ask nothing");

        // Typed and taken back before the pause: still nothing.
        ui.type_text("a");
        ui.press_key(Key::Backspace, NONE);
        wait(&mut ui);
        assert!(texts().is_empty(), "empty text asks nothing");

        ui.type_text("a");
        ui.type_text("b");
        wait(&mut ui);
        assert_eq!(texts(), ["ab"], "one request once typing pauses");
        let reply = asked.borrow_mut().pop().unwrap().1;
        reply.page(vec!["Abadia".into()], false);
        ui.run_tasks();
        assert_eq!(options(&mut ui), ["Abadia"]);

        // Closing and opening again shows what was loaded.
        ui.press_key(Key::Escape, NONE);
        ui.press_key(Key::Down, NONE);
        wait(&mut ui);
        assert_eq!(options(&mut ui), ["Abadia"]);
        assert!(texts().is_empty());

        // Emptied, the list closes without a request; Down asks for everything.
        ui.press_key(Key::Backspace, NONE);
        ui.press_key(Key::Backspace, NONE);
        wait(&mut ui);
        assert!(texts().is_empty());
        assert!(!ui.has_open_popups());
        ui.press_key(Key::Down, NONE);
        assert!(ui.has_open_popups());
        assert_eq!(texts(), [""], "at once");
    }

    fn set_value(ui: &mut TestApp, name: &str, value: &str) {
        let target = ui.by_role(Role::TextInput).name(name).resolve().id;
        ui.perform_accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: target,
            data: Some(ActionData::Value(value.into())),
        });
        ui.pump_frame();
    }

    #[test]
    fn assistive_technology_sets_the_text_without_opening_the_list() {
        let text = signal(String::new());
        let sent: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut ui = app(text, sent.clone());
        set_value(&mut ui, "City", "San");
        assert_eq!(text.get(), "San");
        assert_eq!(sent.borrow().last().unwrap(), "San");
        assert!(!ui.has_open_popups());
        // An open list would be about other text: it closes.
        ui.press_key(Key::Tab, NONE);
        ui.press_key(Key::Down, NONE);
        assert!(ui.has_open_popups());
        set_value(&mut ui, "City", "Rec");
        assert_eq!(text.get(), "Rec");
        assert!(!ui.has_open_popups());
    }

    #[test]
    fn a_disabled_or_read_only_input_offers_nothing() {
        let disabled = signal(false);
        let read_only = signal(false);
        let text = signal("Po".to_owned());
        let asked: Asked = Rc::default();
        let log = asked.clone();
        let mut ui = TestApp::builder().size(320, 480).mount(|| {
            let source = remote(move |query, reply| log.borrow_mut().push((query, reply)));
            col![
                text_input(text)
                    .label("City")
                    .suggestions(signal(vec!["Porto"]))
                    .disabled(disabled)
                    .read_only(read_only),
                text_input(signal(String::new()))
                    .label("Server")
                    .suggestions(source)
                    .disabled(true),
                text_input(signal(String::new()))
                    .label("Fixed")
                    .suggestions(signal(vec!["Porto"]))
                    .read_only(true),
            ]
        });
        // The disabled one cannot be reached, so its source is never asked.
        wait(&mut ui);
        assert!(asked.borrow().is_empty());
        ui.by_role(Role::TextInput).name("Fixed").click();
        ui.press_key(Key::Down, NONE);
        assert!(!ui.has_open_popups());

        // Turned read only or disabled with the list open: nothing is taken.
        for turn in [read_only, disabled] {
            ui.by_role(Role::TextInput).name("City").click();
            ui.press_key(Key::Down, NONE);
            assert!(ui.has_open_popups());
            turn.set(true);
            ui.pump_frame();
            if ui.has_open_popups() {
                ui.press_key(Key::Down, NONE);
                ui.press_key(Key::Enter, NONE);
            }
            assert_eq!(text.get(), "Po");
            ui.press_key(Key::Escape, NONE);
            turn.set(false);
            ui.pump_frame();
        }
    }
}

/// The reports of a change, whatever the value is.
fn reports<T: 'static>() -> (
    std::rc::Rc<std::cell::RefCell<Vec<T>>>,
    impl FnMut(T) + 'static,
) {
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = log.clone();
    (log, move |value| seen.borrow_mut().push(value))
}

#[test]
fn dragging_a_slider_reports_the_change() {
    use sagui::core::geometry::Point;
    let value = signal(0.0);
    let (log, report) = reports();
    let id_ref = sagui::core::tree::NodeRef::new();
    let mut app = sagui::headless::TestHarness::new(vstack((slider(value, 0.0, 100.0)
        .on_change(report)
        .bind_ref(id_ref.clone()),)));
    let id = id_ref.id().unwrap();
    let b = app.bounds_of(id);
    app.move_to(b.center());
    assert!(log.borrow().is_empty(), "moving over it is no change");
    app.drag(
        Point::new(b.x0 + 8.0, b.center().y),
        Point::new(b.x1 - 8.0, b.center().y),
    );
    assert_eq!(log.borrow().last(), Some(&value.get()));
    assert_eq!(value.get(), 100.0);
}

#[test]
fn dragging_a_range_slider_reports_the_change() {
    use sagui::core::geometry::Point;
    let value = signal((0.0, 100.0));
    let (log, report) = reports();
    let id_ref = sagui::core::tree::NodeRef::new();
    let mut app = sagui::headless::TestHarness::new(vstack((range_slider(value, 0.0, 100.0)
        .on_change(report)
        .bind_ref(id_ref.clone()),)));
    let id = id_ref.id().unwrap();
    let b = app.bounds_of(id);
    app.drag(
        Point::new(b.x0 + 8.0, b.center().y),
        Point::new(b.center().x, b.center().y),
    );
    assert!(value.get().0 > 20.0, "{:?}", value.get());
    assert_eq!(log.borrow().last(), Some(&value.get()));
}
