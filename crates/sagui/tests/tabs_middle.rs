//! A middle click closes a closable tab.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::Role, core::event::Event, headless::TestHarness, prelude::*, widgets::TabItem,
};
use std::{cell::RefCell, rc::Rc};

type Closed = Rc<RefCell<Vec<String>>>;

struct App {
    ui: TestHarness,
    names: RwSignal<Vec<&'static str>>,
    selected: RwSignal<usize>,
    closed: Closed,
}

fn items(names: &[&'static str]) -> Vec<TabItem> {
    names
        .iter()
        .map(|&name| {
            tab_factory_item(name, name, move |tree| {
                button(format!("Page {name}")).build(tree)
            })
            .icon("*")
            .badge("12")
            .enabled(name != "Off")
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Top,
    Side,
    Linked,
    Reorder,
}

/// Tabs whose closing is only noted, so that a test sees what was asked for.
fn app(kind: Kind) -> App {
    let names = signal(vec!["One", "Two", "Off", "Four"]);
    let selected = signal(0);
    let closed = Closed::default();
    let seen = closed.clone();
    let mut tabs = tab_control(selected, move || items(&names.get()))
        .on_close(move |i| seen.borrow_mut().push(names.get()[i].to_owned()));
    if kind == Kind::Side {
        tabs = tabs.placement(TabPlacement::Left);
    }
    if kind == Kind::Reorder || kind == Kind::Linked {
        tabs = tabs.on_reorder(|_| panic!("a middle press moves nothing"));
    }
    if kind == Kind::Linked {
        let link = tab_link(|_: TabMove<String>| panic!("a middle press moves nothing"));
        tabs = tabs.linked(&link, 0);
    }
    App {
        ui: TestHarness::new(col![button("Outside"), tabs.height(200.0)]).with_size(600.0, 300.0),
        names,
        selected,
        closed,
    }
}

fn press(ui: &mut TestHarness, pos: Point) {
    ui.move_to(pos);
    ui.dispatch(Event::PointerDown {
        pos,
        button: MouseButton::Middle,
        click_count: 1,
        modifiers: Modifiers::empty(),
    });
}

fn release(ui: &mut TestHarness, pos: Point) {
    ui.move_to(pos);
    ui.dispatch(Event::PointerUp {
        pos,
        button: MouseButton::Middle,
        modifiers: Modifiers::empty(),
    });
}

fn middle_click(ui: &mut TestHarness, pos: Point) {
    press(ui, pos);
    release(ui, pos);
}

impl App {
    fn tab(&mut self, name: &str) -> Rect {
        self.ui.by_role(Role::Tab).name(name).bounds()
    }
    fn closed(&self) -> Vec<String> {
        self.closed.borrow().clone()
    }
}

#[test]
fn a_middle_click_anywhere_on_a_header_closes_it() {
    for kind in [Kind::Top, Kind::Side, Kind::Reorder, Kind::Linked] {
        let mut a = app(kind);
        let r = a.tab("Two");
        // The icon, the title, the badge, the cross and the edges.
        for x in [
            r.x0 + 2.0,
            r.x0 + 14.0,
            r.center().x,
            r.x1 - 36.0,
            r.x1 - 12.0,
        ] {
            a.closed.borrow_mut().clear();
            middle_click(&mut a.ui, Point::new(x, r.center().y));
            assert_eq!(a.closed(), ["Two"], "at {x}");
        }
        assert_eq!(a.selected.get(), 0, "it is not selected first");
    }
}

#[test]
fn it_takes_no_focus_and_starts_no_drag() {
    let mut a = app(Kind::Linked);
    let outside = a.ui.button("Outside").center();
    a.ui.click_at(outside);
    let focus = a.ui.focused();
    let from = a.tab("Two").center();
    let to = a.tab("Four").center();
    press(&mut a.ui, from);
    a.ui.move_to(to);
    assert!(!a.ui.is_dragging());
    release(&mut a.ui, from);
    assert_eq!(a.ui.focused(), focus);
    assert_eq!(a.closed(), ["Two"]);
}

#[test]
fn released_somewhere_else_nothing_happens() {
    let mut a = app(Kind::Top);
    let two = a.tab("Two").center();
    let four = a.tab("Four").center();
    for away in [four, Point::new(300.0, 150.0), Point::new(580.0, 5.0)] {
        press(&mut a.ui, two);
        release(&mut a.ui, away);
    }
    // Nor does a release complete a press that was let go elsewhere.
    press(&mut a.ui, two);
    release(&mut a.ui, Point::new(580.0, 5.0));
    press(&mut a.ui, Point::new(580.0, 5.0));
    release(&mut a.ui, two);
    assert!(a.closed().is_empty());
}

#[test]
fn a_disabled_tab_and_a_strip_that_cannot_close_stay() {
    let mut a = app(Kind::Top);
    let off = a.tab("Off").center();
    middle_click(&mut a.ui, off);
    assert!(a.closed().is_empty());

    let selected = signal(0);
    let mut ui =
        TestHarness::new(tab_control(selected, items(&["One", "Two"]))).with_size(600.0, 300.0);
    let two = ui.by_role(Role::Tab).name("Two").center();
    middle_click(&mut ui, two);
    assert_eq!(selected.get(), 0);
    ui.by_role(Role::Tab).name("Two").expect_visible();
}

#[test]
fn tabs_that_change_under_the_press_close_only_the_same_key() {
    let mut a = app(Kind::Top);
    let two = a.tab("Two").center();
    press(&mut a.ui, two);
    a.names.set(vec!["One", "Four"]);
    a.ui.pump_frame();
    release(&mut a.ui, two);
    assert!(a.closed().is_empty(), "another tab is there now");

    let mut a = app(Kind::Top);
    press(&mut a.ui, two);
    a.names.set(vec!["One", "Two"]);
    a.ui.pump_frame();
    release(&mut a.ui, two);
    assert_eq!(a.closed(), ["Two"]);
}

#[test]
fn a_press_that_closes_a_menu_closes_no_tab() {
    let many: Vec<&'static str> = vec!["One", "Two", "Three", "Four", "Five", "Six"];
    let closed = Closed::default();
    let seen = closed.clone();
    let tabs = tab_control(signal(0), items(&many))
        .on_close(move |i| seen.borrow_mut().push(i.to_string()));
    let mut ui = TestHarness::new(tabs).with_size(300.0, 300.0);
    ui.by_role(Role::Button).name("More").click();
    assert!(ui.has_open_popups());
    let one = ui.by_role(Role::Tab).name("One").center();
    middle_click(&mut ui, one);
    assert!(!ui.has_open_popups());
    assert!(closed.borrow().is_empty());
}
