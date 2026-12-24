//! What users expect from any text field: shortcuts, mouse selection, undo, IME, context
//! menu. Shortcuts run against both the single-line and the multi-line box.
#![cfg(not(target_os = "macos"))]

use super::*;
use sagui_core::event::ImeEvent;
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::RwSignal;
use sagui_core::tree::ViewExt;
use sagui_widgets::{button, multi_line_text_box, numeric_up_down, password_box, text_box, vstack};

const NONE: Modifiers = Modifiers::empty();
const CTRL: Modifiers = Modifiers::CTRL;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;
const CTRL_SHIFT: Modifiers = CTRL.union(SHIFT);
/// Advance of every char at the default 14px font of `ApproximateTextMeasurer`.
const CHAR_W: f64 = 14.0 * 0.56;
const PAD_X: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Single,
    Multi,
}

struct Field {
    app: TestHarness,
    id: NodeId,
    text: RwSignal<String>,
}

impl Field {
    fn new(kind: Kind, text: &str) -> Self {
        Self::sized(kind, text, 400.0)
    }

    fn sized(kind: Kind, text: &str, width: f64) -> Self {
        let text = RwSignal::new(text.to_owned());
        let mut id = NodeId::default();
        let app = match kind {
            Kind::Single => TestHarness::new(
                vstack((text_box(text).width(width).capture_id(&mut id),)).padding(10.0),
            ),
            Kind::Multi => TestHarness::new(
                vstack((multi_line_text_box(text)
                    .size(width, 120.0)
                    .capture_id(&mut id),))
                .padding(10.0),
            ),
        };
        let mut app = app.with_size(600.0, 400.0);
        app.press_key(Key::Tab, NONE);
        assert_eq!(app.focused(), Some(id));
        Self { app, id, text }
    }

    /// `state` is the text with the selection in brackets: `foo [bar]`, or `foo []bar` for
    /// a caret.
    fn with_state(kind: Kind, state: &str) -> Self {
        let start = state.find('[').unwrap();
        let end = state.find(']').unwrap();
        let mut field = Self::new(kind, &state.replace(['[', ']'], ""));
        field.key(Key::Home, CTRL);
        for _ in 0..state[..start].chars().count() {
            field.key(Key::Right, NONE);
        }
        for _ in 0..state[start + 1..end].chars().count() {
            field.key(Key::Right, SHIFT);
        }
        field
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.app.press_key(key, modifiers);
    }

    fn ctrl(&mut self, c: char) {
        self.key(Key::Char(c), CTRL);
    }

    fn text(&self) -> String {
        self.text.get()
    }

    /// The text with the selection in brackets. Leaves the field as it was.
    fn state(&mut self) -> String {
        let clipboard = self.app.clipboard_text().unwrap_or_default();
        self.app.set_clipboard_text("");
        self.ctrl('c');
        let selected = self.app.clipboard_text().unwrap_or_default();
        self.app.set_clipboard_text(&clipboard);
        self.app.type_text("¦");
        let state = self.text().replace('¦', &format!("[{selected}]"));
        self.ctrl('z');
        state
    }

    /// Window coordinates of the middle of char `col` of `line`, plus `dx`.
    fn at(&self, col: f64, line: f64) -> Point {
        let b = self.app.bounds_of(self.id);
        Point::new(
            b.x0 + PAD_X + (col + 0.5) * CHAR_W,
            b.y0 + 16.0 + line * 19.25,
        )
    }

    fn press(&mut self, pos: Point, clicks: u8, modifiers: Modifiers) {
        self.app.tree.dispatch_event(&Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count: clicks,
            modifiers,
        });
        self.app.pump_frame();
    }

    fn release(&mut self, pos: Point) {
        self.app.tree.dispatch_event(&Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: NONE,
        });
        self.app.pump_frame();
    }

    fn ime(&mut self, event: ImeEvent) {
        self.app.tree.dispatch_event(&Event::Ime(event));
        self.app.pump_frame();
    }

    fn preedit(&mut self, text: &str) {
        self.ime(ImeEvent::Preedit {
            text: text.to_owned(),
            cursor: Some((text.len(), text.len())),
        });
    }
}

