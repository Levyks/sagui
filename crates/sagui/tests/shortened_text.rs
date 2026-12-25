//! Text cut in the middle, the tooltip of cut text and the line height of a
//! text block.
#![cfg(feature = "headless")]

use sagui::core::{
    render::{RenderList, TextMeasurer},
    tree::UiTree,
};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::{cell::Cell, rc::Rc, time::Duration};

const TOPIC: &str = "devices.production.very.long.rpc.request";

fn cut_in_the_middle(text: &str, width: u32) -> String {
    let text = text.to_owned();
    let ui = TestApp::builder().size(width, 60).mount(move || {
        label(text)
            .monospace()
            .trimming(TextTrimming::MiddleEllipsis)
    });
    ui.drawn_texts().concat()
}

#[test]
fn the_start_and_the_end_stay() {
    let shown = cut_in_the_middle(TOPIC, 180);
    let (head, tail) = shown.split_once("...").expect("cut in the middle");
    assert!(
        TOPIC.starts_with(head) && head.starts_with("devices"),
        "{shown}"
    );
    assert!(
        TOPIC.ends_with(tail) && tail.ends_with("request"),
        "{shown}"
    );
    assert_eq!(cut_in_the_middle(TOPIC, 900), TOPIC);
}

#[test]
fn no_emoji_or_accented_letter_is_split() {
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    let flag = "\u{1f1e7}\u{1f1f7}";
    let accented = "e\u{301}";
    for piece in [family, flag, accented] {
        let text = piece.repeat(30);
        for width in (20..200).step_by(7) {
            for trimming in [
                TextTrimming::MiddleEllipsis,
                TextTrimming::CharacterEllipsis,
            ] {
                let source = text.clone();
                let ui = TestApp::builder()
                    .size(width, 60)
                    .mount(move || label(source).trimming(trimming));
                let shown = ui.drawn_texts().concat();
                for part in shown.split("...").flat_map(|p| p.split('.')) {
                    assert_eq!(
                        part,
                        piece.repeat(part.len() / piece.len()),
                        "{width} {trimming:?}: {shown:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn very_narrow_places_show_dots() {
    assert!(cut_in_the_middle(TOPIC, 30).starts_with('.'));
    let least = cut_in_the_middle(TOPIC, 1);
    assert_eq!(least, ".");
}

#[test]
fn screen_readers_are_told_the_whole_text() {
    let ui = TestApp::builder().size(150, 120).mount(|| {
        col![
            label(TOPIC).trimming(TextTrimming::MiddleEllipsis),
            text_block(TOPIC).trimming(TextTrimming::MiddleEllipsis),
        ]
    });
    assert!(!ui.drawn_texts().contains(&TOPIC));
    let dump = ui.dump();
    assert_eq!(dump.matches(TOPIC).count(), 2, "{dump}");
}

/// Waits on the first drawn text and says how often `TOPIC` is then drawn.
fn hover_and_wait(ui: &mut TestApp) -> usize {
    ui.move_to(Point::new(10.0, 8.0));
    ui.advance_time(Duration::from_millis(900));
    ui.pump_frame();
    ui.drawn_texts().iter().filter(|&&t| t == TOPIC).count()
}

#[test]
fn the_tooltip_shows_only_for_cut_text() {
    for (width, cut) in [(150, true), (900, false)] {
        let mut label_ui = TestApp::builder().size(width, 200).mount(|| {
            col![
                label(TOPIC)
                    .trimming(TextTrimming::MiddleEllipsis)
                    .tooltip_when_cut()
            ]
        });
        let tip = hover_and_wait(&mut label_ui);
        // A wide one draws the label itself, and no card.
        assert_eq!(label_ui.has_open_popups(), cut, "{width} {tip}");

        let mut block_ui = TestApp::builder().size(width, 200).mount(|| {
            col![
                text_block(TOPIC)
                    .trimming(TextTrimming::CharacterEllipsis)
                    .tooltip_when_cut()
            ]
        });
        hover_and_wait(&mut block_ui);
        assert_eq!(block_ui.has_open_popups(), cut, "{width}");
    }
}

#[test]
fn clipped_text_counts_as_cut_and_the_answer_follows_the_text() {
    let text = signal(TOPIC.to_owned());
    let mut ui = TestApp::builder()
        .size(150, 200)
        .mount(move || col![label(text).tooltip_when_cut()]);
    hover_and_wait(&mut ui);
    assert!(ui.has_open_popups());
    text.set("short".to_owned());
    ui.run_tasks();
    ui.pump_frame();
    ui.move_to(Point::new(140.0, 190.0));
    ui.pump_frame();
    hover_and_wait(&mut ui);
    assert!(!ui.has_open_popups());
}

/// Counts what it measures.
struct Counting(Rc<Cell<usize>>);

impl TextMeasurer for Counting {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.0.set(self.0.get() + 1);
        Size::new(
            text.chars().count() as f64 * font_size * 0.5,
            font_size * 1.3,
        )
    }
}

#[test]
fn nothing_is_measured_again_while_nothing_changes() {
    let count = Rc::new(Cell::new(0));
    let mut tree = UiTree::new();
    tree.set_text_measurer(Counting(count.clone()));
    let root = col![
        label(TOPIC)
            .trimming(TextTrimming::MiddleEllipsis)
            .tooltip_when_cut(),
        text_block(TOPIC).trimming(TextTrimming::MiddleEllipsis),
    ]
    .build(&mut tree);
    tree.set_root(root);
    let mut frame = || {
        tree.layout(Size::new(120., 200.));
        let mut list = RenderList::new();
        tree.paint(&mut list);
    };
    frame();
    frame();
    let settled = count.get();
    frame();
    frame();
    assert_eq!(count.get(), settled);
}

#[test]
fn a_column_can_cut_in_the_middle() {
    let rows = signal(vec![TOPIC.to_owned()]);
    let ui = TestApp::builder().size(200, 200).mount(move || {
        table(rows, |topic: &String| topic.clone()).columns([Column::text(
            "Topic",
            |topic: &String| topic,
        )
        .width(150)
        .trimming(TextTrimming::MiddleEllipsis)])
    });
    let drawn = ui.drawn_texts();
    let shown = drawn
        .iter()
        .find(|t| t.contains("..."))
        .expect("cut")
        .to_string();
    assert!(
        shown.starts_with("dev") && shown.ends_with("est"),
        "{shown}"
    );
    assert!(ui.dump().contains(TOPIC));
}

#[test]
fn a_text_block_takes_its_own_line_height() {
    let height = signal(30.0);
    let mut ui = TestApp::builder().size(200, 300).mount(move || {
        col![
            text_block("one\ntwo\nthree")
                .line_height(height)
                .selectable(true)
                .test_id("notes"),
            label("below"),
        ]
    });
    for wanted in [30.0, 44.0, 12.0] {
        height.set(wanted);
        ui.run_tasks();
        ui.pump_frame();
        let block = ui.by_test_id("notes").bounds();
        assert_eq!(block.height(), 3.0 * wanted);
        let lines: Vec<f64> = ui
            .text_runs()
            .into_iter()
            .filter(|run| ["one", "two", "three"].contains(&run.text.as_str()))
            .map(|run| run.bounds.y0)
            .collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[1] - lines[0], wanted);
        assert_eq!(lines[2] - lines[1], wanted);
    }
    // The whole box takes the click that copies.
    let block = ui.by_test_id("notes").bounds();
    ui.click_at(Point::new(block.x0 + 2.0, block.y1 - 2.0));
    assert_eq!(ui.clipboard_text().as_deref(), Some("one\ntwo\nthree"));
}
