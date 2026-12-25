//! Touch gestures that are given up, the order of Back, the focus across pages and
//! what the keyboard does with the widgets for phones.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::Role,
    core::event::{Event, MouseButton, Propagation},
    core::geometry::{BoxConstraints, Vec2},
    core::render::PaintCx,
    core::touch::TouchPhase::{Cancelled, Ended, Moved, Started},
    core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, Widget},
    headless::{self, TestHarness},
    prelude::*,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

const NONE: Modifiers = Modifiers::empty();

fn phone(view: impl View) -> TestHarness {
    sagui::use_text_tools();
    let theme = Theme::sagui().density(Density::Touch);
    let ui = TestHarness::new(view)
        .with_size(360.0, 720.0)
        .with_touch_screen();
    let mut ui = ui.bind_theme(theme);
    ui.pump_frame();
    ui
}

fn wait(ui: &mut TestHarness, ms: u64) {
    for _ in 0..ms / 16 + 1 {
        ui.advance_time(Duration::from_millis(16));
        ui.pump_frame();
    }
}

/// A finger that goes from `from` to `to` and stays down.
fn pull(ui: &mut TestHarness, from: Point, to: Point) {
    ui.touch(Started, 0, from);
    for step in 1..=10 {
        ui.advance_time(Duration::from_millis(16));
        ui.touch(Moved, 0, from.lerp(to, f64::from(step) / 10.0));
    }
    ui.advance_time(Duration::from_millis(200));
}

fn swipe(ui: &mut TestHarness, from: Point, to: Point) {
    pull(ui, from, to);
    ui.touch(Ended, 0, to);
}

fn shows(ui: &TestHarness, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

// --- Back ---

#[test]
fn back_goes_to_the_innermost_view_and_of_siblings_to_the_last() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let say = |name: &'static str| {
        let log = log.clone();
        move || log.borrow_mut().push(name)
    };
    let inner = signal(true);
    let nested = col![label("Text").on_back(inner, say("inner"))].on_back(true, say("outer"));
    let mut ui = phone(row![label("Side").on_back(true, say("side")), nested]);
    ui.go_back();
    inner.set(false);
    ui.go_back();
    assert_eq!(log.take(), ["inner", "outer"]);

    // Two on one view: the one put on first is inside the other.
    let mut ui = phone(
        label("Text")
            .on_back(true, say("first"))
            .on_back(true, say("second")),
    );
    ui.go_back();
    assert_eq!(log.take(), ["first"]);
}

#[test]
fn back_asks_a_page_before_it_closes_it_and_the_first_page_after_all() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let pages = Pages::new();
    let (home, page) = (signal(true), signal(true));
    let say = |name: &'static str, on: RwSignal<bool>| {
        let log = log.clone();
        move || {
            log.borrow_mut().push(name);
            on.set(false);
        }
    };
    let stack = page_stack(pages, label("Home").on_back(home, say("home", home)));
    let mut ui = phone(col![stack].on_back(true, {
        let log = log.clone();
        move || log.borrow_mut().push("outside")
    }));
    let ask = say("page", page);
    pages.push("Next", move || label("Next").on_back(page, ask.clone()));
    wait(&mut ui, 400);
    ui.go_back();
    assert_eq!(pages.depth(), 1);
    ui.go_back();
    assert_eq!(pages.depth(), 0, "then the page itself");
    wait(&mut ui, 400);
    ui.go_back();
    ui.go_back();
    assert_eq!(log.take(), ["page", "home", "outside"]);
}

#[test]
fn a_view_that_goes_takes_its_back_handler_with_it() {
    let held = Rc::new(());
    let shown = signal(false);
    let inside = held.clone();
    let mut ui = phone(col![when(shown, move || {
        let inside = inside.clone();
        label("Row").on_back(true, move || {
            let _ = &inside;
        })
    })]);
    let before = Rc::strong_count(&held);
    for _ in 0..50 {
        shown.set(true);
        ui.pump_frame();
        assert_eq!(Rc::strong_count(&held), before + 1);
        shown.set(false);
        ui.pump_frame();
    }
    assert_eq!(Rc::strong_count(&held), before);
}

// --- Gestures ---