const BOTH: [Kind; 2] = [Kind::Single, Kind::Multi];

/// `(before, key, modifiers, after)`
type Case = (&'static str, Key, Modifiers, &'static str);

fn check(kinds: &[Kind], cases: &[Case]) {
    for &kind in kinds {
        for &(before, key, modifiers, after) in cases {
            let mut field = Field::with_state(kind, before);
            assert_eq!(field.state(), before, "{kind:?}: test setup");
            field.app.set_clipboard_text("CLIP");
            field.key(key, modifiers);
            assert_eq!(
                field.state(),
                after,
                "{kind:?}: {modifiers:?} {key:?} on {before:?}"
            );
        }
    }
}

#[test]
fn caret_movement_and_selection() {
    check(
        &BOTH,
        &[
            ("foo b[]ar", Key::Left, NONE, "foo []bar"),
            ("foo b[]ar", Key::Right, NONE, "foo ba[]r"),
            ("f[oo b]ar", Key::Left, NONE, "f[]oo bar"),
            ("f[oo b]ar", Key::Right, NONE, "foo b[]ar"),
            ("f[oo b]ar", Key::Left, SHIFT, "f[oo ]bar"),
            ("foo b[]ar", Key::Left, SHIFT, "foo [b]ar"),
            ("[]foo", Key::Left, NONE, "[]foo"),
            ("foo[]", Key::Right, NONE, "foo[]"),
            ("foo b[]ar", Key::Left, CTRL, "foo []bar"),
            ("foo []bar", Key::Left, CTRL, "[]foo bar"),
            ("foo b[]ar", Key::Left, CTRL_SHIFT, "foo [b]ar"),
            ("foo b[]ar", Key::Home, NONE, "[]foo bar"),
            ("foo b[]ar", Key::End, NONE, "foo bar[]"),
            ("foo b[]ar", Key::Home, SHIFT, "[foo b]ar"),
            ("foo b[]ar", Key::End, SHIFT, "foo b[ar]"),
            ("foo b[]ar", Key::Home, CTRL, "[]foo bar"),
            ("foo b[]ar", Key::End, CTRL, "foo bar[]"),
            ("foo b[]ar", Key::Home, CTRL_SHIFT, "[foo b]ar"),
            ("foo b[]ar", Key::End, CTRL_SHIFT, "foo b[ar]"),
            ("foo b[]ar", Key::Char('a'), CTRL, "[foo bar]"),
        ],
    );
}

#[test]
fn ctrl_right_and_ctrl_delete_go_to_the_next_word_on_windows() {
    let cases: &[Case] = if cfg!(windows) {
        &[
            ("f[]oo bar", Key::Right, CTRL, "foo []bar"),
            ("f[]oo bar", Key::Right, CTRL_SHIFT, "f[oo ]bar"),
            ("f[]oo bar", Key::Delete, CTRL, "f[]bar"),
        ]
    } else {
        &[
            ("f[]oo bar", Key::Right, CTRL, "foo[] bar"),
            ("f[]oo bar", Key::Right, CTRL_SHIFT, "f[oo] bar"),
            ("f[]oo bar", Key::Delete, CTRL, "f[] bar"),
        ]
    };
    check(&BOTH, cases);
}

