//! Where a press leaves the keyboard focus.
#![cfg(feature = "headless")]

use sagui::core::event::Key;
use sagui::core::id::NodeId;
use sagui::headless::TestApp;
use sagui::prelude::*;

fn app<V: View>(view: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(600, 400).mount(view)
}

fn email() -> impl View {
    text_input(signal(String::new())).label("Email").required()
}

/// The field, with focus in it, and `below` somewhere under it.
fn with_field<V: View>(below: impl FnOnce() -> V + 'static) -> (TestApp, NodeId) {
    let mut ui = app(move || col![email(), below()].gap(16).padding(24));
    ui.input("Email").click();
    let field = ui.focused().expect("the field takes focus");
    (ui, field)
}

fn press_text(ui: &mut TestApp, text: &str) {
    let at = ui.by_text(text).bounds().center();
    ui.click_at(at);
}

const EMPTY: Point = Point::new(580.0, 390.0);

#[test]
fn empty_space_and_plain_text_take_the_focus_away() {
    for on_text in [false, true] {
        let (mut ui, _) = with_field(|| text("plain text"));
        if on_text {
            press_text(&mut ui, "plain text");
        } else {
            ui.click_at(EMPTY);
        }
        assert_eq!(ui.focused(), None, "on text: {on_text}");
        assert!(ui.drawn_texts().contains(&"This field is required"));
    }
}

#[test]
fn tab_goes_on_from_the_pressed_place() {
    for (key, wanted) in [(Modifiers::empty(), "After"), (Modifiers::SHIFT, "Before")] {
        for on_text in [true, false] {
            let mut ui = app(|| {
                col![
                    button("First"),
                    button("Before"),
                    col![text("middle")].size(200, 80),
                    button("After"),
                    button("Last"),
                ]
                .gap(8)
            });
            let text = ui.by_text("middle").bounds();
            let at = if on_text {
                text.center()
            } else {
                Point::new(text.x0 + 100.0, text.y1 + 30.0)
            };
            ui.click_at(at);
            ui.press_key(Key::Tab, key);
            let expected = ui.button(wanted).resolve().owner;
            assert_eq!(ui.focused(), Some(expected), "{wanted}, on text: {on_text}");
        }
    }
}

#[test]
fn another_control_takes_the_focus() {
    let (mut ui, field) = with_field(|| button("Other"));
    ui.button("Other").click();
    assert!(ui.focused().is_some_and(|id| id != field));
}

#[test]
fn a_disabled_control_leaves_the_focus() {
    let (mut ui, field) = with_field(|| col![button("Off").enabled(false)]);
    let at = ui.button("Off").bounds().center();
    ui.click_at(at);
    assert_eq!(ui.focused(), Some(field));
}

#[test]
fn a_menu_bar_and_a_tool_bar_leave_the_focus() {
    let (mut ui, field) = with_field(|| {
        col![
            menu_bar(vec![("File", vec![MenuItem::action("Open", |_| {})])]),
            tool_bar((button("Bold"), text("plain"))),
        ]
    });
    ui.button("Bold").click();
    assert_eq!(ui.focused(), Some(field), "tool bar button");
    press_text(&mut ui, "plain");
    assert_eq!(ui.focused(), Some(field), "tool bar space");
    press_text(&mut ui, "File");
    assert_eq!(ui.focused(), Some(field), "menu bar");
    press_text(&mut ui, "Open");
    assert_eq!(ui.focused(), Some(field), "menu item");
}

#[test]
fn a_tool_bar_item_still_takes_focus_when_nothing_has_it() {
    let mut ui = app(|| tool_bar((button("Bold"),)));
    ui.button("Bold").click();
    assert!(ui.focused().is_some());
}

#[test]
fn a_select_in_a_tool_bar_still_takes_focus() {
    let (mut ui, field) = with_field(|| {
        tool_bar((select(signal(vec!["One", "Two"]), |w: &&str| *w).field_label("Pick"),))
    });
    let b = ui.by_role(sagui::core::accesskit::Role::ComboBox).bounds();
    ui.click_at(b.center());
    assert!(ui.focused().is_some_and(|id| id != field));
}

#[test]
fn a_window_drag_area_leaves_the_focus() {
    let (mut ui, field) = with_field(|| window_drag_area(col![text("Title")].size(300, 40)));
    press_text(&mut ui, "Title");
    assert_eq!(ui.focused(), Some(field));
}

#[test]
fn a_scroll_bar_leaves_the_focus() {
    let mut ui = app(|| {
        col![
            email(),
            scroll(col![text("top")].size(200, 900))
                .height(100)
                .test_id("scroll"),
        ]
    });
    ui.input("Email").click();
    let field = ui.focused();
    let b = ui.by_test_id("scroll").bounds();
    ui.click_at(Point::new(b.x1 - 3.0, b.y1 - 10.0));
    assert_eq!(ui.focused(), field);
}