/// Notes every press and release, and takes them.
struct Pad(Rc<RefCell<Vec<String>>>);
struct PadWidget(Rc<RefCell<Vec<String>>>);

impl View for Pad {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(PadWidget(self.0), Default::default())
    }
}

impl Widget for PadWidget {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], _: BoxConstraints) -> Size {
        Size::new(200.0, 200.0)
    }
    fn arrange(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], _: Rect) {}
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, _: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        let line = match event {
            Event::PointerDown { button, .. } => format!("{button:?} down"),
            Event::PointerUp { button, .. } => format!("{button:?} up"),
            _ => return Propagation::Continue,
        };
        self.0.borrow_mut().push(line);
        Propagation::Stop
    }
}

#[test]
fn holding_is_one_right_click_and_no_left_one() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut ui = phone(col![Pad(log.clone())]);
    let at = Point::new(50.0, 50.0);
    ui.touch(Started, 0, at);
    wait(&mut ui, 700);
    let right = [MouseButton::Right; 1].map(|b| [format!("{b:?} down"), format!("{b:?} up")]);
    assert_eq!(*log.borrow(), right.concat());
    ui.touch(Moved, 0, at + Vec2::new(30.0, 30.0));
    ui.touch(Ended, 0, at + Vec2::new(30.0, 30.0));
    wait(&mut ui, 100);
    assert_eq!(*log.borrow(), right.concat());
    // The next tap is one again.
    ui.tap_at(at);
    assert_eq!(log.borrow()[2..], ["Left down", "Left up"]);
}

