#![cfg(feature = "headless")]
//! Marks on ranges of a code box, its quiet look and the Protobuf language.

use sagui::{
    core::{
        accesskit::Role,
        color::{Brush, Color},
        render::RenderCommand,
    },
    headless::TestApp,
    prelude::syntax::{LineState, PROTOBUF, Token, TokenKind},
    prelude::*,
};
use std::time::Duration;

const CTRL: Modifiers = Modifiers::CTRL;

fn app<V: View>(view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder().size(600, 300).mount(view)
}

/// The rects filled with exactly `color`.
fn fills(ui: &TestApp, color: Color) -> Vec<Rect> {
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::FillRect {
                rect,
                brush: Brush::Solid(c),
            } if *c == color => Some(*rect),
            _ => None,
        })
        .collect()
}

/// The underlines in `color`.
fn lines(ui: &TestApp, color: Color) -> Vec<Rect> {
    let mut found = fills(ui, color);
    found.retain(|r| (r.height() - 2.0).abs() < 0.01);
    found
}

/// Where the first run that starts with `text` is drawn.
fn origin(ui: &TestApp, text: &str) -> Point {
    ui.commands()
        .iter()
        .find_map(|command| match command {
            RenderCommand::DrawText {
                text: run, origin, ..
            } if run.starts_with(text) => Some(*origin),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{text:?} is not drawn: {:?}", ui.drawn_texts()))
}

fn shows(ui: &TestApp, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

fn description(ui: &mut TestApp) -> String {
    let found = ui.by_role(Role::MultilineTextInput).resolve();
    found.node.description().unwrap_or_default().to_owned()
}

fn rest(ui: &mut TestApp, at: Point) {
    ui.move_to(at);
    ui.advance_time(Duration::from_millis(600));
    ui.pump_frame();
}

fn error(range: std::ops::Range<usize>, text: &str) -> CodeMark {
    CodeMark::new(range, MarkTone::Error).tooltip(text)
}

#[test]
fn a_mark_underlines_its_range_and_an_edit_moves_it() {
    let source = signal(String::from("alpha beta\ngamma"));
    let mut ui = app(|| code_box(source).marks(vec![error(6..10, "Unknown word")]));
    let danger = ui.theme().colors.danger;
    let before = lines(&ui, danger);
    assert_eq!(before.len(), 1, "{before:?}");

    ui.by_role(Role::MultilineTextInput).click();
    ui.press_key(Key::Home, CTRL);
    ui.type_text("xx");
    ui.pump_frame();
    let after = lines(&ui, danger);
    assert_eq!(after.len(), 1);
    assert!(after[0].x0 > before[0].x0 + 5.0, "{before:?} {after:?}");
    assert!((after[0].width() - before[0].width()).abs() < 0.5);

    // Its text taken out, the mark goes too.
    ui.press_key(Key::Char('a'), CTRL);
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.pump_frame();
    assert_eq!(lines(&ui, danger), []);
}

#[test]
fn a_text_written_by_the_application_takes_the_marks_as_they_are_given() {
    let source = signal(String::from("aaaa bbbb"));
    let mut ui = app(|| code_box(source).marks(vec![error(5..9, "Here")]));
    let danger = ui.theme().colors.danger;
    let before = lines(&ui, danger);
    source.set("cccc dddd eeee".into());
    ui.pump_frame();
    assert_eq!(lines(&ui, danger), before);
}

#[test]
fn a_new_list_of_marks_replaces_the_old_one() {
    let marks = signal(vec![error(0..2, "One")]);
    let mut ui = app(|| code_box("abcdef\nghij").marks(marks));
    let (danger, warning) = (ui.theme().colors.danger, ui.theme().colors.warning);
    assert_eq!(lines(&ui, danger).len(), 1);
    marks.set(vec![CodeMark::new(3..10, MarkTone::Warning)]);
    ui.pump_frame();
    assert_eq!(lines(&ui, danger), []);
    // One for each of the two lines.
    assert_eq!(lines(&ui, warning).len(), 2);
}

#[test]
fn ranges_that_do_not_fit_the_text_are_cut_to_it() {
    let source = signal(String::from("é漢😀\n\nx"));
    let backwards = std::ops::Range { start: 9, end: 2 };
    let mut ui = app(|| {
        code_box(source).marks(vec![
            error(1..3, "inside chars"),
            error(100..200, "past the end"),
            error(usize::MAX - 1..usize::MAX, "far past it"),
            error(backwards, "backwards"),
            CodeMark::new(0..usize::MAX, MarkTone::Highlight),
            CodeMark::new(10..10, MarkTone::Information),
        ])
    });
    assert!(!lines(&ui, ui.theme().colors.danger).is_empty());
    ui.by_role(Role::MultilineTextInput).click();
    ui.press_key(Key::Home, CTRL);
    ui.press_key(Key::Delete, Modifiers::empty());
    ui.type_text("ü");
    ui.press_key(Key::End, CTRL);
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.press_key(Key::Char('z'), CTRL);
    source.set(String::new());
    ui.pump_frame();
}

#[test]
fn offsets_of_a_shown_text_with_windows_line_breaks_are_those_of_the_application() {
    const TEXT: &str = "one\r\ntwo\r\nthree\r\n";
    let at = TEXT.find("three").unwrap();
    let ui = app(|| code_box(TEXT).marks(vec![error(at..at + 5, "Third")]));
    let found = lines(&ui, ui.theme().colors.danger);
    assert_eq!(found.len(), 1);
    let text = origin(&ui, "three");
    assert!((found[0].x0 - text.x).abs() < 0.5, "{found:?} {text:?}");
    assert!(found[0].y0 > text.y && found[0].y0 < text.y + 30.0);
}

#[test]
fn the_tooltip_of_a_mark_shows_over_its_text_and_over_its_line_number() {
    let mut ui = app(|| {
        code_box("alpha beta\ngamma").marks(vec![
            error(6..10, "Unknown word"),
            CodeMark::new(11..16, MarkTone::Warning).tooltip("Odd name"),
        ])
    });
    let text = origin(&ui, "alpha");
    // Over a part that is not marked.
    rest(&mut ui, Point::new(text.x + 3.0, text.y + 6.0));
    assert!(!ui.has_open_popups());

    let marked = lines(&ui, ui.theme().colors.danger)[0];
    rest(&mut ui, Point::new(marked.x0 + 4.0, text.y + 6.0));
    assert!(shows(&ui, "Unknown word"), "{:?}", ui.drawn_texts());
    assert!(!shows(&ui, "Odd name"));

    ui.move_to(Point::new(590.0, 290.0));
    ui.pump_frame();
    assert!(!ui.has_open_popups());

    let number = origin(&ui, "  2");
    rest(&mut ui, Point::new(number.x + 4.0, number.y + 6.0));
    assert!(shows(&ui, "Odd name"), "{:?}", ui.drawn_texts());
}

#[test]
fn a_screen_reader_hears_the_marks_of_the_line_of_the_caret() {
    let source = signal(String::from("one\ntwo\nthree"));
    let mut ui = app(|| {
        code_box(source).marks(vec![
            error(4..7, "No such field"),
            CodeMark::new(4..7, MarkTone::Highlight),
        ])
    });
    ui.by_role(Role::MultilineTextInput).click();
    ui.press_key(Key::Home, CTRL);
    ui.pump_frame();
    assert_eq!(description(&mut ui), "Press Escape, then Tab to leave");
    ui.press_key(Key::Down, Modifiers::empty());
    ui.pump_frame();
    assert_eq!(
        description(&mut ui),
        "Error: No such field\nHighlight\nPress Escape, then Tab to leave"
    );
}

#[test]
fn a_shown_box_with_marks_is_described_too() {
    let mut ui = app(|| code_box("oops").marks(vec![error(0..4, "Bad")]));
    assert_eq!(description(&mut ui), "Error: Bad");
}

#[test]
fn a_quiet_box_has_no_border_unless_it_can_be_typed_in() {
    let strokes = |ui: &TestApp| {
        ui.commands()
            .iter()
            .filter(|c| matches!(c, RenderCommand::StrokeRoundedRect { .. }))
            .count()
    };
    let plain = app(|| code_box("{}"));
    let quiet = app(|| code_box("{}").quiet());
    assert_eq!(strokes(&plain), 1);
    assert_eq!(strokes(&quiet), 0);
    let source = signal(String::new());
    assert_eq!(strokes(&app(|| code_box(source).quiet())), 1);
}

#[test]
fn protobuf_is_highlighted() {
    let text = "syntax = \"proto3\";\n/* a\n   b */ message Meter {\n  repeated uint32 ids = 1 [json_name = 'a\\'b']; // c\n}";
    let mut state = LineState::default();
    let found: Vec<Vec<(&str, TokenKind)>> = text
        .split('\n')
        .map(|line| {
            let mut out: Vec<Token> = Vec::new();
            state = PROTOBUF.highlight(line, state, &mut out);
            out.iter()
                .filter(|t| t.kind != TokenKind::Plain)
                .map(|t| (&line[t.start..t.end], t.kind))
                .collect()
        })
        .collect();
    use TokenKind::{Comment, Keyword, Number, StringLit, TypeName};
    assert_eq!(
        found,
        [
            vec![("syntax", Keyword), ("\"proto3\"", StringLit)],
            vec![("/* a", Comment)],
            vec![
                ("   b */", Comment),
                ("message", Keyword),
                ("Meter", TypeName)
            ],
            vec![
                ("repeated", Keyword),
                ("uint32", TypeName),
                ("1", Number),
                ("'a\\'b'", StringLit),
                ("// c", Comment),
            ],
            vec![],
        ]
    );
}
