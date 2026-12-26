//! What a `TextHandle` promises about the box it drives.

use super::*;
use sagui_core::reactive::RwSignal;
use sagui_core::tree::NodeRef;
use sagui_widgets::dynamic::when;
use sagui_widgets::{
    TextHandle, button, code_box, multi_line_text_box, text_box, text_handle, vstack,
};
use std::cell::RefCell;
use std::rc::Rc;

const CTRL: Modifiers = Modifiers::CTRL;
const NONE: Modifiers = Modifiers::empty();

type Changes = Rc<RefCell<Vec<String>>>;

/// A box with the handle under a button that has nothing to do with it.
fn boxed(text: RwSignal<String>, handle: TextHandle) -> (TestHarness, Changes, NodeId, NodeId) {
    let changes = Changes::default();
    let log = changes.clone();
    let (other_ref, id_ref) = (NodeRef::new(), NodeRef::new());
    let app = TestHarness::new(vstack((
        button("other").bind_ref(other_ref.clone()),
        multi_line_text_box(text)
            .text_handle(handle)
            .on_change(move |value| log.borrow_mut().push(value))
            .bind_ref(id_ref.clone()),
    )))
    .with_size(600.0, 400.0);
    let other = other_ref.id().unwrap();
    let id = id_ref.id().unwrap();
    (app, changes, other, id)
}

#[test]
fn requests_see_a_text_written_just_before_or_after_them() {
    for write_first in [true, false] {
        let (text, handle) = (RwSignal::new("old".to_owned()), text_handle());
        let (mut app, changes, ..) = boxed(text, handle);
        let write = || text.set("a new document".to_owned());
        if write_first {
            write();
        }
        handle.select(2..5);
        handle.replace(6..14, "text");
        if !write_first {
            write();
        }
        app.pump_frame();
        assert_eq!(text.get_untracked(), "a new text", "{write_first}");
        assert_eq!(handle.selection(), 2..5);
        assert_eq!(*changes.borrow(), ["a new text"]);
    }
}

#[test]
fn replace_keeps_the_selection_on_the_same_text() {
    // Before, after, touching and around the replaced range 3..6.
    for (selected, expected) in [
        (0..2, 0..2),
        (8..10, 7..9),
        (2..4, 5..5),
        (6..6, 5..5),
        (3..3, 5..5),
        (0..10, 5..5),
    ] {
        let (text, handle) = (RwSignal::new("0123456789".to_owned()), text_handle());
        let (mut app, ..) = boxed(text, handle);
        handle.select(selected.clone());
        handle.replace(3..6, "ab");
        app.pump_frame();
        assert_eq!(text.get_untracked(), "012ab6789");
        assert_eq!(handle.selection(), expected, "{selected:?}");
    }
}

#[test]
fn replace_all_does_not_jump_to_the_end() {
    let body: String = (0..100).map(|i| format!("line {i},\n")).collect();
    let (text, handle) = (RwSignal::new(body.clone()), text_handle());
    let (mut app, _, _, id) = boxed(text, handle);
    let at = body.find("line 50").unwrap();
    handle.select(at..at);
    handle.scroll_to_line(50);
    app.pump_frame();
    let first = |app: &TestHarness| {
        app.drawn_texts()
            .iter()
            .find(|t| t.contains("line "))
            .map(|t| (*t).to_owned())
    };
    let shown = first(&app);
    handle.replace_all(body.replace("line 99,", "the last line"));
    app.pump_frame();
    assert_eq!(handle.selection(), at..at);
    assert_eq!(first(&app), shown, "the scroll position stays");
    assert_ne!(app.focused(), Some(id));
}

#[test]
fn a_change_to_the_same_text_is_no_step_and_no_change() {
    let (text, handle) = (RwSignal::new("same".to_owned()), text_handle());
    let (mut app, changes, ..) = boxed(text, handle);
    handle.replace_all("same");
    handle.replace(1..3, "am");
    handle.select(0..0);
    handle.insert("");
    app.pump_frame();
    assert!(!handle.can_undo());
    assert!(changes.borrow().is_empty());
}