#[test]
fn a_button_held_for_long_is_still_clicked() {
    let clicks = signal(0);
    let mut ui = phone(col![
        button("Go").on_click(move || clicks.update(|n| *n += 1))
    ]);
    let at = ui.by_role(Role::Button).name("Go").center();
    ui.touch(Started, 0, at);
    wait(&mut ui, 900);
    ui.touch(Ended, 0, at);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_gesture_that_is_given_up_does_nothing() {
    // By the system, and by a second finger on something that takes two.
    for second_finger in [false, true] {
        let give_up = |ui: &mut TestHarness, at: Point| {
            if second_finger {
                ui.touch(Started, 1, at + Vec2::new(0.0, 30.0));
                ui.touch(Ended, 1, at + Vec2::new(0.0, 30.0));
                ui.touch(Ended, 0, at);
            } else {
                ui.touch(Cancelled, 0, at);
            }
            wait(ui, 400);
        };
        let removed = signal(0);
        let row = swipe_actions(label("Row").width(360.0).height(80.0)).trailing([swipe_action(
            "Delete",
            move || {
                removed.update(|n| *n += 1);
            },
        )]);
        let mut ui = phone(zoomable(col![row]));
        let (from, to) = (Point::new(350.0, 30.0), Point::new(5.0, 30.0));
        pull(&mut ui, from, to);
        assert!(shows(&ui, "Delete"));
        give_up(&mut ui, to);
        assert_eq!(removed.get(), 0);
        assert!(!shows(&ui, "Delete"), "and it is closed");
        swipe(&mut ui, from, to);
        assert_eq!(removed.get(), 1, "the next one counts");

        let loads = signal(0);
        let mut ui = phone(zoomable(pull_to_refresh(
            scroll_viewer(label("Rows").height(2000.0)),
            false,
            move || loads.update(|n| *n += 1),
        )));
        let (from, to) = (Point::new(180.0, 50.0), Point::new(180.0, 400.0));
        pull(&mut ui, from, to);
        give_up(&mut ui, to);
        assert_eq!(loads.get(), 0);

        let open = signal(true);
        let mut ui = phone(dialog(open, || {
            zoomable(label("Inside").width(300.0).height(300.0))
        }));
        wait(&mut ui, 400);
        let sheet = ui.by_role(Role::Dialog).bounds();
        let from = Point::new(150.0, sheet.y0 + 60.0);
        let to = from + Vec2::new(0.0, 250.0);
        pull(&mut ui, from, to);
        give_up(&mut ui, to);
        assert!(open.get());
        assert_eq!(ui.by_role(Role::Dialog).bounds(), sheet);
    }
}

fn swiped_row(done: RwSignal<i32>) -> impl View {
    swipe_actions(label("Row").width(360.0).height(80.0))
        .trailing([swipe_action("Delete", move || done.update(|n| *n += 1))])
}

#[test]
fn a_slanted_scroll_over_a_row_scrolls() {
    let done = signal(0);
    let place = NodeRef::new();
    let content = col![swiped_row(done), label("Tall").height(2000.0)].bind_ref(place.clone());
    let mut ui = phone(scroll_viewer(content));
    let top = |ui: &TestHarness| ui.bounds_of(place.id().unwrap()).y0;
    let from = Point::new(300.0, 60.0);
    // 40 degrees from the vertical, and then more and more sideways.
    ui.touch(Started, 0, from);
    for (x, y) in [
        (-10.0, -12.0),
        (-20.0, -24.0),
        (-60.0, -30.0),
        (-200.0, -34.0),
    ] {
        ui.advance_time(Duration::from_millis(16));
        ui.touch(Moved, 0, from + Vec2::new(x, y));
    }
    assert!(!shows(&ui, "Delete"));
    assert!(top(&ui) < -20.0);
    ui.touch(Cancelled, 0, from);
    // More sideways than down is a swipe.
    let from = Point::new(300.0, 20.0);
    swipe(&mut ui, from, from + Vec2::new(-80.0, 40.0));
    wait(&mut ui, 400);
    assert!(shows(&ui, "Delete"));
}

#[test]
fn an_open_row_closes_when_another_item_takes_its_place() {
    for keyed in [false, true] {
        let items = signal((0..40).collect::<Vec<u32>>());
        let removed = signal(None::<u32>);
        let list = virtual_list(items, move |row: Row<u32>| {
            // Built again inside the row, long after the row was.
            let odd = move || row.with(|n| *n) % 2 == 1;
            when(
                move || odd() || !odd(),
                move || {
                    swipe_actions(
                        label(move || format!("Item {}", row.with(|n| *n)))
                            .width(360.0)
                            .height(80.0),
                    )
                    .trailing([swipe_action("Delete", move || {
                        removed.set(Some(row.with(|n| *n)))
                    })])
                },
            )
        })
        .item_size(80.0);
        let mut ui = if keyed {
            phone(list.key(|n| *n))
        } else {
            phone(list)
        };
        let from = Point::new(300.0, 120.0);
        swipe(&mut ui, from, from - Vec2::new(100.0, 0.0));
        wait(&mut ui, 400);
        assert!(shows(&ui, "Delete"));
        items.update(|items| {
            items.remove(0);
        });
        ui.pump_frame();
        if keyed {
            // It went with its item, to the first place.
            ui.tap_at(Point::new(320.0, 40.0));
            assert_eq!(removed.get(), Some(1));
        } else {
            assert!(!shows(&ui, "Delete"));
            ui.tap_at(Point::new(320.0, 120.0));
            assert_eq!(removed.get(), None);
            // And it works for the new one.
            swipe(&mut ui, from, from - Vec2::new(100.0, 0.0));
            wait(&mut ui, 400);
            ui.tap_at(Point::new(320.0, 120.0));
            assert_eq!(removed.get(), Some(2));
        }
    }
}

#[test]
fn a_row_menu_does_nothing_for_an_item_that_came_later() {
    let items = signal((0..40).collect::<Vec<u32>>());
    let removed = signal(0);
    let mut ui = phone(virtual_list(items, move |_: Row<u32>| swiped_row(removed)).item_size(80.0));
    for (changes, expected) in [(true, 0), (false, 1)] {
        ui.right_click_at(Point::new(100.0, 40.0));
        wait(&mut ui, 100);
        let delete = ui.by_role(Role::MenuItem).name("Delete").center();
        if changes {
            items.update(|items| {
                items.remove(0);
            });
            ui.pump_frame();
        }
        ui.click_at(delete);
        assert_eq!(removed.get(), expected);
        wait(&mut ui, 100);
    }
}

// --- Pages ---

#[test]
fn a_click_on_an_empty_part_of_a_page_and_then_space_keeps_it() {
    let pages = Pages::new();
    let text = signal(String::new());
    let mut ui = phone(page_stack(pages, label("Home")));
    pages.push("Write", move || text_box(text));
    wait(&mut ui, 400);
    ui.click_at(Point::new(180.0, 500.0));
    ui.press_key(Key::Space, NONE);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(pages.depth(), 1);
    // The arrow is where the keyboard finds it.
    let back = ui.by_role(Role::Button).name("Back").center();
    ui.press_key(Key::Tab, NONE);
    while ui.bounds_of(ui.focused().unwrap()).center() != back {
        ui.press_key(Key::Tab, NONE);
    }
    ui.press_key(Key::Space, NONE);
    assert_eq!(pages.depth(), 0);
    ui.assert_accessible();
}

#[test]
fn a_new_page_has_the_focus_and_a_finger_brings_no_keyboard() {
    let pages = Pages::new();
    let text = signal(String::new());
    let open = NodeRef::new();
    let first = button("Open")
        .on_click(move || {
            pages.push("Write", move || col![text_box(text), button("Send")]);
        })
        .bind_ref(open.clone());
    let mut ui = phone(page_stack(pages, col![first]));
    let open = open.id().unwrap();
    // By keyboard: into the text, and back to the button.
    ui.press_key(Key::Tab, NONE);
    assert_eq!(ui.focused(), Some(open));
    ui.press_key(Key::Enter, NONE);
    wait(&mut ui, 400);
    ui.type_text("Hello");
    assert_eq!(text.get(), "Hello");
    ui.go_back();
    wait(&mut ui, 400);
    assert_eq!(ui.focused(), Some(open));
    // By finger: the way back has it, not the text.
    let at = ui.bounds_of(open).center();
    ui.tap_at(at);
    wait(&mut ui, 400);
    let back = ui.by_role(Role::Button).name("Back").center();
    assert_eq!(ui.bounds_of(ui.focused().unwrap()).center(), back);
    ui.go_back();
    wait(&mut ui, 400);
    assert_eq!(ui.focused(), Some(open));
}

#[test]
fn a_page_that_opens_elsewhere_does_not_take_the_focus() {
    let pages = Pages::new();
    let query = signal(String::new());
    let field = NodeRef::new();
    let mut ui = phone(col![
        text_box(query).bind_ref(field.clone()),
        page_stack(pages, button("Home")).flex(1),
    ]);
    ui.press_key(Key::Tab, NONE);
    let field = field.id();
    assert_eq!(ui.focused(), field);
    pages.push("Found", || button("Result"));
    wait(&mut ui, 400);
    assert_eq!(ui.focused(), field);
    pages.pop();
    wait(&mut ui, 400);
    assert_eq!(ui.focused(), field);
}

// --- Text in fields that search ---

fn options(ui: &TestHarness) -> usize {
    let tree = ui.accessibility_tree();
    let nodes = tree.nodes.iter();
    nodes
        .filter(|(_, n)| n.role() == Role::ListBoxOption)
        .count()
}

#[test]
fn a_finger_can_paste_into_a_select_that_searches() {
    let items = signal(vec!["Berlin".to_owned(), "Lisbon".to_owned()]);
    let chosen = signal(None::<String>);
    let mut ui = phone(col![
        select(items, String::clone)
            .format_label(String::clone)
            .selected(chosen)
            .search()
    ]);
    ui.set_clipboard_text("lis");
    let at = Point::new(60.0, 20.0);
    ui.tap_at(at);
    wait(&mut ui, 100);
    assert!(shows(&ui, "Berlin"));
    ui.touch(Started, 0, at);
    wait(&mut ui, 700);
    ui.touch(Ended, 0, at);
    wait(&mut ui, 100);
    assert!(shows(&ui, "Berlin"), "the list is still there");
    let paste = ui.by_role(Role::Button).name("Paste").center();
    ui.tap_at(paste);
    wait(&mut ui, 400);
    assert_eq!(options(&ui), 1);
    let lisbon = ui.by_role(Role::ListBoxOption).name("Lisbon").center();
    ui.tap_at(lisbon);
    wait(&mut ui, 100);
    assert_eq!(chosen.get().as_deref(), Some("Lisbon"));
    assert!(!ui.has_open_popups());
}

#[test]
fn a_finger_can_paste_into_the_command_palette() {
    let mut ui = phone(
        command_palette()
            .actions([action("Save"), action("Print")])
            .shortcut(KeyChord::ctrl(Key::Char('k'))),
    );
    ui.set_clipboard_text("pri");
    ui.press_key(Key::Char('k'), Modifiers::CTRL);
    wait(&mut ui, 200);
    assert!(shows(&ui, "Save"));
    let at = ui.by_role(Role::SearchInput).bounds();
    let at = Point::new(at.x0 + 30.0, at.center().y);
    ui.touch(Started, 0, at);
    wait(&mut ui, 700);
    ui.touch(Ended, 0, at);
    wait(&mut ui, 100);
    let paste = ui.by_role(Role::Button).name("Paste").center();
    ui.tap_at(paste);
    wait(&mut ui, 400);
    assert_eq!(options(&ui), 1);
}

// --- The bar along the bottom ---

fn places(count: usize) -> Vec<NavItem> {
    (0..count)
        .map(|i| nav_item(format!("Place {i}"), label(format!("Page {i}"))))
        .collect()
}

fn navigation(at: RwSignal<usize>, count: usize) -> TestHarness {
    let view = navigation_view(at, places(count))
        .display_mode(PaneDisplayMode::Auto)
        .bottom_bar();
    let mut ui = phone(view);
    ui.press_key(Key::Tab, NONE);
    ui
}

#[test]
fn the_arrows_stay_on_the_bar_and_reach_the_place_for_more() {
    let at = signal(0);
    let mut ui = navigation(at, 4);
    ui.press_key(Key::Left, NONE);
    ui.press_key(Key::Enter, NONE);
    wait(&mut ui, 400);
    assert_eq!(at.get(), 0);
    assert!(!ui.go_back(), "no pane came out");
    for key in [Key::Right, Key::Right, Key::Right, Key::Right, Key::Enter] {
        ui.press_key(key, NONE);
    }
    assert_eq!(at.get(), 3);

    for last in [vec![Key::Right; 6], vec![Key::End]] {
        let at = signal(0);
        let mut ui = navigation(at, 8);
        for key in last {
            ui.press_key(key, NONE);
        }
        ui.press_key(Key::Enter, NONE);
        wait(&mut ui, 400);
        assert!(shows(&ui, "Place 7"), "the pane is out");
        assert!(ui.go_back());
    }
}

#[test]
fn a_page_beyond_the_bar_shows_the_focus_on_the_place_for_more() {
    let at = signal(6);
    let mut ui = navigation(at, 8);
    let more = |ui: &TestHarness| {
        let tree = ui.accessibility_tree();
        let focus = tree.focus;
        let node = tree.nodes.iter().find(|(id, _)| *id == focus);
        node.and_then(|(_, n)| n.label().map(str::to_owned))
    };
    assert_eq!(more(&ui).as_deref(), Some("Toggle navigation"));
    ui.press_key(Key::Left, NONE);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(at.get(), 3);
}

// --- The rest ---

#[test]
fn a_bottom_sheet_can_be_narrow_in_a_wide_window() {
    let open = signal(true);
    let sheet = bottom_sheet(open, || label("Inside")).width(300.0);
    let mut ui = TestHarness::new(sheet).with_size(1000.0, 700.0);
    wait(&mut ui, 400);
    let place = ui.by_role(Role::Dialog).bounds();
    assert!((place.width() - 300.0).abs() < 1.0, "{place:?}");
    // On a phone it goes from edge to edge.
    let mut ui = phone(dialog(open, || label("Inside")).width(300.0));
    wait(&mut ui, 400);
    assert!((ui.by_role(Role::Dialog).bounds().width() - 360.0).abs() < 1.0);
}

#[test]
fn the_keyboard_enlarges_and_moves_a_zoomable() {
    let inner = NodeRef::new();
    let view = zoomable(label("Map").bind_ref(inner.clone()))
        .width(300.0)
        .height(300.0);
    let mut ui = phone(col![view].align(Alignment::Start));
    ui.assert_accessible();
    let place = |ui: &TestHarness| ui.bounds_of(inner.id().unwrap());
    let before = place(&ui);
    ui.press_key(Key::Char('+'), NONE);
    assert_eq!(place(&ui), before, "not without the focus");
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Char('+'), NONE);
    ui.press_key(Key::Char('+'), NONE);
    let large = place(&ui);
    assert!(large.width() > before.width() * 1.5);
    ui.press_key(Key::Right, NONE);
    assert!(place(&ui).x0 < large.x0);
    ui.press_key(Key::Char('-'), NONE);
    assert!(place(&ui).width() < large.width());
    ui.press_key(Key::Char('0'), NONE);
    assert_eq!(place(&ui), before);
}