#[test]
fn a_splitter_leaves_the_focus() {
    let mut ui = app(|| {
        hsplitter(signal(0.5), col![email()], text("right"))
            .frame_height(200.0)
            .test_id("split")
    });
    ui.input("Email").click();
    let field = ui.focused();
    let b = ui.by_test_id("split").bounds();
    let right = ui.by_text("right").bounds().x0;
    ui.click_at(Point::new(right - 3.0, b.center().y));
    assert_eq!(ui.focused(), field);
}

#[test]
fn a_toast_leaves_the_focus() {
    let notes = toasts();
    let mut ui = app(move || toast_host(notes, col![email()]));
    ui.input("Email").click();
    let field = ui.focused();
    notes.show("Saved all of it");
    press_text(&mut ui, "Saved all of it");
    assert_eq!(ui.focused(), field);
}

#[test]
fn a_list_keeps_the_focus_on_its_empty_space() {
    let mut ui = app(|| {
        col![
            list(signal(vec![1, 2]), |n: &i32| *n)
                .format_label(|n| n.to_string())
                .height(200.0)
                .test_id("list")
        ]
    });
    press_text(&mut ui, "1");
    let focused = ui.focused().expect("the list takes focus");
    let b = ui.by_test_id("list").bounds();
    ui.click_at(Point::new(b.center().x, b.y1 - 10.0));
    assert_eq!(ui.focused(), Some(focused));
}

#[test]
fn a_popup_that_keeps_focus_on_its_opener_keeps_it() {
    let open = signal(false);
    let mut ui =
        app(move || col![popup(open, email(), || col![text("in the popup")].size(200, 80))]);
    ui.input("Email").click();
    let field = ui.focused();
    open.set(true);
    press_text(&mut ui, "in the popup");
    assert_eq!(ui.focused(), field);
    // A press elsewhere closes it, and the focus goes where the press did.
    ui.click_at(EMPTY);
    assert!(!open.get());
    // That press only closed it, and gave the opener its focus back.
    assert_eq!(ui.focused(), field);
    ui.click_at(EMPTY);
    assert_eq!(ui.focused(), None);
}

#[test]
fn a_dialog_loses_the_caret_on_its_empty_space_and_keeps_tab_inside() {
    let open = signal(true);
    let mut ui = app(move || {
        col![
            button("Outside"),
            dialog(open, move || col![text("Heading"), email(), button("Ok")])
        ]
    });
    ui.input("Email").click();
    press_text(&mut ui, "Heading");
    assert_eq!(ui.focused(), None);
    assert!(ui.drawn_texts().contains(&"This field is required"));
    ui.press_key(Key::Tab, Modifiers::empty());
    let field = ui.input("Email").resolve().owner;
    assert_eq!(ui.focused(), Some(field));
}

#[test]
fn a_press_in_a_popup_that_takes_focus_does_not_close_it_on_the_next_tab() {
    let open = signal(false);
    let mut ui = app(move || {
        col![
            popup(open, button("Anchor"), || {
                col![text("Heading"), button("In"), button("Also")]
            })
            .focus(PopupFocus::MoveInside)
        ]
    });
    open.set(true);
    press_text(&mut ui, "Heading");
    ui.press_key(Key::Tab, Modifiers::empty());
    assert!(open.get());
    let inside = ui.button("In").resolve().owner;
    assert_eq!(ui.focused(), Some(inside));
}

#[test]
fn keys_go_to_an_open_menu_and_not_to_the_field() {
    let value = signal(String::new());
    let mut ui = app(move || {
        col![
            text_input(value).label("Email"),
            menu_bar(vec![("File", vec![MenuItem::action("Open", |_| {})])]),
        ]
    });
    ui.input("Email").click();
    ui.type_text("ab");
    let field = ui.focused();
    press_text(&mut ui, "File");
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.type_text("q");
    assert_eq!(value.get(), "ab");
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.type_text("c");
    assert_eq!(value.get(), "abc");
    assert_eq!(ui.focused(), field);
}

#[test]
fn left_and_right_move_between_menus_while_a_field_is_focused() {
    let value = signal(String::new());
    let picked = signal(Vec::new());
    let menu = move |title: &'static str, item: &'static str| {
        let run = move |_: &mut Cx<'_>| picked.update(|p| p.push(item));
        (title, vec![MenuItem::action(item, run)])
    };
    let mut ui = app(move || {
        col![
            text_input(value).label("Email"),
            menu_bar(vec![menu("File", "Open"), menu("Edit", "Cut")]),
        ]
    });
    ui.input("Email").click();
    ui.type_text("ab");
    let field = ui.focused();
    press_text(&mut ui, "File");
    for (key, shown, hidden) in [(Key::Right, "Cut", "Open"), (Key::Left, "Open", "Cut")] {
        ui.press_key(key, Modifiers::empty());
        let texts = ui.drawn_texts();
        assert!(
            texts.contains(&shown) && !texts.contains(&hidden),
            "{texts:?}"
        );
    }
    ui.press_key(Key::Right, Modifiers::empty());
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(picked.get(), ["Cut"]);
    assert_eq!((value.get().as_str(), ui.focused()), ("ab", field));
}