#[test]
fn deletion_and_clipboard_keys() {
    check(
        &BOTH,
        &[
            ("foo[]", Key::Backspace, NONE, "fo[]"),
            ("foo[]", Key::Backspace, SHIFT, "fo[]"),
            ("[]foo", Key::Backspace, NONE, "[]foo"),
            ("[]foo", Key::Delete, NONE, "[]oo"),
            ("foo[]", Key::Delete, NONE, "foo[]"),
            ("f[o]o", Key::Delete, NONE, "f[]o"),
            ("foo bar[]", Key::Backspace, CTRL, "foo []"),
            ("foo b[a]r", Key::Backspace, CTRL, "foo b[]r"),
            ("foo b[]ar", Key::Backspace, CTRL_SHIFT, "[]ar"),
            ("f[o]o", Key::Char('v'), CTRL, "fCLIP[]o"),
            ("f[o]o", Key::Char('v'), CTRL_SHIFT, "fCLIP[]o"),
            ("f[o]o", Key::Insert, SHIFT, "fCLIP[]o"),
            ("f[o]o", Key::Char('x'), CTRL, "f[]o"),
            ("f[o]o", Key::Delete, SHIFT, "f[]o"),
            ("f[o]o", Key::Char('X'), CTRL, "f[]o"),
            // Not shortcuts.
            ("f[o]o", Key::Char('x'), CTRL.union(ALT), "f[o]o"),
        ],
    );
    for (key, modifiers) in [(Key::Char('c'), CTRL), (Key::Insert, CTRL)] {
        let mut field = Field::with_state(Kind::Single, "f[o]o");
        field.key(key, modifiers);
        assert_eq!(field.app.clipboard_text().as_deref(), Some("o"));
        assert_eq!(field.state(), "f[o]o");
    }
}

#[test]
fn multi_line_movement() {
    check(
        &[Kind::Multi],
        &[
            ("ab\nc[]d\nef", Key::Up, NONE, "a[]b\ncd\nef"),
            ("ab\nc[]d\nef", Key::Down, NONE, "ab\ncd\ne[]f"),
            ("ab\nc[]d\nef", Key::Up, SHIFT, "a[b\nc]d\nef"),
            ("a[]b\ncd", Key::Up, NONE, "[]ab\ncd"),
            ("ab\nc[]d", Key::Down, NONE, "ab\ncd[]"),
            ("ab\nc[]d", Key::Home, NONE, "ab\n[]cd"),
            ("ab\nc[]d", Key::Home, CTRL, "[]ab\ncd"),
            ("a[]b\ncd", Key::End, NONE, "ab[]\ncd"),
            ("a[]b\ncd", Key::End, CTRL_SHIFT, "a[b\ncd]"),
            ("ab\nc[]d", Key::Up, CTRL, "ab\n[]cd"),
            ("ab\n[]cd", Key::Up, CTRL, "[]ab\ncd"),
            ("a[]b\ncd", Key::Down, CTRL, "ab\n[]cd"),
            ("ab\n[]cd", Key::Left, CTRL, "[]ab\ncd"),
            (
                "1\n2\n3\n4\n5\n6\n7\n8\n9[]",
                Key::PageUp,
                NONE,
                "1\n2\n3\n4\n5[]\n6\n7\n8\n9",
            ),
            (
                "1[]\n2\n3\n4\n5\n6\n7\n8",
                Key::PageDown,
                SHIFT,
                "1[\n2\n3\n4\n5]\n6\n7\n8",
            ),
            ("a[]b", Key::Enter, NONE, "a\n[]b"),
            ("a[]b", Key::Enter, SHIFT, "a\n[]b"),
        ],
    );
}

#[test]
fn vertical_movement_remembers_the_column_across_short_lines() {
    let mut field = Field::with_state(Kind::Multi, "abcd[]e\nx\nabcde");
    field.key(Key::Down, NONE);
    field.key(Key::Down, NONE);
    assert_eq!(field.state(), "abcde\nx\nabcd[]e");
}

