#![cfg(feature = "headless")]
use sagui::widgets::form::{FormState, reset_button, submit_button};
use sagui::{
    core::{
        accesskit::{Action, ActionData, ActionRequest, Invalid, TreeId},
        event::Event,
    },
    headless::TestApp,
    prelude::*,
};

#[test]
fn submit_validates_in_order_skips_hidden_and_resets() {
    let name = signal(String::new());
    let email = ValidatedSignal::new(String::new(), |s: &String| {
        if s.contains('@') {
            Ok(())
        } else {
            Err("Missing at sign".into())
        }
    });
    let accepts = signal(0);
    let state = FormState::new();
    let mut ui = TestApp::builder().size(400, 520).mount(|| {
        form![
            text_input(signal(String::new()))
                .label("Hidden")
                .required()
                .visible(false),
            text_input(signal(String::new()))
                .label("Disabled")
                .required()
                .enabled(false),
            text_input(name)
                .required()
                .label("Name")
                .hint("Use your full name"),
            text_input(&email).label("Email"),
            row![submit_button("Save"), reset_button("Clear")],
        ]
        .state(state.clone())
        .on_submit(move || accepts.update(|n| *n += 1))
    });
    ui.input("Name").expect_enabled();
    assert!(!state.dirty());
    assert!(!state.touched());
    let name_node = ui.input("Name").resolve();
    assert!(name_node.node.is_required());
    assert_eq!(name_node.node.description(), Some("Use your full name"));
    ui.button("Save").click();
    ui.input("Name").expect_focused();
    assert_eq!(accepts.get(), 0);
    assert!(state.touched());
    assert_eq!(
        ui.input("Name").resolve().node.invalid(),
        Some(Invalid::True)
    );
    assert!(ui.drawn_texts().contains(&"Missing at sign"));
    ui.input("Name").fill("Ada");
    assert!(state.dirty());
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.input("Email").expect_focused();
    ui.input("Email").fill("ada@example.com");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(accepts.get(), 1);
    ui.button("Save").click();
    assert_eq!(accepts.get(), 2);
    ui.button("Clear").click();
    assert!(!state.dirty());
    assert!(!state.touched());
    ui.input("Email").expect_value("");
    assert!(!ui.drawn_texts().contains(&"Missing at sign"));
}

#[test]
fn enter_respects_composition_and_scoped_handlers() {
    let outer = signal(0);
    let inner = signal(0);
    let change = signal(Vec::new());
    let text = signal(String::new());
    let title = signal(String::from("Name"));
    let mut ui = TestApp::builder().mount(|| {
        form![
            text_input(text)
                .label(title)
                .on_submit(move || inner.update(|n| *n += 1))
                .on_change(move |s| change.update(|v| v.push(s))),
        ]
        .on_submit(move || outer.update(|n| *n += 1))
    });
    title.set("Nome".to_owned());
    ui.input("Nome").click();
    ui.dispatch(Event::Ime(ImeEvent::Preedit {
        text: "a".into(),
        cursor: None,
    }));
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!((outer.get(), inner.get()), (0, 0));
    assert!(change.get().is_empty());
    ui.dispatch(Event::Ime(ImeEvent::Preedit {
        text: String::new(),
        cursor: None,
    }));
    ui.dispatch(Event::Ime(ImeEvent::Commit("á".into())));
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!((outer.get(), inner.get()), (0, 1));
    assert_eq!(change.get(), ["á"]);
    text.set("External".to_owned());
    ui.pump_frame();
    assert_eq!(change.get(), ["á"]);
    let id = ui.input("Nome").resolve().id;
    ui.perform_accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: Some(ActionData::Value("Accessible".into())),
    });
    assert_eq!(change.get(), ["á", "Accessible"]);
}

#[test]
fn projections_work_in_all_editors_and_passwords_are_redacted() {
    struct Record {
        name: String,
        secret: String,
        value: f64,
        checked: bool,
        notes: String,
    }
    let model = signal(Record {
        name: "Jane".into(),
        secret: String::new(),
        value: 0.,
        checked: false,
        notes: String::new(),
    });
    let submitted = signal(0);
    let mut ui = TestApp::builder().size(540, 620).mount(|| {
        col![
            text_input(field!(model.name)).label("User"),
            password_input(field!(model.secret))
                .label("Password")
                .on_submit(move || submitted.update(|n| *n += 1)),
            number_input(field!(model.value))
                .range(0., 10.)
                .clamp(true)
                .label("Score")
                .on_submit_with(move |_| submitted.update(|n| *n += 1)),
            checkbox("Ready", field!(model.checked)),
            multi_line_text_box(field!(model.notes)).accessible_label("Notes")
        ]
    });
    ui.input("User").fill("Grace");
    ui.input("Password").fill("very secret");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(submitted.get(), 1);
    assert!(!ui.dump().contains("very secret"));
    assert!(ui.input("Password").resolve().node.value().is_none());
    ui.input("Score").fill("24");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(submitted.get(), 2);
    ui.checkbox("Ready").check();
    ui.by_role(sagui::core::accesskit::Role::MultilineTextInput)
        .name("Notes")
        .fill("Write");
    ui.press_key(Key::Enter, Modifiers::empty());
    model.with(|r| {
        assert_eq!(r.name, "Grace");
        assert_eq!(r.secret, "very secret");
        assert_eq!(r.value, 10.);
        assert!(r.checked);
        assert_eq!(r.notes, "Write\n");
    });
}