#[test]
fn what_is_disabled_does_nothing() {
    let count = signal(0);
    let add = move || count.update(|n: &mut i32| *n += 1);
    let from = Point::new(300.0, 40.0);
    let mut ui = phone(col![swiped_row(count).enabled(false)]);
    swipe(&mut ui, from, Point::new(5.0, 40.0));
    ui.right_click_at(from);
    assert!(!shows(&ui, "Delete") && !ui.has_open_popups());

    let list = scroll_viewer(label("Rows").height(2000.0));
    let mut ui = phone(pull_to_refresh(list, false, add).enabled(false));
    swipe(&mut ui, from, from + Vec2::new(0.0, 400.0));
    assert_eq!(count.get(), 0);

    let pages = Pages::new();
    let mut ui = phone(page_stack(pages, label("Home")).enabled(false));
    pages.push("Next", || label("Next"));
    wait(&mut ui, 400);
    assert!(!ui.go_back());
    ui.tap_at(Point::new(20.0, 20.0));
    assert_eq!(pages.depth(), 1);

    let inner = NodeRef::new();
    let map = label("Map").bind_ref(inner.clone());
    let mut ui = phone(zoomable(map).enabled(false));
    let before = ui.bounds_of(inner.id().unwrap());
    ui.touch(Started, 0, Point::new(100.0, 100.0));
    ui.touch(Started, 1, Point::new(200.0, 100.0));
    ui.touch(Moved, 1, Point::new(300.0, 100.0));
    ui.touch(Ended, 1, Point::new(300.0, 100.0));
    assert_eq!(ui.bounds_of(inner.id().unwrap()), before);
}