#[test]
fn keys_stay_with_the_menu_bar_from_inside_a_submenu() {
    let value = signal(String::new());
    let mut ui = app(move || {
        let more = MenuItem::submenu("More", vec![MenuItem::action("Deep", |_| {})]);
        col![
            text_input(value).label("Email"),
            menu_bar(vec![("File", vec![more])]),
        ]
    });
    ui.input("Email").click();
    press_text(&mut ui, "File");
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::empty());
    assert!(ui.drawn_texts().contains(&"Deep"));
    ui.type_text("q");
    assert_eq!(value.get(), "");
}

/// Presses at `at(bounds)` of the view under test, with focus in a field above it.
fn press_beside_a_field<V: View>(
    view: impl FnOnce() -> V + 'static,
    at: impl FnOnce(Rect) -> Point,
    what: &str,
) {
    let mut ui = app(move || col![email(), view().test_id("under")].gap(8));
    ui.input("Email").click();
    let field = ui.focused();
    let bounds = ui.by_test_id("under").bounds();
    ui.click_at(at(bounds));
    assert_eq!(ui.focused(), field, "{what}");
}

fn many() -> Signal<Vec<u32>> {
    signal((0..200).collect())
}

fn right_edge(b: Rect) -> Point {
    Point::new(b.x1 - 9.0, b.y1 - 30.0)
}

fn bottom_edge(b: Rect) -> Point {
    Point::new(b.x1 - 30.0, b.y1 - 9.0)
}

#[test]
fn the_scroll_bars_of_data_views_leave_the_focus() {
    press_beside_a_field(
        || {
            list(many(), |n: &u32| *n)
                .format_label(|n| n.to_string())
                .height(150.0)
        },
        right_edge,
        "list",
    );
    let wide = || {
        table(many(), |n: &u32| *n)
            .columns([
                Column::computed("A", |n: &u32| n.to_string()).width(500),
                Column::computed("B", |n: &u32| n.to_string()).width(500),
            ])
            .height(150.0)
    };
    press_beside_a_field(wide, right_edge, "table");
    press_beside_a_field(wide, bottom_edge, "table, across");
}

#[test]
fn the_scroll_bars_and_gutter_of_text_areas_leave_the_focus() {
    let long = || "a long line of text that goes on and on and on\n".repeat(100);
    let area = move || multi_line_text_box(signal(long())).size(200.0, 120.0);
    press_beside_a_field(area, right_edge, "text area");
    let code = move || {
        code_box(signal(long()))
            .line_numbers(true)
            .word_wrap(false)
            .size(200.0, 120.0)
    };
    press_beside_a_field(code, right_edge, "code box");
    press_beside_a_field(code, bottom_edge, "code box, across");
    press_beside_a_field(code, |b| Point::new(b.x0 + 8.0, b.y0 + 30.0), "gutter");
    press_beside_a_field(
        move || {
            code_box("fn main() {}")
                .line_numbers(true)
                .size(200.0, 120.0)
        },
        |b| Point::new(b.x0 + 8.0, b.y0 + 30.0),
        "read-only gutter",
    );
}

#[test]
fn a_text_area_still_takes_the_focus_on_its_text() {
    let mut ui = app(|| {
        col![
            email(),
            code_box(signal("fn main() {}".to_string()))
                .line_numbers(true)
                .size(200.0, 120.0)
                .test_id("under")
        ]
    });
    ui.input("Email").click();
    let field = ui.focused();
    let b = ui.by_test_id("under").bounds();
    ui.click_at(b.center());
    assert!(ui.focused().is_some_and(|id| Some(id) != field));
}

struct Leaf {
    name: &'static str,
    under: Vec<Leaf>,
}

/// How often the colour of the focus ring is drawn.
fn rings(ui: &mut TestApp) -> usize {
    let ring = format!("{:?}", Theme::sagui().colors.focus_ring);
    format!("{:?}", ui.commands()).matches(&ring).count()
}

/// The first arrow key after a click shows where the keyboard is, as in a browser.
#[test]
fn an_arrow_key_after_a_click_shows_the_keyboard_focus() {
    let leaf = |name| Leaf {
        name,
        under: Vec::new(),
    };
    let mut ui = app(move || {
        tree(
            signal(vec![leaf("One"), leaf("Two"), leaf("Three")]),
            |l: &Leaf| l.name,
        )
        .children(|l| &l.under)
        .label(|l| l.name)
        .height(200.0)
    });
    press_text(&mut ui, "One");
    let before = rings(&mut ui);
    ui.press_key(Key::Down, Modifiers::empty());
    assert!(rings(&mut ui) > before, "nothing shows the current row");
    // The next click hides it again.
    press_text(&mut ui, "Three");
    assert_eq!(rings(&mut ui), before);
}

#[test]
fn an_arrow_key_that_a_field_or_the_page_takes_shows_no_ring() {
    let (mut ui, _) = with_field(|| text("below"));
    let before = rings(&mut ui);
    ui.press_key(Key::Left, Modifiers::empty());
    assert_eq!(rings(&mut ui), before, "a field shows its caret");

    let mut ui = app(|| scroll_viewer(col![button("Save"), text("long").height(2000.0)]));
    press_text(&mut ui, "Save");
    let before = rings(&mut ui);
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(rings(&mut ui), before, "the page scrolled, not the button");
}