#[test]
fn single_line_leaves_vertical_keys_and_enter_to_the_application() {
    use std::cell::RefCell;
    use std::rc::Rc;
    struct Spy(Rc<RefCell<Vec<Key>>>);
    impl sagui_core::tree::Widget for Spy {
        fn measure(
            &mut self,
            cx: &mut sagui_core::tree::TreeLayoutCx<'_>,
            children: &[NodeId],
            constraints: sagui_core::geometry::BoxConstraints,
        ) -> Size {
            cx.measure_child(children[0], constraints)
        }
        fn paint(
            &self,
            _: &mut sagui_core::render::PaintCx<'_>,
            _: Rect,
            _: sagui_core::tree::NodeFlags,
        ) {
        }
        fn event(
            &mut self,
            _: &mut sagui_core::tree::Cx<'_>,
            event: &Event,
            _: Rect,
            _: sagui_core::tree::NodeFlags,
        ) -> sagui_core::event::Propagation {
            if let Event::KeyDown { key, .. } = event {
                self.0.borrow_mut().push(*key);
            }
            sagui_core::event::Propagation::Continue
        }
    }
    struct SpyView(Rc<RefCell<Vec<Key>>>);
    impl View for SpyView {
        fn build(self, tree: &mut UiTree) -> NodeId {
            let child = text_box(RwSignal::new("a".to_owned())).build(tree);
            tree.insert_widget(Spy(self.0), smallvec::smallvec![child])
        }
    }
    let keys = Rc::new(RefCell::new(vec![]));
    let mut app = TestHarness::new(SpyView(keys.clone()));
    app.press_key(Key::Tab, NONE);
    keys.borrow_mut().clear();
    for key in [Key::Up, Key::Down, Key::PageDown, Key::Enter, Key::Left] {
        app.press_key(key, NONE);
    }
    assert_eq!(
        *keys.borrow(),
        [Key::Up, Key::Down, Key::PageDown, Key::Enter]
    );
}

#[test]
fn mouse_selects_words_and_lines() {
    for kind in BOTH {
        let mut field = Field::new(kind, "foo bar_x, baz");
        // The right half of the last letter is still that word.
        for col in [4.0, 8.4] {
            field.press(field.at(col, 0.0), 2, NONE);
            field.release(field.at(col, 0.0));
            assert_eq!(field.state(), "foo [bar_x], baz", "{kind:?} {col}");
        }
        field.press(field.at(5.0, 0.0), 3, NONE);
        field.release(field.at(5.0, 0.0));
        assert_eq!(field.state(), "[foo bar_x, baz]", "{kind:?}");

        // Dragging after a double click adds whole words, in both directions.
        field.press(field.at(5.0, 0.0), 2, NONE);
        field.app.move_to(field.at(12.0, 0.0));
        assert_eq!(field.state(), "foo [bar_x, baz]", "{kind:?}");
        field.press(field.at(5.0, 0.0), 2, NONE);
        field.app.move_to(field.at(1.0, 0.0));
        assert_eq!(field.state(), "[foo bar_x], baz", "{kind:?}");
        field.release(field.at(1.0, 0.0));

        // Shift+click extends from the caret, and moving afterwards does not.
        field.press(field.at(3.6, 0.0), 1, NONE);
        field.release(field.at(3.6, 0.0));
        field.press(field.at(9.6, 0.0), 1, SHIFT);
        field.release(field.at(9.6, 0.0));
        field.app.move_to(field.at(1.0, 0.0));
        assert_eq!(field.state(), "foo [bar_x,] baz", "{kind:?}");
    }
    let mut field = Field::new(Kind::Multi, "one two\nthree\nfour");
    field.press(field.at(1.0, 1.0), 3, NONE);
    assert_eq!(field.state(), "one two\n[three\n]four");
}

#[test]
fn click_tracker_counts_to_three_and_starts_over() {
    use sagui_core::event::ClickTracker;
    let mut clicks = ClickTracker::default();
    let mut press = |ms: u64, x: f64| {
        clicks.press(
            Duration::from_millis(ms),
            Point::new(x, 0.0),
            MouseButton::Left,
            4.0,
        )
    };
    assert_eq!([press(0, 0.0), press(200, 1.0), press(400, 1.0)], [1, 2, 3]);
    assert_eq!([press(600, 1.0), press(800, 1.0)], [1, 2]);
    assert_eq!(press(900, 50.0), 1, "elsewhere");
    assert_eq!(press(2000, 50.0), 1, "too late");
}

