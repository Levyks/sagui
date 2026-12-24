//! Small things forms were missing.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn field_marks_a_required_control() {
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        col![
            field("Name", text_input(signal(String::new())).required()),
            field("Nickname", text_input(signal(String::new()))),
        ]
    });
    ui.pump_frame();
    let marks = ui
        .drawn_texts()
        .iter()
        .filter(|t| **t == "(required)")
        .count();
    assert_eq!(marks, 1);
}

#[test]
fn the_multi_line_box_takes_a_label_and_rules() {
    let notes = signal(String::new());
    let changes = signal(0);
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        multi_line_text_box(notes)
            .label("Notes")
            .hint("For the driver")
            .required()
            .on_change(move |_| changes.update(|n| *n += 1))
    });
    ui.input("Notes").fill("Ring twice");
    assert_eq!(notes.get(), "Ring twice");
    assert!(changes.get() > 0);
    assert!(ui.drawn_texts().contains(&"For the driver"));
    ui.input("Notes").fill("");
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"This field is required"));
}

#[test]
fn a_form_button_can_be_busy() {
    let busy = signal(false);
    let sent = signal(0);
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        form![
            text_input(signal(String::new())).label("Name"),
            submit_button("Send").busy(busy),
        ]
        .on_submit(move || sent.update(|n| *n += 1))
    });
    ui.button("Send").click();
    assert_eq!(sent.get(), 1);
    busy.set(true);
    ui.pump_frame();
    ui.button("Send").expect_disabled();
}

#[test]
fn with_untracked_reads_without_copying_or_subscribing() {
    let names = signal(vec!["a".to_owned()]);
    let runs = signal(0);
    let length = Memo::new(move || {
        runs.set(runs.get_untracked() + 1);
        names.with_untracked(Vec::len)
    });
    assert_eq!(length.with_untracked(|n| *n), 1);
    names.update(|n| n.push("b".into()));
    assert_eq!(length.get(), 1);
    assert_eq!(names.read_only().with_untracked(Vec::len), 2);
}

fn somewhere() -> impl View {
    text("hi")
}

#[test]
fn an_opaque_view_takes_a_width() {
    let mut ui = TestApp::builder()
        .size(400, 200)
        .mount(|| col![somewhere().width(120).height(30)].align(Alignment::Start));
    ui.pump_frame();
    let bounds = ui.by_text("hi").bounds();
    assert_eq!((bounds.width(), bounds.height()), (120.0, 30.0));
}

#[test]
fn the_toasts_can_all_be_cleared() {
    let mut notes = None;
    let mut ui = TestApp::builder().size(400, 600).mount(|| {
        let toasts = toasts();
        notes = Some(toasts);
        sagui::widgets::toast_host(toasts, text("page"))
    });
    let notes = notes.expect("mounted");
    notes.clear();
    // More than are shown at once, so some wait.
    for i in 0..9 {
        notes.show(format!("note {i}")).persistent();
    }
    ui.pump_frame();
    assert!(ui.dump().contains("note 0"), "{}", ui.dump());
    notes.clear();
    ui.run_until_idle();
    assert!(!ui.dump().contains("note"), "{}", ui.dump());
}

#[test]
fn a_remote_source_reports_its_total() {
    let total = signal(None);
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        let rows = remote(|_: Query, reply: Reply<u32>| reply.page_of(vec![1, 2, 3], 40))
            .total_into(total);
        table(rows, |n| *n).columns([Column::number("N", |n: &u32| *n)])
    });
    ui.run_until_idle();
    assert_eq!(total.get(), Some(40));
}

#[test]
#[should_panic(expected = "Spinners and other endless animations never settle")]
fn run_until_idle_says_what_keeps_the_ui_busy() {
    let mut ui = TestApp::builder()
        .size(200, 100)
        .mount(|| button("Save").busy(true));
    ui.run_until_idle();
}

#[test]
#[should_panic(expected = "is painted, but no node of the semantic tree carries it")]
fn expect_text_says_when_the_text_is_only_painted() {
    let mut ui = TestApp::builder().size(300, 100).mount(|| {
        custom_paint(200, 40, |cx, bounds| {
            cx.draw_text("Only painted", bounds.origin(), 14.0, Color::rgb(0, 0, 0));
        })
    });
    ui.expect_text("Only painted");
}
