//! Closing tabs from the menu of those that do not fit, and the selected one there.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Action, ActionData, ActionRequest, Role, Toggled, TreeId},
    core::event::{Event, Key},
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, rc::Rc};

const NAMES: [&str; 5] = ["General", "Network", "Security", "Advanced", "About"];

struct App {
    ui: TestHarness,
    selected: RwSignal<usize>,
    names: RwSignal<Vec<&'static str>>,
    closed: Rc<RefCell<Vec<&'static str>>>,
}

/// A strip too narrow for its tabs, with the overflow menu open. Closing is only
/// noted, so that a test sees what was asked for.
fn app(closable: bool, selected: usize) -> App {
    let names = signal(NAMES.to_vec());
    let selected = signal(selected);
    let closed: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    let seen = closed.clone();
    let mut tabs = tab_control(selected, move || {
        names
            .get()
            .iter()
            .map(|&name| {
                tab_factory_item(name, name, |tree| label("page").build(tree))
                    .enabled(name != "Advanced")
            })
            .collect::<Vec<_>>()
    });
    if closable {
        tabs = tabs.on_close(move |i| seen.borrow_mut().push(names.get_untracked()[i]));
    }
    let ui = TestHarness::new(col![tabs.height(150.0)]).with_size(260.0, 400.0);
    App {
        ui,
        selected,
        names,
        closed,
    }
}

impl App {
    fn open(mut self) -> Self {
        self.ui.by_role(Role::Button).name("More").click();
        self.ui.pump_frame();
        self
    }

    fn entry(&mut self, name: &str) -> Rect {
        let role = if self.has(Role::MenuItemRadio, name) {
            Role::MenuItemRadio
        } else {
            Role::MenuItem
        };
        self.ui.by_role(role).name(name).bounds()
    }

    fn has(&mut self, role: Role, name: &str) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == role && node.label() == Some(name))
    }

    fn open_menu(&mut self) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| node.role() == Role::Menu)
    }

    /// The cross at the end of an entry.
    fn cross(&mut self, name: &str) -> Point {
        let entry = self.entry(name);
        Point::new(entry.x1 - 14.0, entry.center().y)
    }

    fn click_at(&mut self, pos: Point, button: MouseButton) {
        self.ui.move_to(pos);
        self.ui.dispatch(Event::PointerDown {
            pos,
            button,
            click_count: 1,
            modifiers: Modifiers::empty(),
        });
        self.ui.dispatch(Event::PointerUp {
            pos,
            button,
            modifiers: Modifiers::empty(),
        });
        self.ui.pump_frame();
    }

    fn closed(&self) -> Vec<&'static str> {
        self.closed.borrow().clone()
    }
}

#[test]
fn a_middle_click_on_an_entry_closes_that_tab() {
    let mut app = app(true, 0).open();
    let at = app.entry("About").center();
    app.click_at(at, MouseButton::Middle);
    assert_eq!(app.closed(), ["About"]);
    assert_eq!(app.selected.get(), 0);
    assert!(!app.open_menu());
}

#[test]
fn a_middle_press_released_on_another_entry_closes_nothing() {
    let mut app = app(true, 0).open();
    let (from, to) = (app.entry("About").center(), app.entry("Security").center());
    app.ui.move_to(from);
    app.ui.dispatch(Event::PointerDown {
        pos: from,
        button: MouseButton::Middle,
        click_count: 1,
        modifiers: Modifiers::empty(),
    });
    app.ui.move_to(to);
    app.ui.dispatch(Event::PointerUp {
        pos: to,
        button: MouseButton::Middle,
        modifiers: Modifiers::empty(),
    });
    assert!(app.closed().is_empty());
    assert!(app.open_menu());
}

#[test]
fn the_cross_of_an_entry_closes_and_the_rest_of_it_selects() {
    let mut app_ = app(true, 0).open();
    let cross = app_.cross("About");
    app_.click_at(cross, MouseButton::Left);
    assert_eq!(app_.closed(), ["About"]);
    assert_eq!(app_.selected.get(), 0);
    assert!(!app_.open_menu());

    let mut app = app(true, 0).open();
    let title = app.entry("About");
    app.click_at(
        Point::new(title.x0 + 20.0, title.center().y),
        MouseButton::Left,
    );
    assert_eq!(app.selected.get(), 4);
    assert!(app.closed().is_empty());
}