fn carets(app: &TestHarness) -> Vec<Rect> {
    app.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRect { rect, .. } if (rect.width() - 1.5).abs() < 1e-6 => {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn long_single_line_text_scrolls_with_the_caret() {
    let long = "abcdefghij".repeat(10);
    let mut field = Field::sized(Kind::Single, &long, 120.0);
    let b = field.app.bounds_of(field.id);
    let visible = |app: &TestHarness| {
        let caret = carets(app)[0];
        caret.x0 >= b.x0 && caret.x1 <= b.x1
    };
    field.key(Key::End, NONE);
    assert!(visible(&field.app), "after End");
    // Clicks land on what is shown, not on the unscrolled text.
    let pos = Point::new(b.x0 + PAD_X + 1.0, b.center().y);
    field.press(pos, 1, NONE);
    field.release(pos);
    field.app.type_text("#");
    assert!(field.text().find('#').unwrap() > 80, "{}", field.text());
    field.key(Key::Home, NONE);
    assert!(visible(&field.app), "after Home");
    field.key(Key::End, NONE);
    field.app.type_text("typed");
    assert!(visible(&field.app), "while typing");

    // Without focus the start of the text shows.
    let mut id = NodeId::default();
    let text = RwSignal::new(long.clone());
    let mut app = TestHarness::new(
        vstack((
            text_box(text).width(120.0).capture_id(&mut id),
            button("ok"),
        ))
        .padding(10.0),
    );
    let origin = |app: &TestHarness| {
        app.commands().iter().find_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. } if *text == long => Some(origin.x),
            _ => None,
        })
    };
    let start = origin(&app);
    app.press_key(Key::Tab, NONE);
    app.press_key(Key::End, NONE);
    assert!(origin(&app) < start);
    app.press_key(Key::Tab, NONE);
    assert_eq!(origin(&app), start);
}

#[test]
fn a_drag_held_outside_keeps_scrolling_until_the_end() {
    for (kind, text) in [
        (Kind::Single, "abcdefghij".repeat(10)),
        (Kind::Multi, "line\n".repeat(40)),
    ] {
        let mut field = Field::sized(kind, &text, 120.0);
        let b = field.app.bounds_of(field.id);
        let start = field.at(0.0, 0.0);
        field.press(start, 1, NONE);
        field.app.move_to(Point::new(b.x1 + 15.0, b.y1 + 15.0));
        let selected = |field: &mut Field| {
            field.ctrl('c');
            field.app.clipboard_text().unwrap().len()
        };
        let first = selected(&mut field);
        for _ in 0..4 {
            field.app.advance_time(Duration::from_millis(60));
        }
        let second = selected(&mut field);
        assert!(second > first, "{kind:?}: {second} > {first}");
        for _ in 0..200 {
            field.app.advance_time(Duration::from_millis(60));
        }
        assert!(selected(&mut field) >= text.len() - 1, "{kind:?}");
        field.release(start);
        let frames = field.app.frames_rendered();
        field.app.advance_time(Duration::from_millis(60));
        assert_eq!(field.app.frames_rendered(), frames, "idle after release");
    }
}

#[test]
fn focusing_with_the_keyboard_selects_everything_in_single_line_fields() {
    assert_eq!(Field::new(Kind::Single, "foo").state(), "[foo]");
    assert_eq!(Field::new(Kind::Multi, "foo").state(), "foo[]");
    // A click places the caret instead.
    let mut id = NodeId::default();
    let text = RwSignal::new("foo".to_owned());
    let mut app = TestHarness::new(text_box(text).capture_id(&mut id));
    let b = app.bounds_of(id);
    app.click_at(Point::new(b.x0 + PAD_X + CHAR_W, b.center().y));
    app.type_text("-");
    assert_eq!(text.get(), "f-oo");
}

