//! Indenting in `code_box`: Enter keeps the indentation, Tab and Shift+Tab change it,
//! and Escape or arriving by Tab lets the keyboard leave.

use super::*;
use sagui_core::reactive::{RwSignal, signal};
use sagui_core::tree::NodeRef;
use sagui_widgets::syntax::{self, Language, LineState, Token};
use sagui_widgets::{CodeBox, button, code_box, dialog, multi_line_text_box, vstack};

const NONE: Modifiers = Modifiers::empty();
const CTRL: Modifiers = Modifiers::CTRL;
const SHIFT: Modifiers = Modifiers::SHIFT;

struct Ui {
    app: TestHarness,
    text: RwSignal<String>,
    code: NodeId,
    after: NodeId,
}

/// A button, the box, a button.
fn ui(initial: &str, build: impl FnOnce(CodeBox) -> CodeBox) -> Ui {
    let text = signal(String::from(initial));
    let (code_ref, after_ref) = (NodeRef::new(), NodeRef::new());
    let field = build(code_box(text).size(320.0, 140.0));
    let app = TestHarness::new(
        vstack((
            button("Before"),
            field.bind_ref(code_ref.clone()),
            button("After").bind_ref(after_ref.clone()),
        ))
        .padding(10.0),
    )
    .with_size(600.0, 400.0);
    let code = code_ref.id().unwrap();
    let after = after_ref.id().unwrap();
    Ui {
        app,
        text,
        code,
        after,
    }
}

impl Ui {
    fn key(&mut self, key: Key) {
        self.app.press_key(key, NONE);
    }
    fn chord(&mut self, key: Key, modifiers: Modifiers) {
        self.app.press_key(key, modifiers);
    }
    fn get(&self) -> String {
        self.text.get_untracked()
    }
    fn undo(&mut self) {
        self.chord(Key::Char('z'), CTRL);
    }
    /// Puts the focus in with the pointer, so that Tab indents at once, with the caret
    /// at the very end.
    fn enter_at_end(&mut self) {
        self.app.click(self.code);
        self.chord(Key::End, CTRL);
    }
    fn focused(&self) -> Option<NodeId> {
        self.app.focused()
    }
}

#[test]
fn enter_starts_the_new_line_with_the_same_whitespace() {
    let mut t = ui("    a", |c| c);
    t.enter_at_end();
    t.key(Key::Enter);
    t.app.type_text("b");
    assert_eq!(t.get(), "    a\n    b");
    t.undo(); // the typed letter
    t.undo(); // the break and its indentation, together
    assert_eq!(t.get(), "    a");

    // Only the whitespace before the caret.
    let mut t = ui("    a", |c| c);
    t.app.click(t.code);
    t.chord(Key::Home, CTRL);
    t.key(Key::Right);
    t.key(Key::Right);
    t.key(Key::Enter);
    assert_eq!(t.get(), "  \n    a");
}

#[test]
fn enter_over_a_selection_takes_the_indentation_of_its_first_line() {
    let mut t = ui("  a\n      bc", |c| c);
    t.enter_at_end();
    t.chord(Key::Left, SHIFT);
    t.chord(Key::Up, SHIFT);
    t.key(Key::Enter);
    assert_eq!(t.get(), "  a\n  ");
}

#[test]
fn enter_after_a_bracket_goes_one_level_deeper_where_the_language_says_so() {
    for language in [syntax::RUST, syntax::CSHARP, syntax::JSON] {
        for open in ["{", "[", "("] {
            let start = format!("  x {open}  ");
            let mut t = ui(&start, |c| c.language(language));
            t.enter_at_end();
            t.key(Key::Enter);
            t.app.type_text("y");
            assert_eq!(t.get(), format!("{start}\n      y"), "{language:?} {open}");
        }
    }
    for language in [syntax::XML, syntax::PLAIN] {
        let mut t = ui("  x {", |c| c.language(language));
        t.enter_at_end();
        t.key(Key::Enter);
        assert_eq!(t.get(), "  x {\n  ", "{language:?}");
    }

    fn plain(_: &str, state: LineState, _: &mut Vec<Token>) -> LineState {
        state
    }
    const PYTHONISH: Language = Language::new("Pythonish", plain).indent_after(":");
    let mut t = ui("if x:", |c| c.language(PYTHONISH).tab_width(2));
    t.enter_at_end();
    t.key(Key::Enter);
    assert_eq!(t.get(), "if x:\n  ");
    // A text indented with tabs goes on with tabs.
    let mut t = ui("\tif x {", |c| c.language(syntax::RUST));
    t.enter_at_end();
    t.key(Key::Enter);
    assert_eq!(t.get(), "\tif x {\n\t\t");
}