#[test]
fn with_reduced_motion_rows_and_pulls_do_not_glide() {
    let done = signal(0);
    let list = scroll_viewer(col![swiped_row(done), label("Tall").height(2000.0)]);
    let mut ui = headless::TestApp::builder()
        .size(360.0, 720.0)
        .theme(Theme::sagui().density(Density::Touch))
        .reduced_motion(true)
        .mount(|| pull_to_refresh(list, false, || {}));
    let from = Point::new(300.0, 40.0);
    swipe(&mut ui, from, from - Vec2::new(100.0, 0.0));
    ui.pump_frame();
    assert!(!ui.is_animating());
    ui.tap_at(Point::new(100.0, 40.0));
    ui.pump_frame();
    assert!(!shows(&ui, "Delete") && !ui.is_animating());
    swipe(&mut ui, from, from + Vec2::new(0.0, 100.0));
    ui.pump_frame();
    assert!(!ui.is_animating());
}

#[test]
fn what_the_first_finger_is_on_takes_the_pinch() {
    let inner = NodeRef::new();
    let map = zoomable(label("Map").bind_ref(inner.clone()))
        .width(300.0)
        .height(200.0);
    let mut ui = phone(col![map].align(Alignment::Start));
    let width = |ui: &TestHarness| ui.bounds_of(inner.id().unwrap()).width();
    let before = width(&ui);
    let (on, off) = (Point::new(100.0, 150.0), Point::new(100.0, 600.0));
    for (first, second) in [(off, on), (on, off)] {
        ui.touch(Started, 0, first);
        ui.touch(Started, 1, second);
        let apart = second + (second - first) * 0.2;
        ui.touch(Moved, 1, apart);
        ui.touch(Ended, 1, apart);
        ui.touch(Ended, 0, first);
        wait(&mut ui, 50);
        assert_eq!(width(&ui) > before * 1.1, first == on);
    }
}