#[test]
fn undo_goes_word_by_word_and_restores_the_selection() {
    for kind in BOTH {
        let mut field = Field::with_state(kind, "[x]");
        for c in "one two".chars() {
            field.app.type_text(&c.to_string());
        }
        for _ in 0..2 {
            field.key(Key::Backspace, NONE);
        }
        let mut undone = vec![];
        for _ in 0..4 {
            field.ctrl('z');
            undone.push(field.text());
        }
        assert_eq!(undone, ["one two", "one ", "x", "x"], "{kind:?}");
        for _ in 0..3 {
            field.key(Key::Char('Z'), CTRL_SHIFT);
        }
        assert_eq!(field.text(), "one t");
        for _ in 0..3 {
            field.key(Key::Backspace, ALT);
        }
        // Typing replaces the restored selection.
        field.app.type_text("y");
        assert_eq!(field.text(), "y");

        // Moving the caret starts a new step.
        field.app.type_text("a");
        field.key(Key::Left, NONE);
        field.app.type_text("b");
        field.ctrl('z');
        assert_eq!(field.text(), "ya");
    }
}

#[test]
fn text_set_by_the_application_starts_a_new_undo_history() {
    let mut field = Field::new(Kind::Multi, "");
    field.app.type_text("first document");
    field.text.set("second".to_owned());
    field.app.pump_frame();
    field.ctrl('z');
    assert_eq!(field.text(), "second");
}

#[test]
fn emoji_and_combined_accents_are_one_character() {
    let family = "👨\u{200d}👩\u{200d}👧";
    for kind in BOTH {
        let mut field = Field::new(kind, &format!("a{family}e\u{301}"));
        field.key(Key::End, NONE);
        field.key(Key::Left, NONE);
        field.key(Key::Left, NONE);
        field.app.type_text("|");
        assert_eq!(field.text(), format!("a|{family}e\u{301}"), "{kind:?}");
        field.key(Key::Delete, NONE);
        assert_eq!(field.text(), "a|e\u{301}", "{kind:?}");
        field.key(Key::End, NONE);
        field.key(Key::Backspace, NONE);
        assert_eq!(field.text(), "a|e", "{kind:?}");
    }
}

#[test]
fn ime_text_shows_while_composing_and_undoes_as_one_step() {
    for kind in BOTH {
        let mut field = Field::with_state(kind, "a[b]c");
        field.preedit("に");
        assert_eq!(field.text(), "aにc");
        field.preedit("にほん");
        assert_eq!(field.text(), "aにほんc");
        assert!(field.app.drawn_texts().contains(&"aにほんc"), "{kind:?}");
        assert!(field.app.tree.ime_cursor_area().is_some());
        // What a commit looks like: the preedit is cleared first.
        field.preedit("");
        field.ime(ImeEvent::Commit("日本".to_owned()));
        assert_eq!(field.text(), "a日本c", "{kind:?}");
        field.ctrl('z');
        assert_eq!(field.state(), "a[b]c", "{kind:?}");

        field.preedit("x");
        field.ime(ImeEvent::Disabled);
        assert_eq!(field.state(), "a[b]c", "{kind:?}: cancelled");
    }
}

/// Clicks a context menu entry by its text.
fn choose(app: &mut TestHarness, message: Message) {
    let locale = Localization::bundled().unwrap();
    let label = locale.message(message);
    let pos = app
        .commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. } if text == label => Some(*origin),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{label} not shown: {:?}", app.drawn_texts()));
    app.click_at(Point::new(pos.x + 4.0, pos.y + 6.0));
    assert!(!app.has_open_popups(), "{label} is enabled");
}