#[test]
fn indentation_that_does_not_fit_is_not_inserted_in_part() {
    // "  x {" is 5; the break and six spaces are 7 more.
    for max in [5, 6, 11] {
        let mut t = ui("  x {", |c| c.language(syntax::RUST).max_length(max));
        t.enter_at_end();
        t.key(Key::Enter);
        assert_eq!(t.get(), "  x {", "max {max}");
        assert_eq!(t.focused(), Some(t.code));
    }
    let mut t = ui("  x {", |c| c.language(syntax::RUST).max_length(12));
    t.enter_at_end();
    t.key(Key::Enter);
    assert_eq!(t.get(), "  x {\n      ");

    let mut t = ui("ab", |c| c.max_length(3));
    t.enter_at_end();
    t.key(Key::Tab);
    assert_eq!(t.get(), "ab", "two spaces do not fit");
    let mut t = ui("a\nb", |c| c.max_length(9));
    t.app.click(t.code);
    t.chord(Key::Char('a'), CTRL);
    t.key(Key::Tab);
    assert_eq!(t.get(), "a\nb", "one of two lines would fit");
    assert_eq!(t.focused(), Some(t.code));
}

#[test]
fn tab_inserts_up_to_the_next_tab_stop() {
    let mut t = ui("", |c| c);
    t.enter_at_end();
    t.app.type_text("a");
    t.key(Key::Tab);
    assert_eq!(t.get(), "a   ");
    t.key(Key::Tab);
    assert_eq!(t.get(), "a       ");
    t.undo();
    assert_eq!(t.get(), "a   ", "each Tab is a step");
    assert_eq!(t.focused(), Some(t.code));

    let mut t = ui("abc", |c| c.tab_width(2));
    t.enter_at_end();
    t.key(Key::Tab);
    assert_eq!(t.get(), "abc ");

    let mut t = ui("\ta", |c| c);
    t.enter_at_end();
    t.key(Key::Tab);
    assert_eq!(t.get(), "\ta\t");

    // A selection on one line is replaced, as by typing.
    let mut t = ui("abcd", |c| c);
    t.enter_at_end();
    t.chord(Key::Left, SHIFT);
    t.chord(Key::Left, SHIFT);
    t.key(Key::Tab);
    assert_eq!(t.get(), "ab  ");
}

#[test]
fn tab_and_shift_tab_move_the_selected_lines() {
    let start = "a\n  b\n\nc";
    let mut t = ui(start, |c| c);
    t.app.click(t.code);
    t.chord(Key::Home, CTRL);
    t.key(Key::Right);
    for _ in 0..3 {
        t.chord(Key::Down, SHIFT);
    }
    t.key(Key::Tab);
    assert_eq!(t.get(), "    a\n      b\n\n    c", "empty lines stay empty");
    t.key(Key::Tab);
    assert_eq!(
        t.get(),
        "        a\n          b\n\n        c",
        "still selected"
    );
    t.chord(Key::Tab, SHIFT);
    assert_eq!(t.get(), "    a\n      b\n\n    c");
    t.chord(Key::Tab, SHIFT);
    assert_eq!(t.get(), "a\n  b\n\nc");
    t.undo();
    assert_eq!(t.get(), "    a\n      b\n\n    c", "one step each");
    t.undo();
    assert_eq!(t.get(), "        a\n          b\n\n        c");

    // A selection that ends at the start of a line leaves that line alone.
    let mut t = ui("a\nb", |c| c);
    t.app.click(t.code);
    t.chord(Key::Home, CTRL);
    t.chord(Key::Down, SHIFT);
    t.key(Key::Tab);
    assert_eq!(t.get(), "    a\nb");

    // Without a selection Shift+Tab takes a level off the caret's line.
    let mut t = ui("      a", |c| c);
    t.enter_at_end();
    t.chord(Key::Tab, SHIFT);
    assert_eq!(t.get(), "  a");
    t.chord(Key::Tab, SHIFT);
    t.app.type_text("b");
    assert_eq!(t.get(), "ab", "the caret stays with its character");
    t.chord(Key::Tab, SHIFT);
    assert_eq!(
        t.focused(),
        Some(t.code),
        "nothing to take off, and it stays"
    );

    let mut t = ui("\t\ta", |c| c);
    t.enter_at_end();
    t.chord(Key::Tab, SHIFT);
    assert_eq!(t.get(), "\ta");
}

#[test]
fn tabbing_through_never_changes_the_code() {
    let mut t = ui("a\nb", |c| c);
    t.key(Key::Tab);
    t.key(Key::Tab);
    assert_eq!(t.focused(), Some(t.code));
    t.key(Key::Tab);
    assert_eq!(t.focused(), Some(t.after));
    t.chord(Key::Tab, SHIFT);
    assert_eq!(t.focused(), Some(t.code));
    t.chord(Key::Tab, SHIFT);
    assert_ne!(t.focused(), Some(t.code));
    assert_eq!(t.get(), "a\nb");

    // Once something was moved, selected, typed or pressed, Tab indents.
    for act in [0, 1, 2, 3] {
        let mut t = ui("", |c| c);
        t.key(Key::Tab);
        t.key(Key::Tab);
        match act {
            0 => t.key(Key::End),
            1 => t.chord(Key::Char('a'), CTRL),
            2 => t.app.type_text("x"),
            _ => t.app.click(t.code),
        }
        t.key(Key::Tab);
        assert!(t.get().ends_with(' '), "act {act}: {:?}", t.get());
        assert_eq!(t.focused(), Some(t.code), "act {act}");
    }
}

