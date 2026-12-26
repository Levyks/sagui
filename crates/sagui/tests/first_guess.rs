//! What people write before reading the documentation has to work.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

const WINDOW: u32 = 600;

fn width(wrap: fn(AnyView) -> AnyView, view: fn() -> AnyView) -> f64 {
    let mut ui = TestApp::builder()
        .size(WINDOW, 300)
        .mount(move || col![wrap(view())]);
    ui.by_test_id("x").resolve().bounds.width()
}

fn rows() -> AnyView {
    virtual_list(signal(vec!["a", "b"]), |r: Row<&'static str>| {
        row![
            text(move || r.with(|s| s.to_string())).flex(1),
            button("Delete")
        ]
    })
    .key(|s| *s)
    .test_id("x")
    .height(100.0)
    .boxed()
}

fn entry() -> AnyView {
    text_input(signal(String::new())).test_id("x").boxed()
}

fn short() -> AnyView {
    button("Save").test_id("x").boxed()
}

fn once(v: AnyView) -> impl Fn() -> AnyView {
    let v = std::cell::RefCell::new(Some(v));
    move || v.borrow_mut().take().unwrap()
}

type Wrap = fn(AnyView) -> AnyView;
const WRAPPERS: [(&str, Wrap); 10] = [
    ("stack!", |v| stack![v, text("Nothing here.")].boxed()),
    ("hidden layer", |v| {
        stack![v, show(|| false, text("Nothing"))].boxed()
    }),
    ("show", |v| show(|| true, v).boxed()),
    ("when", |v| when(|| true, once(v)).boxed()),
    ("either", |v| either(|| true, v, text("b")).boxed()),
    ("tooltip", |v| tooltip(v, "tip").boxed()),
    ("drop_zone", |v| drop_zone(v).boxed()),
    ("border", |v| border(v).boxed()),
    ("toast_host", |v| toast_host(toasts(), v).boxed()),
    ("two of them", |v| show(|| true, stack![border(v)]).boxed()),
];

#[test]
fn a_wrapper_keeps_the_width_of_what_it_wraps() {
    for (name, wrap) in WRAPPERS {
        assert_eq!(width(wrap, rows), f64::from(WINDOW), "list in {name}");
        assert_eq!(width(wrap, entry), f64::from(WINDOW), "input in {name}");
    }
}

#[test]
fn a_wrapper_of_something_short_stays_short() {
    for (name, wrap) in WRAPPERS {
        assert!(width(wrap, short) < 200.0, "button in {name}");
    }
}

#[test]
fn a_wrapper_can_still_be_told_its_width() {
    assert!(width(|v| stack![v].hug_width().boxed(), entry) < 400.0);
    assert_eq!(width(|v| stack![v].width(200.0).boxed(), entry), 200.0);
    // Only the branch on show counts.
    let wide = width(
        |v| {
            either(
                || false,
                text_input(signal(String::new())),
                col![v.fill_width()],
            )
            .boxed()
        },
        short,
    );
    assert!(wide < 200.0);
}

fn middle(ui: &mut TestApp, name: &str) -> f64 {
    ui.by_test_id(name).resolve().bounds.center().y
}

fn labelled() -> AnyView {
    text_input(signal(String::new()))
        .label("Task")
        .test_id("field")
        .flex(1)
        .boxed()
}

#[test]
fn a_button_stands_beside_the_box_of_a_labelled_field() {
    let mut by_hand = TestApp::builder().size(WINDOW, 200).mount(|| {
        row![
            labelled(),
            button("Add").test_id("b"),
            text("or").test_id("t")
        ]
        .align_controls()
    });
    let mut ui = TestApp::builder().size(WINDOW, 200).mount(|| {
        col![
            row![
                labelled(),
                button("Add").test_id("b"),
                text("or").test_id("t")
            ],
            text("below").test_id("below")
        ]
    });
    let (b, t) = (middle(&mut ui, "b"), middle(&mut ui, "t"));
    assert!((b - middle(&mut by_hand, "b")).abs() < 0.51);
    assert!((b - t).abs() < 2.0, "{b} {t}");
    let field = ui.by_test_id("field").resolve().bounds;
    assert_eq!(ui.by_test_id("below").resolve().bounds.y0, field.y1);
}

#[test]
fn a_row_keeps_to_the_top_without_a_label_or_when_told_to() {
    let mut plain = TestApp::builder().size(WINDOW, 200).mount(|| {
        row![
            text_input(signal(String::new())).flex(1),
            button("Add")
                .test_id("b")
                .margin(Insets::new(0.0, 9.0, 0.0, 0.0)),
            text("or").test_id("t")
        ]
    });
    assert_eq!(plain.by_test_id("t").resolve().bounds.y0, 0.0);
    let mut told = TestApp::builder()
        .size(WINDOW, 200)
        .mount(|| row![labelled(), button("Add").test_id("b")].align(Alignment::Start));
    assert_eq!(told.by_test_id("b").resolve().bounds.y0, 0.0);
    let mut tall = TestApp::builder()
        .size(WINDOW, 300)
        .mount(|| row![labelled(), card(text("Much")).height(200.0).test_id("b")]);
    assert_eq!(tall.by_test_id("b").resolve().bounds.y0, 0.0);
    assert_eq!(tall.by_test_id("field").resolve().bounds.y0, 0.0);
}

#[test]
fn choices_of_strings_show_themselves() {
    let shows = |ui: TestApp| {
        ui.assert_accessible();
        let drawn = ui.drawn_texts();
        assert!(drawn.contains(&"All"), "{drawn:?}");
        assert!(drawn.contains(&"Done"), "{drawn:?}");
    };
    let app = || TestApp::builder().size(300, 100);
    shows(app().mount(|| segmented(["All", "Done"], signal("All"))));
    shows(app().mount(|| radio_group(["All", "Done"], signal("All"))));
    shows(app().mount(|| {
        segmented(
            ["All".to_string(), "Done".to_string()],
            signal("All".to_string()),
        )
    }));
    let own = app().mount(|| segmented(["a", "b"], signal("a")).format_label(|s| s.to_uppercase()));
    assert!(own.drawn_texts().contains(&"A"));
}

#[test]
#[should_panic(expected = "unnamed control")]
fn choices_without_text_are_not_accessible() {
    TestApp::builder()
        .size(300, 100)
        .mount(|| segmented([1, 2], signal(1)))
        .assert_accessible();
}