#[test]
fn context_menu_edits_can_be_undone() {
    for kind in BOTH {
        let mut field = Field::with_state(kind, "foo [bar] baz");
        field.app.set_clipboard_text("new");
        let inside = field.at(5.0, 0.0);
        field.app.right_click_at(inside);
        choose(&mut field.app, Message::Paste);
        assert_eq!(field.state(), "foo new[] baz", "{kind:?}");
        field.app.right_click_at(inside);
        choose(&mut field.app, Message::Undo);
        assert_eq!(field.state(), "foo [bar] baz", "{kind:?}");
        field.app.right_click_at(inside);
        choose(&mut field.app, Message::Cut);
        assert_eq!(field.app.clipboard_text().as_deref(), Some("bar"));
        field.ctrl('z');
        field.app.right_click_at(inside);
        choose(&mut field.app, Message::Delete);
        assert_eq!(field.state(), "foo [] baz", "{kind:?}");
        field.app.right_click_at(inside);
        choose(&mut field.app, Message::SelectAll);
        assert_eq!(field.state(), "[foo  baz]", "{kind:?}");

        // A right click elsewhere moves the caret there first.
        field.key(Key::Home, NONE);
        field.app.right_click_at(field.at(3.6, 0.0));
        choose(&mut field.app, Message::Paste);
        assert_eq!(field.state(), "foo bar[] baz", "{kind:?}");

        for (key, modifiers) in [(Key::ContextMenu, NONE), (Key::F(10), SHIFT)] {
            field.key(key, modifiers);
            assert!(field.app.has_open_popups(), "{kind:?} {key:?}");
            field.key(Key::Escape, NONE);
        }
    }
}

#[test]
fn right_click_focuses_the_field() {
    let mut id = NodeId::default();
    let text = RwSignal::new("foo".to_owned());
    let mut app = TestHarness::new(vstack((
        button("other"),
        text_box(text).capture_id(&mut id),
    )));
    app.set_clipboard_text("!");
    let b = app.bounds_of(id);
    app.right_click_at(Point::new(b.x0 + PAD_X + CHAR_W, b.center().y));
    assert_eq!(app.focused(), Some(id));
    choose(&mut app, Message::Paste);
    assert_eq!(text.get(), "f!oo");
}

#[test]
fn password_fields_do_not_reveal_words_or_contents() {
    let secret = RwSignal::new("two words".to_owned());
    let mut id = NodeId::default();
    let mut app = TestHarness::new(vstack((password_box(secret).capture_id(&mut id),)));
    app.press_key(Key::Tab, NONE);
    app.set_clipboard_text("before");
    app.press_key(Key::Char('c'), CTRL);
    app.press_key(Key::Char('x'), CTRL);
    assert_eq!(app.clipboard_text().as_deref(), Some("before"));
    assert_eq!(secret.get(), "two words");

    app.press_key(Key::End, NONE);
    app.press_key(Key::Left, CTRL);
    app.type_text("^");
    assert_eq!(secret.get(), "^two words", "no stop between the words");
    let b = app.bounds_of(id);
    app.double_click_at(Point::new(b.x0 + 20.0, b.center().y));
    app.type_text("n");
    assert_eq!(secret.get(), "n", "a double click selects everything");
}