#[test]
fn delete_closes_the_highlighted_entry() {
    let mut app = app(true, 0).open();
    for key in [Key::End, Key::Delete] {
        app.ui.press_key(key, Modifiers::empty());
    }
    assert_eq!(app.closed(), ["About"]);
    assert!(!app.open_menu());
}

#[test]
fn an_entry_offers_closing_to_screen_readers() {
    let mut app = app(true, 0).open();
    let tree = app.ui.accessibility_tree();
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::MenuItem && n.label() == Some("About"))
        .expect("entry");
    let close = node.custom_actions()[0].clone();
    assert_eq!(&*close.description, "Close");
    app.ui.perform_accessibility_action(ActionRequest {
        action: Action::CustomAction,
        target_tree: TreeId::ROOT,
        target_node: *id,
        data: Some(ActionData::CustomAction(close.id)),
    });
    assert_eq!(app.closed(), ["About"]);
}

#[test]
fn a_tab_that_cannot_be_closed_offers_nothing() {
    // Advanced is disabled.
    let mut app_ = app(true, 0).open();
    let at = app_.entry("Advanced").center();
    app_.click_at(at, MouseButton::Middle);
    assert!(app_.closed().is_empty());

    let mut app = app(false, 0).open();
    let at = app.entry("About").center();
    app.click_at(at, MouseButton::Middle);
    app.ui.press_key(Key::End, Modifiers::empty());
    app.ui.press_key(Key::Delete, Modifiers::empty());
    assert!(app.closed().is_empty());
    assert!(app.open_menu());
    let tree = app.ui.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::MenuItem)
            .all(|(_, n)| n.custom_actions().is_empty())
    );
}

#[test]
fn the_entry_of_the_tab_at_its_new_place_is_the_one_closed() {
    let mut app = app(true, 0).open();
    let at = app.entry("About").center();
    // The application moves the tabs while the menu is open.
    app.names
        .set(vec!["About", "General", "Network", "Security", "Advanced"]);
    app.ui.pump_frame();
    app.click_at(at, MouseButton::Middle);
    assert_eq!(app.closed(), ["About"]);
}

// The strip scrolls to the selected tab, so only one too small for a whole header
// lists it.
#[test]
fn the_selected_tab_is_marked_when_it_is_in_the_menu() {
    let selected = signal(1usize);
    let mut ui = TestHarness::new(col![
        tab_control(
            selected,
            vec![
                tab_item("General", label("a")).icon("*"),
                tab_item("Network", label("b")).icon("*"),
                tab_item("About", label("c")),
            ],
        )
        .placement(TabPlacement::Left)
        .height(40.0)
    ])
    .with_size(400.0, 300.0);
    ui.by_role(Role::Button).name("More").click();
    ui.pump_frame();
    let tree = ui.accessibility_tree();
    let checked: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::MenuItemRadio)
        .map(|(_, n)| (n.label().unwrap_or_default().to_owned(), n.toggled()))
        .collect();
    assert_eq!(checked, [("Network".to_owned(), Some(Toggled::True))]);
}

#[test]
fn the_scrollbar_of_a_long_menu_closes_nothing_though_it_lies_over_the_crosses() {
    let mut app = app(true, 0);
    // Too low for the whole menu.
    app.ui = app.ui.with_size(260.0, 110.0);
    let mut app = app.open();
    let first = app.entry("Security");
    let bar = Point::new(first.x1 - 1.0, first.center().y);
    app.click_at(bar, MouseButton::Left);
    assert!(app.closed().is_empty(), "closed {:?}", app.closed());
    assert!(app.open_menu());
}

#[test]
fn an_entry_selects_its_tab_after_the_tabs_moved_under_the_open_menu() {
    let mut app = app(false, 0).open();
    app.names.update(|names| names.reverse());
    app.ui.pump_frame();
    app.ui.by_role(Role::MenuItem).name("About").click();
    app.ui.pump_frame();
    assert_eq!(app.names.get()[app.selected.get()], "About");
}