#[test]
fn an_edit_from_a_button_leaves_the_focus_on_it() {
    let (text, handle) = (RwSignal::new("ab".to_owned()), text_handle());
    let id_ref = NodeRef::new();
    let mut app = TestHarness::new(vstack((
        button("insert")
            .on_click(move || handle.insert("x"))
            .bind_ref(id_ref.clone()),
        multi_line_text_box(text).text_handle(handle),
    )));
    let id = id_ref.id().unwrap();
    app.pump_frame();
    handle.select(1..1);
    app.pump_frame();
    app.click(id);
    assert_eq!(text.get_untracked(), "axb");
    assert_eq!(app.focused(), Some(id));
    assert_eq!(handle.selection(), 2..2, "readable without the focus");
}

#[test]
fn undo_and_redo_are_the_keyboard_ones_and_writing_the_signal_forgets() {
    let (text, handle) = (RwSignal::new(String::new()), text_handle());
    let (mut app, changes, _, id) = boxed(text, handle);
    app.click(id);
    app.type_text("one");
    handle.insert(" two");
    app.pump_frame();
    assert_eq!(text.get_untracked(), "one two");
    app.press_key(Key::Char('z'), CTRL);
    assert_eq!(text.get_untracked(), "one");
    assert!(handle.can_undo() && handle.can_redo());
    handle.redo();
    app.pump_frame();
    assert_eq!(text.get_untracked(), "one two");
    handle.undo();
    handle.undo();
    app.pump_frame();
    assert_eq!(text.get_untracked(), "");
    assert!(!handle.can_undo());
    assert_eq!(changes.borrow().last().map(String::as_str), Some(""));
    text.set("from the application".to_owned());
    app.pump_frame();
    assert!(!handle.can_undo() && !handle.can_redo());
}

#[test]
fn requests_wait_for_the_box_and_edits_are_dropped_once_it_is_gone() {
    let (text, handle) = (RwSignal::new("a".to_owned()), text_handle());
    let shown = RwSignal::new(false);
    handle.insert("b");
    let mut app = TestHarness::new(vstack((when(
        move || shown.get(),
        move || multi_line_text_box(text).text_handle(handle),
    ),)));
    app.pump_frame();
    assert_eq!(text.get_untracked(), "a");
    shown.set(true);
    app.pump_frame();
    assert_eq!(text.get_untracked(), "ab");

    shown.set(false);
    app.pump_frame();
    handle.insert("c");
    handle.replace_all("d");
    shown.set(true);
    app.pump_frame();
    assert_eq!(text.get_untracked(), "ab");
    handle.insert("e");
    app.pump_frame();
    assert_eq!(text.get_untracked(), "abe", "the new box");
}

#[test]
fn two_boxes_with_one_handle_both_act() {
    let (one, two) = (RwSignal::new("1".to_owned()), RwSignal::new("2".to_owned()));
    let handle = text_handle();
    let mut app = TestHarness::new(vstack((
        multi_line_text_box(one).text_handle(handle),
        code_box(two).text_handle(handle),
    )));
    app.pump_frame();
    handle.insert("x");
    app.pump_frame();
    app.pump_frame();
    assert_eq!(one.get_untracked(), "1x");
    assert_eq!(two.get_untracked(), "2x");
}

#[test]
fn a_read_only_box_selects_and_does_not_edit() {
    let (text, handle) = (RwSignal::new("fixed".to_owned()), text_handle());
    let mut app = TestHarness::new(
        multi_line_text_box(text)
            .read_only(true)
            .text_handle(handle),
    );
    handle.select(1..3);
    handle.insert("x");
    handle.replace(0..1, "y");
    handle.replace_all("z");
    handle.undo();
    app.pump_frame();
    assert_eq!(text.get_untracked(), "fixed");
    assert_eq!(handle.selection(), 1..3);
    assert!(!handle.can_undo());
}