#[test]
fn numeric_field_can_be_typed_into() {
    let value = RwSignal::new(10.0);
    let mut id = NodeId::default();
    let mut app = TestHarness::new(vstack((
        numeric_up_down(value)
            .range(5.0, 200.0)
            .clamp(true)
            .decimals(1)
            .capture_id(&mut id),
        button("next"),
    )));
    let shown = |v: f64| {
        let locale = Localization::bundled().unwrap();
        locale.formats().format_decimal(v, 1)
    };
    app.press_key(Key::Tab, NONE);
    app.type_text("4");
    assert_eq!(value.get(), 10.0, "below the range: maybe not finished");
    app.type_text("2x");
    app.type_text(".");
    app.type_text("5");
    assert_eq!(value.get(), 42.5);
    assert!(app.drawn_texts().contains(&"42.5"));
    app.press_key(Key::Up, NONE);
    assert_eq!(value.get(), 43.5);
    assert!(app.drawn_texts().contains(&shown(43.5).as_str()));

    app.press_key(Key::Char('a'), CTRL);
    app.type_text("999");
    app.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), 200.0, "clamped");
    assert!(app.drawn_texts().contains(&shown(200.0).as_str()));

    app.press_key(Key::Char('a'), CTRL);
    app.press_key(Key::Backspace, NONE);
    app.type_text("7");
    app.press_key(Key::Backspace, NONE);
    assert!(!app.drawn_texts().contains(&shown(7.0).as_str()));
    app.press_key(Key::Tab, NONE);
    assert_eq!(value.get(), 7.0);
    assert!(app.drawn_texts().contains(&shown(7.0).as_str()), "restored");

    value.set(12.0);
    app.pump_frame();
    assert!(app.drawn_texts().contains(&shown(12.0).as_str()));
}

/// What an on-screen keyboard does with the text it is given.
fn replace(app: &mut TestHarness, range: std::ops::Range<usize>, text: &str, caret: usize) {
    app.tree.dispatch_event(&Event::ReplaceText {
        range,
        text: text.to_owned(),
        selection: (caret, caret),
        composing: None,
    });
    app.pump_frame();
}

fn input_state(app: &TestHarness) -> Option<(String, (usize, usize))> {
    app.tree
        .text_input_state()
        .map(|state| (state.text.to_owned(), state.selection))
}

#[test]
fn a_keyboard_replaces_a_range_as_one_edit() {
    for kind in BOTH {
        let mut field = Field::new(kind, "");
        field.app.type_text("ola tambe");
        assert_eq!(input_state(&field.app), Some(("ola tambe".into(), (9, 9))));
        // A suggestion takes the word's place; offsets are bytes.
        replace(&mut field.app, 4..9, "tamb\u{e9}m ", 12);
        assert_eq!(field.text(), "ola tamb\u{e9}m ", "{kind:?}");
        assert_eq!(input_state(&field.app).unwrap().1, (12, 12));
        field.ctrl('z');
        assert_eq!(field.text(), "ola tambe", "{kind:?}: one undo step");
        // A caret moved by the keyboard, without an edit.
        replace(&mut field.app, 0..0, "", 1);
        assert_eq!(input_state(&field.app).unwrap().1, (1, 1));
    }
}

#[test]
fn a_keyboards_edit_follows_the_rules_of_typing() {
    let text = RwSignal::new(String::new());
    let changes = RwSignal::new(0);
    let mut app = TestHarness::new(vstack((text_box(text)
        .max_length(4)
        .on_change(move |_| changes.update(|n| *n += 1))
        .width(200.0),)))
    .with_size(400.0, 200.0);
    app.press_key(Key::Tab, NONE);
    replace(&mut app, 0..0, "abcdef", 6);
    assert_eq!(text.get(), "abcd");
    assert_eq!(input_state(&app), Some(("abcd".into(), (4, 4))));
    assert_eq!(changes.get(), 1);
}

#[test]
fn a_code_box_takes_a_keyboards_edit() {
    let code = RwSignal::new("let a".to_owned());
    let mut app = TestHarness::new(vstack((sagui_widgets::code_box(code).size(300.0, 120.0),)))
        .with_size(400.0, 200.0);
    app.press_key(Key::Tab, NONE);
    assert_eq!(input_state(&app).unwrap().0, "let a");
    replace(&mut app, 4..5, "answer\n", 11);
    assert_eq!(code.get(), "let answer\n");
}

#[test]
fn a_password_is_not_given_to_a_keyboard() {
    let text = RwSignal::new("secret".to_owned());
    let mut app = TestHarness::new(vstack((password_box(text).width(200.0),)));
    app.press_key(Key::Tab, NONE);
    assert_eq!(input_state(&app), None);
}