#[test]
fn custom_binding_keeps_the_application_in_control() {
    let cents = signal(100);
    let dollars = Binding::new(
        move || cents.get() as f64 / 100.,
        move |v: f64| cents.set((v * 100.).round() as i32),
    );
    let mut ui = TestApp::builder().mount(|| number_input(dollars).decimals(2).label("Price"));
    ui.input("Price").fill("5.25");
    assert_eq!(cents.get(), 525);
}

#[test]
fn form_tracks_non_text_bindings_and_cleans_up_on_unmount() {
    let state = FormState::new();
    let ready = signal(false);
    let notes = signal(String::new());
    let mut ui = TestApp::builder().size(500, 440).mount(|| {
        form![
            checkbox("Ready", ready),
            multi_line_text_box(notes).accessible_label("Notes"),
            reset_button("Reset")
        ]
        .state(state.clone())
    });
    ui.checkbox("Ready").check();
    assert!(state.dirty() && state.touched());
    ui.by_role(sagui::core::accesskit::Role::MultilineTextInput)
        .name("Notes")
        .fill("Test");
    ui.button("Reset").click();
    assert!(!ready.get());
    assert!(notes.get().is_empty());
    assert!(!state.touched());
    assert!(!state.dirty());
    drop(ui);
    assert!(!state.touched());
}

#[test]
fn long_single_line_measurement_is_bounded_and_grapheme_aware() {
    use std::{cell::Cell, rc::Rc};
    #[derive(Clone)]
    struct Counting(Rc<Cell<usize>>);
    impl sagui::core::render::TextMeasurer for Counting {
        fn measure_text(&self, t: &str, _: f64) -> Size {
            self.0.set(self.0.get() + t.len());
            Size::new(t.chars().count() as f64 * 8., 15.)
        }
    }
    let units = Rc::new(Cell::new(0));
    let data = signal("a".repeat(8192));
    let mut ui = TestApp::builder()
        .text_measurer(Counting(units.clone()))
        .mount(|| text_input(data).label("Long"));
    assert!(units.get() < 8192 * 34, "measured {} bytes", units.get());
    ui.input("Long").fill("á😀");
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.press_key(Key::Left, Modifiers::SHIFT);
    ui.press_key(Key::Delete, Modifiers::empty());
    assert!(data.get().is_empty());
}

#[test]
fn reveal_still_hides_password_from_headless_capture() {
    let mut ui = TestApp::builder()
        .size(300, 160)
        .mount(|| col![password_input(signal("placeholder_secret".to_owned())).label("Code")]);
    let bounds = ui.input("Code").bounds();
    ui.click_at(Point::new(bounds.x1 - 12., bounds.y1 - 15.));
    assert!(ui.drawn_texts().contains(&"Hide"));
    assert!(!ui.dump().contains("placeholder_secret"));
    assert!(!format!("{:?}", ui.smoke_capture()).contains("placeholder_secret"));
}

#[test]
fn edit_callbacks_cover_clear_paste_history_and_context_commands() {
    let changes = signal(Vec::new());
    let mut ui = TestApp::builder().size(460, 450).mount(|| {
        col![
            text_input(signal(String::new()))
                .label("Name")
                .clearable(true)
                .on_change(move |value| changes.update(|v| v.push(value)))
        ]
    });
    ui.input("Name").fill("First");
    let b = ui.input("Name").bounds();
    ui.click_at(Point::new(b.x1 - 10., b.y1 - 12.));
    ui.set_clipboard_text("Keyboard");
    ui.press_key(Key::Char('v'), Modifiers::CTRL);
    ui.press_key(Key::Char('z'), Modifiers::CTRL);
    ui.press_key(Key::Char('y'), Modifiers::CTRL);
    assert_eq!(changes.get(), ["First", "", "Keyboard", "", "Keyboard"]);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.set_clipboard_text("Popup");
    ui.right_click_at(b.center());
    ui.menu_item("Paste").click();
    ui.input("Name").expect_value("Popup");
    assert_eq!(changes.get().last().unwrap(), "Popup");
}

#[test]
fn direct_commit_matches_preedit_but_counts_as_one_user_change() {
    let count = signal(0);
    let mut ui = TestApp::builder().mount(|| {
        text_input(signal(String::new()))
            .label("IME")
            .on_change(move |_| count.update(|n| *n += 1))
    });
    ui.input("IME").click();
    ui.dispatch(Event::Ime(ImeEvent::Preedit {
        text: "日".into(),
        cursor: None,
    }));
    ui.dispatch(Event::Ime(ImeEvent::Commit("日".into())));
    assert_eq!(count.get(), 1);
    ui.dispatch(Event::Ime(ImeEvent::Preedit {
        text: "本".into(),
        cursor: None,
    }));
    ui.dispatch(Event::Ime(ImeEvent::Disabled));
    assert_eq!(count.get(), 1);
}

#[test]
fn narrow_character_wrap_never_splits_a_cluster_or_indexes_past_the_last_char() {
    let mut ui = TestApp::builder()
        .size(20, 130)
        .mount(|| multi_line_text_box(signal("á😃".to_owned())).word_wrap(true));
    ui.pump_frame();
    assert!(!ui.drawn_texts().contains(&"́"));
}