#[test]
fn tabbing_round_a_dialog_never_changes_the_code() {
    let open = signal(true);
    let (a, b) = (signal(String::new()), signal(String::new()));
    let mut app = TestHarness::new(vstack((dialog(open, move || {
        vstack((button("First"), code_box(a), code_box(b)))
    }),)))
    .with_size(700.0, 700.0);
    for _ in 0..8 {
        app.press_key(Key::Tab, NONE);
    }
    for _ in 0..8 {
        app.press_key(Key::Tab, SHIFT);
    }
    assert_eq!((a.get_untracked(), b.get_untracked()), Default::default());
}

#[test]
fn escape_lets_the_next_tab_leave() {
    let mut t = ui("", |c| c);
    t.enter_at_end();
    t.key(Key::Escape);
    t.key(Key::Tab);
    assert_eq!(t.focused(), Some(t.after));
    assert_eq!(t.get(), "");

    t.enter_at_end();
    t.key(Key::Escape);
    t.chord(Key::Tab, SHIFT);
    assert_ne!(t.focused(), Some(t.code));
    assert_eq!(t.get(), "");

    // Another key, a press or leaving ends it.
    for act in [0, 1, 2, 3] {
        let mut t = ui("", |c| c);
        t.enter_at_end();
        t.key(Key::Escape);
        match act {
            0 => t.key(Key::F(5)),
            1 => t.app.type_text("x"),
            2 => t.app.click(t.code),
            _ => {
                t.app.click(t.after);
                t.app.click(t.code);
            }
        }
        t.key(Key::Tab);
        assert_eq!(t.focused(), Some(t.code), "act {act}");
        assert!(t.get().ends_with(' '), "act {act}: {:?}", t.get());
    }
}

#[test]
fn the_first_escape_stays_in_the_box_and_the_second_closes_the_dialog() {
    let open = signal(true);
    let text = signal(String::new());
    let mut app = TestHarness::new(vstack((
        button("Before"),
        dialog(open, move || code_box(text)),
    )))
    .with_size(700.0, 500.0);
    app.press_key(Key::Escape, NONE);
    assert!(open.get_untracked(), "the first Escape is the box's");
    app.press_key(Key::Escape, NONE);
    assert!(!open.get_untracked(), "the second one closes");

    open.set(true);
    app.pump_frame();
    app.press_key(Key::Tab, NONE);
    assert_eq!(text.get_untracked(), "    ", "a dialog is not tabbed into");
}

#[test]
fn the_context_menu_keeps_its_own_escape() {
    let mut t = ui("", |c| c);
    t.enter_at_end();
    t.chord(Key::F(10), SHIFT);
    assert!(t.app.has_open_popups());
    t.key(Key::Escape);
    assert!(!t.app.has_open_popups());
    t.key(Key::Tab);
    assert_eq!(t.get(), "    ", "closing the menu is not leaving the box");
}

#[test]
fn a_box_that_does_not_indent_never_takes_tab_or_escape() {
    let open = signal(true);
    let mut app = TestHarness::new(vstack((dialog(open, move || {
        code_box(signal(String::new())).tab_indents(false)
    }),)))
    .with_size(700.0, 500.0);
    app.press_key(Key::Escape, NONE);
    assert!(!open.get_untracked());

    for build in [
        (|c: CodeBox| c.tab_indents(false)) as fn(CodeBox) -> CodeBox,
        |c| c.read_only(true),
    ] {
        let mut t = ui("a", build);
        t.enter_at_end();
        t.key(Key::Tab);
        assert_eq!(t.focused(), Some(t.after));
        assert_eq!(t.get(), "a");
    }

    let mut t = ui("a", |c| c.disabled(true));
    t.app.click(t.code);
    t.key(Key::Tab);
    assert_ne!(t.focused(), Some(t.code));
    assert_eq!(t.get(), "a");
}

#[test]
fn tab_with_another_modifier_is_not_an_indent() {
    let mut t = ui("a", |c| c);
    t.enter_at_end();
    t.chord(Key::Tab, CTRL);
    t.chord(Key::Tab, CTRL | SHIFT);
    assert_eq!(t.get(), "a");
}

#[test]
fn the_plain_multi_line_box_is_as_before() {
    let text = signal(String::from("  a {"));
    let id_ref = NodeRef::new();
    let mut app = TestHarness::new(vstack((
        multi_line_text_box(text).bind_ref(id_ref.clone()),
        button("After"),
    )))
    .with_size(600.0, 400.0);
    let id = id_ref.id().unwrap();
    app.click(id);
    app.press_key(Key::End, CTRL);
    app.press_key(Key::Enter, NONE);
    assert_eq!(text.get_untracked(), "  a {\n");
    app.press_key(Key::Tab, NONE);
    assert_ne!(app.focused(), Some(id));
}