#[test]
fn only_an_insert_is_cut_to_the_longest_length() {
    let (text, handle) = (RwSignal::new("ab".to_owned()), text_handle());
    let mut app = TestHarness::new(multi_line_text_box(text).max_length(4).text_handle(handle));
    app.pump_frame();
    handle.insert("cdefg");
    app.pump_frame();
    assert_eq!(text.get_untracked(), "abcd");
    handle.replace(0..1, "AAAA");
    app.pump_frame();
    assert_eq!(text.get_untracked(), "AAAAbcd");
    handle.replace_all("longer than four");
    app.pump_frame();
    assert_eq!(text.get_untracked(), "longer than four");
}

#[test]
fn a_one_line_box_filters_and_masks_what_the_handle_puts_in() {
    let (digits, handle) = (RwSignal::new(String::new()), text_handle());
    let mut app = TestHarness::new(
        text_box(digits)
            .accept(|c| c.is_ascii_digit())
            .text_handle(handle),
    );
    handle.insert("a1b2");
    app.pump_frame();
    assert_eq!(digits.get_untracked(), "12");
    handle.replace_all("x34");
    app.pump_frame();
    assert_eq!(digits.get_untracked(), "34");

    let (raw, handle) = (RwSignal::new(String::new()), text_handle());
    let mut app = TestHarness::new(text_box(raw).mask("00-00").text_handle(handle));
    handle.insert("123456");
    app.pump_frame();
    assert_eq!(raw.get_untracked(), "1234");
    handle.undo();
    app.pump_frame();
    assert_eq!(raw.get_untracked(), "");
    app.press_key(Key::Tab, NONE);
}

/// Each kind of box, disabled by itself or by what holds it.
fn disabled(
    kind: usize,
    by_parent: bool,
    text: RwSignal<String>,
    handle: TextHandle,
    on: RwSignal<bool>,
) -> TestHarness {
    let enabled = move || on.get();
    match (kind, by_parent) {
        (0, false) => TestHarness::new(
            multi_line_text_box(text)
                .text_handle(handle)
                .enabled(enabled),
        ),
        (0, true) => TestHarness::new(
            vstack((multi_line_text_box(text).text_handle(handle),)).enabled(enabled),
        ),
        (1, false) => TestHarness::new(code_box(text).text_handle(handle).enabled(enabled)),
        (1, true) => {
            TestHarness::new(vstack((code_box(text).text_handle(handle),)).enabled(enabled))
        }
        (_, false) => TestHarness::new(text_box(text).text_handle(handle).enabled(enabled)),
        (_, true) => {
            TestHarness::new(vstack((text_box(text).text_handle(handle),)).enabled(enabled))
        }
    }
}

#[test]
fn a_disabled_box_selects_and_does_not_edit() {
    for kind in 0..3 {
        for by_parent in [false, true] {
            let case = format!("kind {kind}, by parent {by_parent}");
            let (text, handle) = (RwSignal::new("fixed".to_owned()), text_handle());
            let on = RwSignal::new(false);
            // Asked before the box is there, and after.
            handle.insert("early");
            let mut app = disabled(kind, by_parent, text, handle, on);
            app.pump_frame();
            handle.select(1..3);
            handle.insert("x");
            handle.replace(0..1, "y");
            handle.replace_all("z");
            app.pump_frame();
            assert_eq!(text.get_untracked(), "fixed", "{case}");
            assert_eq!(handle.selection(), 1..3, "{case}");

            on.set(true);
            app.pump_frame();
            app.pump_frame();
            assert_eq!(
                text.get_untracked(),
                "fixed",
                "refused, not waiting: {case}"
            );
            handle.insert("x");
            app.pump_frame();
            assert_eq!(text.get_untracked(), "fxed", "{case}");
            assert!(handle.can_undo(), "{case}");

            on.set(false);
            app.pump_frame();
            assert!(!handle.can_undo(), "{case}");
            handle.undo();
            app.pump_frame();
            assert_eq!(text.get_untracked(), "fxed", "{case}");

            on.set(true);
            app.pump_frame();
            assert!(handle.can_undo(), "{case}");
        }
    }
}
